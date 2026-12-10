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
use laravel::db::{self, Builder, Condition, Value};
use laravel::errors::Status;
use laravel::http::{Next, middleware};
use laravel::model::{__query, Column, Eager, IntoCreate, Model, Relation};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::models::User;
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
                let model = create.await?;
                self.verify_references(&model).await?;
                let owned = self
                    .query_with_trashed::<M>()
                    .filter(M::META.key.eq(M::META.key.get(&model).clone()))
                    .exists()
                    .await?;
                if !owned {
                    return Err(WorkspaceViolation::OutsideWorkspace.into());
                }
                Ok(model)
            })
            .await
        }
    }

    /// Updates `row` and returns it as stored, e.g. `ws.update(&issue, |changes| changes.title("x"))`.
    ///
    /// `changes` gets the model's typed update builder for an `UPDATE` whose `WHERE` holds this
    /// workspace's condition and excludes soft-deleted rows, so a row of another workspace (however
    /// the caller got it) is never touched. In one transaction that joins the caller's, the row is
    /// then read back through the door and checked with [`verify_references`](Self::verify_references).
    /// A row that is not (or no longer, say after a `workspace_id` change) in this workspace is a
    /// [`WorkspaceViolation::OutsideWorkspace`]; any refusal rolls the update back. `updated_at` is
    /// set like any model update. Mass updates run no model hooks or events.
    pub async fn update<M: WorkspaceOwned>(
        &self,
        row: &M,
        changes: impl FnOnce(M::MassUpdate) -> M::MassUpdate,
    ) -> laravel::Result<M> {
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            changes(self.query::<M>().filter(M::META.key.eq(key.clone())).update()).await?;
            let row = self
                .query::<M>()
                .filter(M::META.key.eq(key))
                .first()
                .await?
                .ok_or(WorkspaceViolation::OutsideWorkspace)?;
            self.verify_references(&row).await?;
            Ok(row)
        })
        .await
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
    /// `create` calls it. Code that updates a foreign key of a workspace-owned row must call it on
    /// the updated row inside the same `db::transaction`, so a refusal rolls the update back.
    pub async fn verify_references<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<()> {
        for reference in M::REFERENCES {
            let Some(id) = reference.id(row)? else {
                continue;
            };
            let violation = match reference.target {
                Target::Parent { model, is_visible } => {
                    (!is_visible(self, id).await?).then_some(WorkspaceViolation::ForeignParent {
                        column: reference.column,
                        model,
                    })
                }
                Target::Member => (!self.has_member(id).await?).then_some(WorkspaceViolation::NotAMember {
                    column: reference.column,
                }),
            };
            if let Some(violation) = violation {
                return Err(violation.into());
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
