//! The only door to workspace-owned data.
//!
//! PHP constrained every query with a global Eloquent scope (`BelongsToWorkspace`). Laravel Rust has
//! no global scopes and no soft-delete filtering, so a workspace-owned model is read and created
//! only through a [`CurrentWorkspace`], which exists only for a member of that workspace. The
//! architecture test `no_unscoped_queries_on_workspace_owned_models` rejects any other query entry
//! point on these models outside this file.

use std::marker::PhantomData;
use std::panic::Location;
use std::pin::Pin;

use laravel::auth::Auth;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::console::Console;
use laravel::db::{self, Builder, Condition, Value, col};
use laravel::errors::Status;
use laravel::http::{Next, middleware};
use laravel::model::{
    __delete, __query, Column, CreateBuilder, Eager, Fill, IntoCreate, Model, Relation, UpdateBuilder, create,
};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::models::User;
use crate::modules::cycles::models::Cycle;
use crate::modules::favourites::models::UserFavourite;
use crate::modules::issues::models::{Issue, IssueActivity};
use crate::modules::plans::models::Plan;
use crate::modules::projects::models::{Project, ProjectLabel, ProjectMilestone, ProjectTeam};
use crate::modules::teams::models::{IssueLabel, Label, Team, TeamMember, WorkflowState};
use crate::modules::workspaces::models::{Workspace, WorkspaceMember};

/// The session key PHP's `ResolveWorkspace` reads and writes.
pub const SESSION_KEY: &str = "current_workspace_id";

const NOT_A_MEMBER: &str = "You are not a member of this workspace.";

/// A model whose rows belong to one workspace, directly (`workspace_id`) or through a parent row.
pub trait WorkspaceOwned: Model {
    /// The column [`CurrentWorkspace::create`] stamps, or `None` when ownership comes through a
    /// parent row, whose ownership `create` then verifies instead.
    const WORKSPACE_ID: Option<Column<Self, u64>>;

    /// The `deleted_at` column of a model PHP soft-deletes (`SoftDeletes`); `None` otherwise.
    const DELETED_AT: Option<Column<Self, Option<Timestamp>>> = None;

    /// The rows that belong to the workspace.
    fn in_workspace(workspace_id: u64) -> Condition;

    /// What a row of this model points at that must also be in the workspace: rows of other
    /// workspace-owned models ([`Reference::parent`]) and users who must be members
    /// ([`Reference::member`]). The architecture test checks the parents against the schema's
    /// foreign keys.
    const REFERENCES: &'static [Reference<Self>] = &[];

    /// The columns only [`CurrentWorkspace::increment`] may change, such as `Team::issue_counter`.
    const COUNTERS: &'static [Column<Self, u64>] = &[];

    /// Columns that never change after `create`, besides the key, `workspace_id`, `deleted_at` and
    /// the counters, which are always frozen for [`CurrentWorkspace::update`].
    const IMMUTABLE: &'static [&'static str] = &[];
}

/// A join model: a pure join table between two declared references, such as `IssueLabel`
/// (`issue_labels`). Only these are written through [`CurrentWorkspace::pivot`]. The architecture
/// test checks each implementation's table: a unique key over exactly two columns, both foreign keys
/// to workspace tables, and every other column the key, a timestamp, nullable or defaulted.
pub trait JoinRow: WorkspaceOwned + Model<Key = u64> {
    /// The two joined columns (the schema's unique pair): `pivot`'s owner and related columns
    /// must be exactly these, in either order.
    const JOINED: [&'static str; 2];
}

/// A foreign key of `M` that [`CurrentWorkspace::verify_references`] checks.
pub struct Reference<M> {
    column: &'static str,
    target: Target,
    model: PhantomData<fn() -> M>,
}

#[derive(Clone, Copy)]
enum Target {
    Parent {
        model: &'static str,
        is_visible: for<'a> fn(&'a CurrentWorkspace, u64) -> Check<'a>,
        lock: for<'a> fn(&'a CurrentWorkspace, u64) -> Check<'a>,
    },
    Member,
}

type Check<'a> = Pin<Box<dyn Future<Output = laravel::Result<bool>> + Send + 'a>>;

/// A column holding a row id: `u64`, or `Option<u64>` when the reference is optional.
pub trait IdColumn {}
impl IdColumn for u64 {}
impl IdColumn for Option<u64> {}

impl<M> Reference<M> {
    /// `column` points at a row of `P`, which must be in the workspace and not soft-deleted.
    pub const fn parent<P, T>(column: Column<M, T>) -> Self
    where
        P: WorkspaceOwned + Model<Key = u64>,
        T: IdColumn,
    {
        Self {
            column: column.name(),
            target: Target::Parent {
                model: P::META.name,
                is_visible: parent_is_visible::<P>,
                lock: parent_is_locked::<P>,
            },
            model: PhantomData,
        }
    }

    /// `column` points at a user, who must be a member of the workspace.
    pub const fn member<T: IdColumn>(column: Column<M, T>) -> Self {
        Self {
            column: column.name(),
            target: Target::Member,
            model: PhantomData,
        }
    }
}

impl<M> Reference<M> {
    /// The column this reference is declared on.
    pub const fn column(&self) -> &'static str {
        self.column
    }

    /// Whether `id` may be stored in this column: a parent row of the door's workspace that is not
    /// soft-deleted, or a member.
    async fn admits(&self, door: &CurrentWorkspace, id: u64) -> laravel::Result<bool> {
        match self.target {
            Target::Parent { is_visible, .. } => is_visible(door, id).await,
            Target::Member => door.has_member(id).await,
        }
    }

    /// [`admits`](Self::admits), and locks the row it names (the parent, or the user's membership)
    /// until the transaction ends, so writers of the same owner's join rows run one at a time.
    async fn admits_locked(&self, door: &CurrentWorkspace, id: u64) -> laravel::Result<bool> {
        match self.target {
            Target::Parent { lock, .. } => lock(door, id).await,
            Target::Member => Ok(door
                .query::<WorkspaceMember>()
                .filter(WorkspaceMember::user_id.eq(id))
                .lock_for_update()
                .first()
                .await?
                .is_some()),
        }
    }

    /// What a value of this column outside the workspace (or naming no row at all) is.
    fn violation(&self) -> WorkspaceViolation {
        match self.target {
            Target::Parent { model, .. } => WorkspaceViolation::ForeignParent {
                column: self.column,
                model,
            },
            Target::Member => WorkspaceViolation::NotAMember { column: self.column },
        }
    }
}

impl<M: Model> Reference<M> {
    /// The id the row holds in this column, or `None` when it is NULL.
    fn id(&self, row: &M) -> laravel::Result<Option<u64>> {
        let field = M::META
            .columns
            .iter()
            .find(|field| field.name == self.column)
            .ok_or_else(|| laravel::Error::msg(format!("`{}` has no column `{}`", M::META.name, self.column)))?;
        match (field.value)(row) {
            Value::UnsignedInteger(id) => Ok(id),
            other => Err(laravel::Error::msg(format!(
                "`{}.{}` is not an id column: {other:?}",
                M::META.name,
                self.column
            ))),
        }
    }
}

/// Like [`parent_is_visible`], and locks the parent row until the transaction ends.
fn parent_is_locked<P: WorkspaceOwned + Model<Key = u64>>(door: &CurrentWorkspace, id: u64) -> Check<'_> {
    Box::pin(async move {
        Ok(door
            .query::<P>()
            .filter(P::META.key.eq(id))
            .lock_for_update()
            .first()
            .await?
            .is_some())
    })
}

fn parent_is_visible<P: WorkspaceOwned + Model<Key = u64>>(door: &CurrentWorkspace, id: u64) -> Check<'_> {
    Box::pin(door.query::<P>().filter(P::META.key.eq(id)).exists())
}

/// Why the door refused a write. It renders as a `403`; MCP tools can match it with
/// `error.downcast_ref::<WorkspaceViolation>()`.
#[derive(Debug, thiserror::Error, Status, PartialEq, Eq)]
pub enum WorkspaceViolation {
    #[error("`{column}` points to a {model} outside this workspace.")]
    #[status(403)]
    ForeignParent { column: &'static str, model: &'static str },
    #[error("`{column}` is not a member of this workspace.")]
    #[status(403)]
    NotAMember { column: &'static str },
    #[error("The row is not in this workspace.")]
    #[status(403)]
    OutsideWorkspace,
    #[error("`{column}` cannot be changed.")]
    #[status(403)]
    Immutable { column: &'static str },
    #[error("`{column}` is not a counter.")]
    #[status(403)]
    NotACounter { column: &'static str },
    #[error("`{column}` references this row from a table whose workspace cannot be checked.")]
    #[status(403)]
    Unjudged { column: String },
}

/// A foreign-key failure on a declared reference column (an id that names no row) reads as the
/// same violation as an id of another workspace, so the error does not reveal which ids exist.
fn foreign_key_violation<M: WorkspaceOwned>(error: laravel::Error) -> laravel::Error {
    if !db::is_foreign_key_violation(&error) {
        return error;
    }
    let text = format!("{error:?}");
    let column = text
        .split("FOREIGN KEY (`")
        .nth(1)
        .and_then(|rest| rest.split('`').next());
    match column.and_then(|column| M::REFERENCES.iter().find(|reference| reference.column == column)) {
        Some(reference) => reference.violation().into(),
        None => error,
    }
}

/// The key, `workspace_id`, `deleted_at`, counters and declared immutable columns of `after` equal
/// those of `before`.
fn frozen_columns_unchanged<M: WorkspaceOwned>(before: &M, after: &M) -> laravel::Result<()> {
    let frozen = [
        Some(M::META.key.name()),
        M::WORKSPACE_ID.map(|column| column.name()),
        M::DELETED_AT.map(|column| column.name()),
    ]
    .into_iter()
    .flatten()
    .chain(M::COUNTERS.iter().map(|column| column.name()))
    .chain(M::IMMUTABLE.iter().copied());
    for column in frozen {
        let field = M::META
            .columns
            .iter()
            .find(|field| field.name == column)
            .ok_or_else(|| laravel::Error::msg(format!("`{}` has no column `{column}`", M::META.name)))?;
        if (field.value)(before) != (field.value)(after) {
            return Err(WorkspaceViolation::Immutable { column: field.name }.into());
        }
    }
    Ok(())
}

/// Ownership through a parent: the rows whose `foreign_key` points at a row of `P` in the workspace.
pub fn owned_through<M, P>(foreign_key: Column<M, u64>, workspace_id: u64) -> Condition
where
    P: WorkspaceOwned + Model<Key = u64>,
{
    foreign_key.is_in(
        __query::<P>()
            .filter(P::in_workspace(workspace_id))
            .select_column(P::META.key),
    )
}

/// The workspace a request (or an MCP call) acts in, for a user who is a member of it.
///
/// The fields are private: the only ways to get one are [`resolve_workspace`] (web) and
/// [`CurrentWorkspace::for_member`], and both check the membership.
#[derive(Clone, Debug)]
pub struct CurrentWorkspace {
    workspace: Workspace,
    user_id: u64,
    role: String,
}

impl CurrentWorkspace {
    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn user_id(&self) -> u64 {
        self.user_id
    }

    /// The member's `workspace_members.role` (`owner`, `admin`, `member` or `guest`).
    pub fn role(&self) -> &str {
        &self.role
    }

    /// A query of `M`'s rows in this workspace, without soft-deleted rows.
    ///
    /// Further `filter` calls are added with `and`, so they can only narrow it.
    pub fn query<M: WorkspaceOwned>(&self) -> Builder<M> {
        scoped(__query::<M>(), self.workspace.id)
    }

    /// A query of `M`'s rows in this workspace, soft-deleted rows included.
    pub fn query_with_trashed<M: WorkspaceOwned>(&self) -> Builder<M> {
        __query::<M>().filter(M::in_workspace(self.workspace.id))
    }

    /// Creates a row of `M` in this workspace.
    ///
    /// `workspace_id` always comes from the door: a value the draft sets is overwritten. The insert
    /// runs in a transaction that rolls back with a [`WorkspaceViolation`] (a `403`) when the row
    /// is not in this workspace or [`verify_references`](Self::verify_references) refuses it.
    #[track_caller]
    pub fn create<M: WorkspaceOwned>(&self, draft: impl IntoCreate<M>) -> impl Future<Output = laravel::Result<M>> {
        let mut create = draft.__into_create(Location::caller());
        if let Some(workspace_id) = M::WORKSPACE_ID {
            create = create.set(workspace_id, self.workspace.id);
        }

        async move {
            db::transaction(async |_| {
                let model = create.await.map_err(foreign_key_violation::<M>)?;
                self.admit(&model).await?;
                Ok(model)
            })
            .await
        }
    }

    /// The checks a freshly inserted row must pass before its transaction commits: its references,
    /// then its ownership.
    async fn admit<M: WorkspaceOwned>(&self, model: &M) -> laravel::Result<()> {
        self.verify_references(model).await?;
        let owned = self
            .query_with_trashed::<M>()
            .filter(M::META.key.eq(M::META.key.get(model).clone()))
            .exists()
            .await?;
        if !owned {
            return Err(WorkspaceViolation::OutsideWorkspace.into());
        }
        Ok(())
    }

    /// Applies `changes`, a fill struct listing exactly the columns a form may change, to `row`
    /// and returns the row as stored: `ws.update(&issue, EditIssue { title, .. })`.
    ///
    /// In one transaction that joins the caller's: the row is read through the door with
    /// `FOR UPDATE` (a row of another workspace, or a soft-deleted one, is `OutsideWorkspace`), the
    /// changes are written to that locked row like the model's own `update` (only changed columns,
    /// `updated_at` stamped only when something changed, hooks and `Updated` events as usual), and
    /// the row is read back through the door. Then:
    /// - a row that left the workspace (a `workspace_id` or parent change) is `OutsideWorkspace`;
    /// - a changed key, `workspace_id`, `deleted_at`, counter or [`WorkspaceOwned::IMMUTABLE`]
    ///   column is `Immutable`;
    /// - each reference whose value changed must pass the same check as on `create`; unchanged
    ///   references are left alone, valid or not.
    ///
    /// Any refusal rolls the update back.
    pub async fn update<M: WorkspaceOwned>(&self, row: &M, changes: impl Fill<M>) -> laravel::Result<M> {
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            let before = self.locked::<M>(key.clone()).await?;
            let mut current = before.clone();
            UpdateBuilder::new(&mut current)
                .fill(changes)
                .await
                .map_err(foreign_key_violation::<M>)?;
            let after = self
                .query_with_trashed::<M>()
                .filter(M::META.key.eq(key))
                .first()
                .await?
                .ok_or(WorkspaceViolation::OutsideWorkspace)?;
            frozen_columns_unchanged(&before, &after)?;
            self.check_references(Some(&before), &after).await?;
            Ok(after)
        })
        .await
    }

    /// Soft-deletes `row` (sets `deleted_at` and `updated_at` to now, as PHP's `SoftDeletes`), for
    /// a model with [`WorkspaceOwned::DELETED_AT`]. The row is read through the door with
    /// `FOR UPDATE` first, so a row of another workspace or one already trashed is
    /// `OutsideWorkspace` (PHP never loads a trashed row without `withTrashed`).
    ///
    /// Quiet, as PHP's soft delete fires no `updated`: no `Updated` event is dispatched (the
    /// model's `updating` hook, if any, still runs). Code PHP attached to `deleted`/`trashed`
    /// observers is called explicitly after `trash`.
    pub async fn trash<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<()> {
        let deleted_at =
            M::DELETED_AT.ok_or_else(|| laravel::Error::msg(format!("`{}` has no soft deletes", M::META.name)))?;
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            let mut current = self.locked::<M>(key).await?;
            UpdateBuilder::new(&mut current)
                .set(deleted_at, laravel::now().timestamp())
                .quietly()
                .await
        })
        .await
    }

    /// Un-trashes `row` (sets `deleted_at` to `NULL`), for a model with
    /// [`WorkspaceOwned::DELETED_AT`], and returns it as stored. The row is read through the door,
    /// trashed rows included, with `FOR UPDATE`; a row of another workspace or one that is not
    /// trashed is `OutsideWorkspace`. Like PHP's `restore`, which saves the model, `Updated` is
    /// dispatched and `updated_at` is stamped.
    pub async fn restore<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<M> {
        let deleted_at =
            M::DELETED_AT.ok_or_else(|| laravel::Error::msg(format!("`{}` has no soft deletes", M::META.name)))?;
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            let mut current = self
                .query_with_trashed::<M>()
                .filter(M::META.key.eq(key) & deleted_at.is_not_null())
                .lock_for_update()
                .first()
                .await?
                .ok_or(WorkspaceViolation::OutsideWorkspace)?;
            UpdateBuilder::new(&mut current)
                .set(deleted_at, None::<Timestamp>)
                .await?;
            Ok(current)
        })
        .await
    }

    /// Deletes `row` for good: PHP's `delete()` on a model without soft deletes, `forceDelete()` on
    /// one with them. The row is read through the door, trashed rows included, with `FOR UPDATE`,
    /// so a row of another workspace is `OutsideWorkspace`. The model's `deleting` hook runs and
    /// `Deleted` is dispatched, as PHP fires `deleting`/`deleted`.
    ///
    /// The schema's `ON DELETE` actions do not know about workspaces, so before deleting, every row
    /// the delete would reach through a foreign key (read from the database, and followed through
    /// `CASCADE` into the rows it deletes) must be in this workspace: a row of another workspace is
    /// `OutsideWorkspace`, and a row of a table with no classified model is refused too, since its
    /// workspace cannot be told. Rows in this workspace then follow the schema's actions, as in PHP.
    pub async fn force_delete<M: WorkspaceOwned + Model<Key = u64>>(&self, row: &M) -> laravel::Result<()> {
        let key = *M::META.key.get(row);
        db::transaction(async |_| {
            let current = self
                .query_with_trashed::<M>()
                .filter(M::META.key.eq(key))
                .lock_for_update()
                .first()
                .await?
                .ok_or(WorkspaceViolation::OutsideWorkspace)?;
            self.refuse_foreign_dependants(M::META.table, vec![key]).await?;
            __delete(current).await
        })
        .await
    }

    /// Walks the foreign keys into `table` for the rows `keys`: a referencing row outside this
    /// workspace, or in a table no classified model owns, refuses the delete; the referencing rows
    /// of this workspace that `ON DELETE CASCADE` would delete are walked in turn.
    async fn refuse_foreign_dependants(&self, table: &'static str, keys: Vec<u64>) -> laravel::Result<()> {
        let mut pending = vec![(table, keys)];
        let mut seen = std::collections::BTreeSet::new();
        while let Some((table, keys)) = pending.pop() {
            let keys = keys
                .into_iter()
                .filter(|key| seen.insert((table, *key)))
                .collect::<Vec<_>>();
            if keys.is_empty() {
                continue;
            }
            for inbound in inbound_foreign_keys(table).await? {
                let Some(owned) = OWNED_TABLES.iter().find(|owned| owned.table == inbound.table) else {
                    if unclassified_rows_reference(&inbound, &keys).await? {
                        return Err(WorkspaceViolation::Unjudged {
                            column: format!("{}.{}", inbound.table, inbound.column),
                        }
                        .into());
                    }
                    continue;
                };
                let found = (owned.rows)(self.workspace.id, inbound.column, keys.clone()).await?;
                if found.outside {
                    return Err(WorkspaceViolation::OutsideWorkspace.into());
                }
                if inbound.cascades && !found.inside.is_empty() {
                    pending.push((owned.table, found.inside));
                }
            }
        }
        Ok(())
    }

    /// The join rows of `P` that tie the row `owner_id` (in the `owner` column) to rows named by the
    /// `related` column: `ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id).sync(&ids)`.
    ///
    /// Both columns must be declared in [`WorkspaceOwned::REFERENCES`], so each end is checked like
    /// a reference on `create`: a parent row of this workspace, or a user who is a member.
    pub fn pivot<P: JoinRow>(&self, owner: Column<P, u64>, owner_id: u64, related: Column<P, u64>) -> Pivot<'_, P> {
        Pivot {
            door: self,
            owner,
            owner_id,
            related,
        }
    }

    /// Creates a workspace owned by `owner_user_id`, who becomes its `owner` member in the same
    /// transaction (which joins the caller's), and returns the door into it, so the caller can
    /// provision the rest (the first team) in that transaction.
    ///
    /// The slug is PHP's: `Str::slug(name)` (`workspace` when empty) plus `-` and six random
    /// lowercase letters or digits. A slug already taken (by a row, or by a concurrent insert that
    /// wins the unique index) is retried with a new suffix five times, then `-YmdHis` is tried.
    /// `join_policy` must be one of [`JOIN_POLICIES`]; normalising the name and the policy is the
    /// caller's, as PHP's `WorkspaceProvisioner` does. An owner id that names no user is
    /// `ForeignParent { column: "owner_user_id", model: "User" }`.
    ///
    /// `owner_user_id` must be the authenticated principal, never an id taken from input.
    pub async fn create_workspace(owner_user_id: u64, name: &str, join_policy: &str) -> laravel::Result<Self> {
        Self::__create_workspace_with_suffixes(owner_user_id, name, join_policy, || {
            laravel::str::random(6).to_lowercase()
        })
        .await
    }

    /// [`create_workspace`](Self::create_workspace) with the slug suffixes drawn from `suffix`, so a
    /// test can force a collision. Plumbing: the architecture test rejects it outside this file.
    #[doc(hidden)]
    pub async fn __create_workspace_with_suffixes(
        owner_user_id: u64,
        name: &str,
        join_policy: &str,
        mut suffix: impl FnMut() -> String + Send,
    ) -> laravel::Result<Self> {
        if !JOIN_POLICIES.contains(&join_policy) {
            return Err(laravel::Error::msg(format!("unknown join policy `{join_policy}`")));
        }
        db::transaction(async |_| {
            if User::find(owner_user_id).await?.is_none() {
                return Err(WorkspaceViolation::ForeignParent {
                    column: "owner_user_id",
                    model: "User",
                }
                .into());
            }
            let workspace = insert_with_unique_slug(name, owner_user_id, join_policy, &mut suffix).await?;
            create!(WorkspaceMember {
                workspace_id: workspace.id,
                user_id: owner_user_id,
                role: "owner",
                joined_at: laravel::now(),
            })
            .await?;
            Ok(Self {
                workspace,
                user_id: owner_user_id,
                role: "owner".to_owned(),
            })
        })
        .await
    }

    /// Applies `changes` to this door's own workspace row and returns it as stored. Only the
    /// columns in [`WORKSPACE_EDITABLE`] may change (PHP's settings form edits `name` and the
    /// `settings` JSON); any other changed column is `Immutable` and rolls the update back. Who may
    /// edit (PHP: `owner` or `admin`) is the handler's policy.
    ///
    /// `settings` is replaced whole: to change some of its keys, use
    /// [`update_workspace_with`](Self::update_workspace_with), which hands over the locked row.
    /// Never fill `settings` from raw input. Afterwards the returned row is authoritative, not
    /// [`workspace`](Self::workspace), which still holds the row this door was opened with.
    pub async fn update_workspace(&self, changes: impl Fill<Workspace>) -> laravel::Result<Workspace> {
        self.update_workspace_with(move |_| changes).await
    }

    /// [`update_workspace`](Self::update_workspace), with the changes built from the workspace row
    /// as locked inside the transaction, so validated keys can be merged into `settings` without
    /// losing a concurrent edit: `ws.update_workspace_with(|locked| merge(locked.settings.clone(), input))`.
    pub async fn update_workspace_with<F: Fill<Workspace>>(
        &self,
        changes: impl FnOnce(&Workspace) -> F + Send,
    ) -> laravel::Result<Workspace> {
        let id = self.workspace.id;
        db::transaction(async |_| {
            let before = Workspace::query()
                .filter(Workspace::id.eq(id))
                .lock_for_update()
                .first()
                .await?
                .ok_or(WorkspaceViolation::OutsideWorkspace)?;
            let mut current = before.clone();
            let changes = changes(&before);
            UpdateBuilder::new(&mut current).fill(changes).await?;
            let after = Workspace::find(id).await?.ok_or(WorkspaceViolation::OutsideWorkspace)?;
            for field in Workspace::META.columns {
                let editable = WORKSPACE_EDITABLE.contains(&field.name) || field.name == "updated_at";
                if !editable && (field.value)(&before) != (field.value)(&after) {
                    return Err(WorkspaceViolation::Immutable { column: field.name }.into());
                }
            }
            Ok(after)
        })
        .await
    }

    /// The row with `key` in this workspace, not soft-deleted, locked until the transaction ends.
    async fn locked<M: WorkspaceOwned>(&self, key: M::Key) -> laravel::Result<M> {
        self.query::<M>()
            .filter(M::META.key.eq(key))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| WorkspaceViolation::OutsideWorkspace.into())
    }

    /// The door into the workspace with this `slug` for `user_id`, or `None` when no such
    /// workspace exists or the user is not a member (the caller cannot tell which).
    ///
    /// `user_id` must be the authenticated principal, never an id taken from input.
    pub async fn for_member_by_slug(slug: &str, user_id: u64) -> laravel::Result<Option<Self>> {
        match Workspace::first_where(Workspace::slug.eq(slug)).await? {
            Some(workspace) => Self::for_member(workspace, user_id).await,
            None => Ok(None),
        }
    }

    /// Adds one to `column` of `row` and returns the new value, for numbering such as a team's
    /// `issue_counter`.
    ///
    /// One `UPDATE .. SET column = column + 1` (scoped like [`update`](Self::update), touching
    /// `updated_at` as PHP's `update` does) followed by a read of the value inside the same
    /// transaction. On InnoDB the `UPDATE` holds the row's exclusive lock until the caller's
    /// transaction ends, so two transactions can never get the same value. Run it inside the
    /// transaction that uses the value.
    pub async fn increment<M: WorkspaceOwned>(&self, row: &M, column: Column<M, u64>) -> laravel::Result<u64> {
        let name = column.name();
        let is_identity = name == M::META.key.name()
            || M::WORKSPACE_ID.is_some_and(|workspace_id| workspace_id.name() == name)
            || M::REFERENCES.iter().any(|reference| reference.column == name);
        if is_identity || !M::COUNTERS.iter().any(|counter| counter.name() == name) {
            return Err(WorkspaceViolation::NotACounter { column: column.name() }.into());
        }
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            self.query::<M>()
                .filter(M::META.key.eq(key.clone()))
                .increment(column, 1)
                .await?;
            let value = self.query::<M>().filter(M::META.key.eq(key)).value(column).await?;
            Ok(value.ok_or(WorkspaceViolation::OutsideWorkspace)?)
        })
        .await
    }

    /// Checks every [`WorkspaceOwned::REFERENCES`] of `row`: each non-null parent id names a row of
    /// this workspace that is not soft-deleted, and each user id names a member.
    ///
    /// `create` checks every reference; `update` checks only the references whose value changed.
    pub async fn verify_references<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<()> {
        self.check_references(None, row).await
    }

    /// `verify_references`, limited to the references whose value differs from `before`.
    async fn check_references<M: WorkspaceOwned>(&self, before: Option<&M>, row: &M) -> laravel::Result<()> {
        for reference in M::REFERENCES {
            let Some(id) = reference.id(row)? else {
                continue;
            };
            if let Some(before) = before
                && reference.id(before)? == Some(id)
            {
                continue;
            }
            if !reference.admits(self, id).await? {
                return Err(reference.violation().into());
            }
        }
        Ok(())
    }

    async fn has_member(&self, user_id: u64) -> laravel::Result<bool> {
        self.query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.eq(user_id))
            .exists()
            .await
    }

    /// A relationship to eager-load (`.with(..)`) or `load` on rows this door returned, whose related
    /// rows are loaded through their own workspace condition and soft-delete filter, so a related
    /// row outside this workspace is never loaded. What the caller gets instead depends on the
    /// relationship: a required `BelongsTo<T>` whose parent is filtered out fails the whole query
    /// with an error (the framework refuses a missing required parent); an optional
    /// `BelongsTo<Option<T>>` would load `None`, and a `HasMany` only the children in this
    /// workspace. Rows copied from PHP are not guaranteed to reference their own workspace only, so
    /// this is the only sanctioned way to load a relationship.
    #[track_caller]
    pub fn related<M, R>(&self, relation: R) -> Eager<M, R::Related>
    where
        M: Model,
        R: Relation<M>,
        R::Related: WorkspaceOwned,
    {
        let workspace_id = self.workspace.id;
        relation.query(move |query| scoped(query, workspace_id))
    }

    /// The door for `user_id` into `workspace`, or `None` when they are not a member.
    ///
    /// `user_id` must be the authenticated principal (the session user, or the MCP token's user),
    /// never an id taken from input: whoever passes an id gets that user's door.
    pub async fn for_member(workspace: Workspace, user_id: u64) -> laravel::Result<Option<Self>> {
        let membership = WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.eq(workspace.id) & WorkspaceMember::user_id.eq(user_id))
            .first()
            .await?;

        Ok(membership.map(|membership| Self {
            workspace,
            user_id,
            role: membership.role,
        }))
    }
}

/// The join rows between one owner row and the rows of another column, from
/// [`CurrentWorkspace::pivot`]. Every write runs in one transaction that joins the caller's, and
/// none dispatches model events (PHP's `attach`/`detach`/`sync` write the join table directly).
pub struct Pivot<'a, P> {
    door: &'a CurrentWorkspace,
    owner: Column<P, u64>,
    owner_id: u64,
    related: Column<P, u64>,
}

/// What [`Pivot::sync`] changed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub attached: Vec<u64>,
    pub detached: Vec<u64>,
}

impl<P: JoinRow> Pivot<'_, P> {
    /// Adds a join row for each id not joined yet and returns those ids (PHP's
    /// `syncWithoutDetaching`, and `firstOrCreate` for a join model). An id outside the workspace,
    /// or a user who is not a member, refuses the whole call with the reference's violation.
    pub async fn attach(&self, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        db::transaction(async |_| {
            let existing = self.joined().await?;
            self.insert(ids.iter().copied().filter(|id| !existing.contains(id)))
                .await
        })
        .await
    }

    /// Removes the join rows to `ids` and returns the ids that were joined.
    pub async fn detach(&self, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        db::transaction(async |_| {
            let existing = self.joined().await?;
            let mut detached = Vec::new();
            for id in ids {
                if existing.contains(id) && !detached.contains(id) {
                    detached.push(*id);
                }
            }
            self.remove(&detached).await?;
            Ok(detached)
        })
        .await
    }

    /// Makes `ids` exactly the joined rows: removes the others, adds the missing ones.
    pub async fn sync(&self, ids: &[u64]) -> laravel::Result<Synced> {
        db::transaction(async |_| {
            let existing = self.joined().await?;
            let detached = existing
                .iter()
                .copied()
                .filter(|id| !ids.contains(id))
                .collect::<Vec<_>>();
            self.remove(&detached).await?;
            let attached = self
                .insert(ids.iter().copied().filter(|id| !existing.contains(id)))
                .await?;
            Ok(Synced { attached, detached })
        })
        .await
    }

    /// The ids joined to the owner now, locked until the transaction ends, after checking that both
    /// columns are declared references and that the owner is in the workspace.
    async fn joined(&self) -> laravel::Result<Vec<u64>> {
        if self.owner.name() == self.related.name() {
            return Err(laravel::Error::msg(format!(
                "`{}.{}` cannot be both ends of a join",
                P::META.name,
                self.owner.name()
            )));
        }
        let pair = [self.owner.name(), self.related.name()];
        if !P::JOINED.iter().all(|joined| pair.contains(joined)) {
            return Err(laravel::Error::msg(format!(
                "`{}` joins {:?}, not {pair:?}",
                P::META.name,
                P::JOINED
            )));
        }
        let owner = self.reference(self.owner)?;
        self.reference(self.related)?;
        if !owner.admits_locked(self.door, self.owner_id).await? {
            return Err(owner.violation().into());
        }
        let rows = self
            .door
            .query::<P>()
            .filter(self.owner.eq(self.owner_id))
            .lock_for_update()
            .get()
            .await?;
        Ok(rows.iter().map(|row| *self.related.get(row)).collect())
    }

    async fn insert(&self, ids: impl Iterator<Item = u64>) -> laravel::Result<Vec<u64>> {
        let mut attached = Vec::new();
        for id in ids {
            if attached.contains(&id) {
                continue;
            }
            let mut create = CreateBuilder::<P>::new()
                .set(self.owner, self.owner_id)
                .set(self.related, id)
                .quietly();
            if let Some(workspace_id) = P::WORKSPACE_ID {
                create = create.set(workspace_id, self.door.workspace.id);
            }
            let inserted = db::transaction(async |_| create.await).await;
            let row = match inserted {
                Ok(row) => row,
                Err(error) if db::is_unique_violation(&error) && self.is_joined(id).await? => continue,
                Err(error) => return Err(foreign_key_violation::<P>(error)),
            };
            self.door.admit(&row).await?;
            attached.push(id);
        }
        Ok(attached)
    }

    /// Whether the owner is joined to `id` now (a locking read, so a row another transaction just
    /// committed is seen).
    async fn is_joined(&self, id: u64) -> laravel::Result<bool> {
        Ok(self
            .door
            .query::<P>()
            .filter(self.owner.eq(self.owner_id) & self.related.eq(id))
            .lock_for_update()
            .first()
            .await?
            .is_some())
    }

    async fn remove(&self, ids: &[u64]) -> laravel::Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        self.door
            .query::<P>()
            .filter(self.owner.eq(self.owner_id) & self.related.is_in(ids.to_vec()))
            .delete()
            .await?;
        Ok(())
    }

    fn reference(&self, column: Column<P, u64>) -> laravel::Result<&'static Reference<P>> {
        P::REFERENCES
            .iter()
            .find(|reference| reference.column == column.name())
            .ok_or_else(|| {
                laravel::Error::msg(format!(
                    "`{}.{}` is not a declared reference",
                    P::META.name,
                    column.name()
                ))
            })
    }
}

/// The `join_policy` values PHP accepts (`WorkspaceProvisioner::JOIN_POLICIES`).
pub const JOIN_POLICIES: &[&str] = &["open", "request", "private"];

/// The workspace columns [`CurrentWorkspace::update_workspace`] may change.
pub const WORKSPACE_EDITABLE: &[&str] = &["name", "settings"];

/// Inserts the workspace under PHP's `WorkspaceProvisioner::uniqueSlug`: five suffixed slugs, then
/// a timestamped one. Each insert runs in its own savepoint, so a slug the unique index refuses
/// (taken meanwhile) moves on to the next.
async fn insert_with_unique_slug(
    name: &str,
    owner_user_id: u64,
    join_policy: &str,
    suffix: &mut (impl FnMut() -> String + Send),
) -> laravel::Result<Workspace> {
    let mut base = slug(name);
    if base.is_empty() {
        base = "workspace".to_owned();
    }
    let candidates = (0..5)
        .map(|_| format!("{base}-{}", suffix()))
        .chain([format!("{base}-{}", laravel::now().strftime("%Y%m%d%H%M%S"))])
        .collect::<Vec<_>>();
    let last = candidates.len() - 1;
    for (attempt, slug) in candidates.into_iter().enumerate() {
        let inserted = db::transaction(async |_| {
            create!(Workspace {
                name,
                slug,
                owner_user_id,
                join_policy,
            })
            .await
        })
        .await;
        match inserted {
            Err(error) if attempt < last && db::is_unique_violation(&error) => continue,
            other => return other,
        }
    }
    unreachable!("the last candidate returns")
}

/// Laravel's `Str::slug($title)`: transliterated to ASCII, `@` read as `at`, lowercased, anything
/// but letters, digits, whitespace and `-`/`_` dropped, and runs of those separators and whitespace
/// collapsed to one `-`, trimmed.
fn slug(title: &str) -> String {
    let ascii = deunicode::deunicode(title).replace('@', "-at-").to_lowercase();
    let kept = ascii
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_'))
        .collect::<String>();
    kept.split(|c: char| c.is_whitespace() || matches!(c, '-' | '_'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Proof that the caller is a running console command, which the operator functions require.
///
/// The only constructor takes the [`Console`] the framework hands a command handler, and the
/// application cannot construct a `Console` (the framework keeps its constructors internal), so an
/// HTTP handler or a job can never hold one.
///
/// It borrows that console and is neither `Clone` nor `Copy`, so it cannot outlive the command or
/// be kept in a `static` or in application state.
#[derive(Debug)]
pub struct Operator<'c>(PhantomData<&'c ()>);

impl<'c> Operator<'c> {
    pub fn of(_console: &'c Console) -> Self {
        Self(PhantomData)
    }
}

/// The roles `user:create` may give (`owner` comes only with creating a workspace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorRole {
    Admin,
    Member,
    Guest,
}

impl OperatorRole {
    pub const ALL: [Self; 3] = [Self::Admin, Self::Member, Self::Guest];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
            Self::Guest => "guest",
        }
    }
}

/// Every workspace as `(id, name)`, ordered by name: a deliberate cross-tenant read for console
/// operators (PHP: `Workspace::orderBy('name')->pluck('name', 'id')`). The architecture test lets
/// only `src/console/**` reference it.
pub async fn list_workspaces_for_operator(_operator: &Operator<'_>) -> laravel::Result<Vec<(u64, String)>> {
    let workspaces = Workspace::query().order_by(Workspace::name).get().await?;
    Ok(workspaces
        .into_iter()
        .map(|workspace| (workspace.id, workspace.name))
        .collect())
}

/// Makes `user_id` a member of `workspace_id` with `role`, for console operators; an existing
/// membership is left untouched (PHP's `firstOrCreate`). Both must exist. Runs in one transaction
/// that joins the caller's. The architecture test lets only `src/console/**` reference it.
pub async fn add_member_as_operator(
    _operator: &Operator<'_>,
    workspace_id: u64,
    user_id: u64,
    role: OperatorRole,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        if Workspace::find(workspace_id).await?.is_none() {
            return Err(laravel::Error::msg(format!("workspace #{workspace_id} does not exist")));
        }
        if User::find(user_id).await?.is_none() {
            return Err(laravel::Error::msg(format!("user #{user_id} does not exist")));
        }
        let exists = WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.eq(workspace_id) & WorkspaceMember::user_id.eq(user_id))
            .lock_for_update()
            .exists()
            .await?;
        if !exists {
            create!(WorkspaceMember {
                workspace_id,
                user_id,
                role: role.as_str(),
                joined_at: laravel::now(),
            })
            .await?;
        }
        Ok(())
    })
    .await
}

/// A foreign key into a table: the referencing table and column, and whether deleting the
/// referenced row deletes the referencing ones.
struct Inbound {
    table: String,
    column: String,
    cascades: bool,
}

/// Every foreign key into `table`, from the database's own catalogue.
async fn inbound_foreign_keys(table: &str) -> laravel::Result<Vec<Inbound>> {
    let rows: Vec<(String, String, String)> = db::query!(
        "SELECT k.TABLE_NAME, k.COLUMN_NAME, r.DELETE_RULE
         FROM information_schema.KEY_COLUMN_USAGE k
         JOIN information_schema.REFERENTIAL_CONSTRAINTS r
           ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME
         WHERE k.TABLE_SCHEMA = DATABASE() AND k.REFERENCED_TABLE_NAME = {table}
         ORDER BY k.TABLE_NAME, k.COLUMN_NAME"
    )
    .select_as()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(table, column, rule)| Inbound {
            table,
            column,
            cascades: rule == "CASCADE",
        })
        .collect())
}

/// Whether any row of a table with no classified model points at `keys`.
async fn unclassified_rows_reference(inbound: &Inbound, keys: &[u64]) -> laravel::Result<bool> {
    let table = inbound.table.as_str();
    let column = col(format!("{table}.{}", inbound.column));
    let referencing = db::table(table.to_owned())
        .filter(column.is_in(keys.to_vec()))
        .shared_lock()
        .count()
        .await?;
    Ok(referencing > 0)
}

/// The rows of an owned table that point at some keys: whether any lies outside the workspace,
/// and the keys of those inside it.
struct Dependants {
    outside: bool,
    inside: Vec<u64>,
}

type FindDependants = fn(u64, String, Vec<u64>) -> Pin<Box<dyn Future<Output = laravel::Result<Dependants>> + Send>>;

/// An owned model's table and how to find its rows by a column, for [`CurrentWorkspace::force_delete`].
struct OwnedTable {
    table: &'static str,
    rows: FindDependants,
}

const fn owned_table<C: WorkspaceOwned + Model<Key = u64>>() -> OwnedTable {
    OwnedTable {
        table: C::META.table,
        rows: dependants::<C>,
    }
}

fn dependants<C: WorkspaceOwned + Model<Key = u64>>(
    workspace_id: u64,
    column: String,
    keys: Vec<u64>,
) -> Pin<Box<dyn Future<Output = laravel::Result<Dependants>> + Send>> {
    Box::pin(async move {
        // Counted rather than negated: a row whose ownership predicate is NULL (unknown) is
        // neither inside nor `NOT inside`, and must count as outside.
        let column = col(format!("{}.{column}", C::META.table));
        let all = __query::<C>()
            .filter(column.clone().is_in(keys.clone()))
            .shared_lock()
            .count()
            .await?;
        let inside = __query::<C>()
            .filter(column.is_in(keys))
            .filter(C::in_workspace(workspace_id))
            .shared_lock()
            .get()
            .await?
            .iter()
            .map(|row| *C::META.key.get(row))
            .collect::<Vec<_>>();
        Ok(Dependants {
            outside: all != inside.len() as u64,
            inside,
        })
    })
}

/// Every workspace-owned model. The architecture test checks it against its classification, so a
/// new owned model cannot be missing here.
const OWNED_TABLES: &[OwnedTable] = &[
    owned_table::<WorkspaceMember>(),
    owned_table::<Team>(),
    owned_table::<WorkflowState>(),
    owned_table::<Issue>(),
    owned_table::<Project>(),
    owned_table::<ProjectMilestone>(),
    owned_table::<ProjectLabel>(),
    owned_table::<ProjectTeam>(),
    owned_table::<Label>(),
    owned_table::<IssueLabel>(),
    owned_table::<TeamMember>(),
    owned_table::<Cycle>(),
    owned_table::<UserFavourite>(),
    owned_table::<IssueActivity>(),
    owned_table::<Plan>(),
];

/// The tables of [`OWNED_TABLES`], for the architecture test.
#[doc(hidden)]
pub fn __owned_tables() -> Vec<&'static str> {
    OWNED_TABLES.iter().map(|owned| owned.table).collect()
}

/// `query` narrowed to the workspace's rows that are not soft-deleted.
fn scoped<M: WorkspaceOwned>(query: Builder<M>, workspace_id: u64) -> Builder<M> {
    let query = query.filter(M::in_workspace(workspace_id));
    match M::DELETED_AT {
        Some(deleted_at) => query.filter(deleted_at.is_null()),
        None => query,
    }
}

/// Every membership of `user_id`, oldest first (the first one is the default workspace), each with
/// its `workspace` loaded. Keyed by the user, so it opens no door: it is for the workspace switcher.
///
/// `user_id` must be the authenticated principal (the session user, or the MCP token's user),
/// never an id taken from input: whoever passes an id learns that user's workspaces.
pub async fn memberships_of(user_id: u64) -> laravel::Result<Vec<WorkspaceMember>> {
    WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .with(WorkspaceMember::workspace)
        .order_by(WorkspaceMember::id)
        .get()
        .await
}

/// What [`resolve_workspace`] left in the request for the [`CurrentWorkspace`] extractor.
#[derive(Clone, Debug)]
enum Resolution {
    Member(Box<CurrentWorkspace>),
    NoWorkspace,
}

/// PHP's `ResolveWorkspace`: route `{workspace}` slug, then the session's `current_workspace_id`,
/// then the user's first membership. A resolved workspace the user is not a member of is a `403`.
/// Guests pass through untouched; the auth middleware deals with them.
#[middleware]
pub async fn resolve_workspace(auth: Auth<User>, mut request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Ok(next.run(request).await);
    };

    let resolution = match resolve(&request, user.id).await? {
        Some(workspace) => {
            let door = CurrentWorkspace::for_member(workspace, user.id)
                .await?
                .ok_or_else(|| laravel::abort_with(403, NOT_A_MEMBER))?;
            request.session()?.put(SESSION_KEY, door.workspace.id);
            Resolution::Member(Box::new(door))
        }
        None => Resolution::NoWorkspace,
    };
    request.extensions_mut().insert(resolution);

    Ok(next.run(request).await)
}

async fn resolve(request: &Request, user_id: u64) -> laravel::Result<Option<Workspace>> {
    if let Some(slug) = request.route("workspace").filter(|slug| !slug.is_empty())
        && let Some(workspace) = Workspace::first_where(Workspace::slug.eq(slug)).await?
    {
        return Ok(Some(workspace));
    }

    if let Some(id) = session_workspace_id(request)?
        && let Some(workspace) = Workspace::find(id).await?
    {
        return Ok(Some(workspace));
    }

    let first_membership = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .order_by(WorkspaceMember::id)
        .first()
        .await?;
    match first_membership {
        Some(membership) => Workspace::find(membership.workspace_id).await,
        None => Ok(None),
    }
}

/// PHP accepts an int or a string of digits.
fn session_workspace_id(request: &Request) -> laravel::Result<Option<u64>> {
    let value: Option<serde_json::Value> = request.session()?.get(SESSION_KEY);
    Ok(match value {
        Some(serde_json::Value::Number(number)) => number.as_u64(),
        Some(serde_json::Value::String(digits)) if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
            digits.parse().ok()
        }
        _ => None,
    })
}

/// Hands a handler the workspace [`resolve_workspace`] resolved, without querying again.
///
/// No workspace at all is a `403` (PHP redirects to onboarding, a Phase 1 page). A route without the
/// middleware is a programming error and fails with a `500`.
impl<S: Send + Sync> FromRequestParts<S> for CurrentWorkspace {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> laravel::Result<Self> {
        match parts.extensions.get::<Resolution>() {
            Some(Resolution::Member(door)) => Ok(door.as_ref().clone()),
            Some(Resolution::NoWorkspace) => Err(laravel::abort_with(403, "No active workspace.")),
            None => Err(laravel::Error::msg(
                "CurrentWorkspace needs the `resolve_workspace` middleware on this route",
            )),
        }
    }
}
