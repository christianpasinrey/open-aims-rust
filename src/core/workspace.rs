//! The only door to workspace-owned data.
//!
//! PHP constrained every query with a global Eloquent scope (`BelongsToWorkspace`). Laravel Rust has
//! no global scopes and no soft-delete filtering, so a workspace-owned model is read and created
//! only through a [`CurrentWorkspace`], which exists only for a member of that workspace. The
//! architecture test `no_unscoped_queries_on_workspace_owned_models` rejects any other query entry
//! point on these models outside this file.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::marker::PhantomData;
use std::panic::Location;
use std::pin::Pin;

use laravel::auth::{Auth, RememberToken};
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::console::Console;
use laravel::db::{self, AssertSqlSafe, Builder, Condition, Value, col};
use laravel::errors::Status;
use laravel::hash::Password;
use laravel::http::{Next, middleware};
use laravel::model::{
    __delete, __query, Column, CreateBuilder, Eager, Fill, IntoCreate, Model, Relation, UpdateBuilder, create,
};
use laravel::prelude::*;
use laravel::time::{SignedDuration, Timestamp};

use crate::core::text::slug;
use crate::models::User;
use crate::modules::agents::models::AgentProfile;
use crate::modules::changes::models::PullRequestFile;
use crate::modules::clients::models::{Client, ClientInvitation, ClientTeam};
use crate::modules::cycles::models::{Cycle, CycleResource};
use crate::modules::favourites::models::UserFavourite;
use crate::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLink, GithubLinkedPullRequest, GithubPullRequest, GithubRepo,
    GithubWebhookEvent, LINKABLE_ISSUE, LINKABLE_PROJECT, SOURCE_BRANCH, SOURCE_PULL_REQUEST,
};
use crate::modules::graphs::models::{
    Graph, GraphEdge, GraphNode, GraphReference, OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT,
};
use crate::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
use crate::modules::issues::models::{
    Attachment, Comment, InboxRead, Issue, IssueActivity, IssueRelation, IssueResource, IssueSubscription, Reaction,
};
use crate::modules::media::models::{
    CYCLE_RESOURCE_MEDIA, DELIVERY_MEDIA, ISSUE_RESOURCE_MEDIA, Media, PROJECT_RESOURCE_MEDIA,
};
use crate::modules::offers::models::{
    Offer, OfferDeck, OfferImage, OfferPackage, OfferPackageDependency, OfferPackageIssue,
};
use crate::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
use crate::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use crate::modules::review::models::{Decision, Delivery, IssueCriterion, IssueQuestion};
use crate::modules::support::models::{SupportTicket, SupportTicketFile, SupportWidget};
use crate::modules::teams::models::{IssueLabel, Label, Team, TeamMember, WorkflowState};
use crate::modules::telegram::models::{TelegramBatch, TelegramPendingEvent};
use crate::modules::views::models::IssueView;
use crate::modules::workspaces::models::{Workspace, WorkspaceInvitation, WorkspaceJoinRequest, WorkspaceMember};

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

    /// The rows a write may leave in the workspace: what a freshly inserted row (and the rows of
    /// [`CurrentWorkspace::insert_all`]) must match, besides having all its parents live. By default
    /// `in_workspace`; a model may narrow it, never widen it.
    ///
    /// Only inserts check it ([`CurrentWorkspace::create`], the pivot inserts; `insert_all` refuses a
    /// model that narrows it). [`CurrentWorkspace::update`] reads the row back by `in_workspace`
    /// alone, so a narrowing may only name columns of this model that are [`Self::IMMUTABLE`] (or the
    /// key, `workspace_id`): otherwise an update could move a row out of `created_in`. Pinned by the
    /// test `created_in_narrows_only_on_immutable_columns` over every owned model.
    fn created_in(workspace_id: u64) -> Condition {
        Self::in_workspace(workspace_id)
    }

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

    /// Whether [`CurrentWorkspace::create`] may insert rows of this model. `false` for rows that
    /// only the door's named functions write (`WorkspaceMember`: a membership comes from creating a
    /// workspace, an invitation, joining, a decision or a console operator, never from a form).
    const CREATABLE: bool = true;

    /// Whether [`CurrentWorkspace::trash`] and [`CurrentWorkspace::force_delete`] may remove rows of
    /// this model. `false` for `WorkspaceMember`: PHP has no path that removes a member, and one
    /// that does gets a named function that refuses to leave the workspace without an owner.
    const REMOVABLE: bool = true;

    /// Whether [`CurrentWorkspace::update`] and [`CurrentWorkspace::restore`] may change rows of
    /// this model. `false` when every column that matters is written by named functions only
    /// (`WorkspaceInvitation`: [`CurrentWorkspace::invite`] and accepting or declining;
    /// `WorkspaceJoinRequest`: [`join_workspace`] and [`CurrentWorkspace::decide_join_request`]).
    const UPDATABLE: bool = true;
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
        /// Whether every id of a list is a row [`CurrentWorkspace::query`] sees, in one read.
        all_visible: for<'a> fn(&'a CurrentWorkspace, Vec<u64>) -> Check<'a>,
        /// [`owned_through`] the parent on `table.column`: what `in_workspace` is for a model owned
        /// through this reference.
        owns: fn(&'static str, &'static str, u64) -> Condition,
        /// Whether the parent is owned by its own `workspace_id` alone ([`directly_owned`]).
        directly_owned: fn() -> bool,
        /// The workspaces the parent row with this id may belong to ([`EventScope::for_row`]'s
        /// candidates; `in_workspace` decides).
        workspaces: fn(u64, usize) -> Candidates,
    },
    Member,
}

type Check<'a> = Pin<Box<dyn Future<Output = laravel::Result<bool>> + Send + 'a>>;

/// A column holding a row id: `u64`, or `Option<u64>` when the reference is optional.
pub trait IdColumn {}
impl IdColumn for u64 {}
impl IdColumn for Option<u64> {}

impl<M> Reference<M> {
    /// `column` points at a row of `P`, which must be in the workspace, not soft-deleted and not
    /// owned through a soft-deleted parent.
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
                all_visible: parents_are_visible::<P>,
                owns: parent_owns::<P>,
                directly_owned: directly_owned::<P>,
                workspaces: parent_workspaces::<P>,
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
    /// soft-deleted nor under a soft-deleted parent, or a member.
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

    /// Whether every id of `ids` may be stored in this column (see [`admits`](Self::admits)), with
    /// one read whatever their number: [`CurrentWorkspace::insert_all`]'s check.
    async fn admits_all(&self, door: &CurrentWorkspace, ids: Vec<u64>) -> laravel::Result<bool> {
        match self.target {
            Target::Parent { all_visible, .. } => all_visible(door, ids).await,
            Target::Member => {
                let wanted = ids.len();
                let members = door
                    .query::<WorkspaceMember>()
                    .filter(WorkspaceMember::user_id.is_in(ids))
                    .pluck(WorkspaceMember::user_id)
                    .await?;
                Ok(members.into_iter().collect::<BTreeSet<_>>().len() == wanted)
            }
        }
    }

    /// Whether a locking read of the row this column names runs no subquery: a parent owned by its
    /// own `workspace_id`, or a user's membership.
    fn locks_directly(&self) -> bool {
        match self.target {
            Target::Parent { directly_owned, .. } => directly_owned(),
            Target::Member => directly_owned::<WorkspaceMember>(),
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

/// The distinct non-null ids `rows` hold in `column` (rows of [`CurrentWorkspace::insert_all`]); a
/// value of another type is an error.
fn ids_in(column: &'static str, rows: &[Vec<(&'static str, Value<'static>)>]) -> laravel::Result<Vec<u64>> {
    let mut ids = BTreeSet::new();
    for row in rows {
        match row.iter().find(|(name, _)| *name == column).map(|(_, value)| value) {
            None | Some(Value::UnsignedInteger(None)) => {}
            Some(Value::UnsignedInteger(Some(id))) => {
                ids.insert(*id);
            }
            Some(other) => {
                return Err(laravel::Error::msg(format!(
                    "`{column}` is not an id column: {other:?}"
                )));
            }
        }
    }
    Ok(ids.into_iter().collect())
}

/// Whether every id of `ids` names a row of `P` the door sees, with one read.
fn parents_are_visible<P: WorkspaceOwned + Model<Key = u64>>(door: &CurrentWorkspace, ids: Vec<u64>) -> Check<'_> {
    Box::pin(async move {
        let wanted = ids.len();
        let found = door
            .query::<P>()
            .filter(P::META.key.is_in(ids))
            .pluck(P::META.key)
            .await?;
        Ok(found.into_iter().collect::<BTreeSet<_>>().len() == wanted)
    })
}

/// [`owned_through`] the parent `P` on the column `table.column`, known by name.
fn parent_owns<P: WorkspaceOwned + Model<Key = u64>>(
    table: &'static str,
    column: &'static str,
    workspace_id: u64,
) -> Condition {
    let parents = __query::<P>().filter(P::in_workspace(workspace_id));
    let parents = match P::DELETED_AT {
        Some(deleted_at) if !TRASHED_PARENTS.with(Cell::get) => parents.filter(deleted_at.is_null()),
        _ => parents,
    };
    col(format!("{table}.{column}")).is_in(parents.select_column(P::META.key))
}

/// The workspace ids the ownership comparisons below render their conditions with: two, so a scope
/// that ignores its argument cannot compare equal by chance.
const PROBE_WORKSPACES: [u64; 2] = [1, 2];

/// Whether `M`'s scope is its own `workspace_id` column alone, so a locking read of one of its rows
/// by key runs no subquery (a subquery is a plain read, which would open the transaction's snapshot
/// before the lock is granted; Phase 3 close-out, m7).
fn directly_owned<M: WorkspaceOwned>() -> bool {
    M::WORKSPACE_ID.is_some_and(|workspace_id| {
        PROBE_WORKSPACES
            .into_iter()
            .all(|probe| same_sql::<M>(M::in_workspace(probe), workspace_id.eq(probe)))
    })
}

/// `M`'s `workspace_id` column when a statement by key alone is sound for it: `M` owned by that
/// column alone and not soft-deleting (a key-alone statement cannot skip a trashed row). Otherwise
/// an error naming `path`, before any statement.
fn key_alone_owner<M: WorkspaceOwned>(path: &str) -> laravel::Result<Column<M, u64>> {
    let Some(workspace_id) = M::WORKSPACE_ID.filter(|_| directly_owned::<M>()) else {
        return Err(laravel::Error::msg(format!(
            "{path} locks and writes by key alone: `{}` must be owned by its own workspace_id",
            M::META.name
        )));
    };
    if M::DELETED_AT.is_some() {
        return Err(laravel::Error::msg(format!(
            "{path} locks and writes by key alone, so it cannot skip trashed rows: `{}` soft-deletes",
            M::META.name
        )));
    }
    Ok(workspace_id)
}

/// Whether a row of `M` is in the workspace exactly when [`CurrentWorkspace::insert_all`]'s checks
/// pass: `M` is owned by the `workspace_id` the door stamps, or through one declared parent reference
/// that the batch check reads. Compared as compiled SQL, so any other scope fails closed.
fn ownership_is_checked<M: WorkspaceOwned>() -> bool {
    let narrowed = !PROBE_WORKSPACES
        .into_iter()
        .all(|probe| same_sql::<M>(M::created_in(probe), M::in_workspace(probe)));
    if narrowed {
        return false;
    }
    directly_owned::<M>()
        || M::REFERENCES.iter().any(|reference| match reference.target {
            Target::Parent { owns, .. } => PROBE_WORKSPACES
                .into_iter()
                .all(|probe| same_sql::<M>(M::in_workspace(probe), owns(M::META.table, reference.column, probe))),
            Target::Member => false,
        })
}

/// Whether two conditions compile to the same SQL text and bindings on `M`'s table.
fn same_sql<M: Model>(one: Condition, other: Condition) -> bool {
    let sql = |condition| {
        db::table(M::META.table)
            .filter(condition)
            .to_sql()
            .map(|sql| format!("{sql:?}"))
    };
    matches!((sql(one), sql(other)), (Ok(one), Ok(other)) if one == other)
}

/// One row for [`CurrentWorkspace::insert_all`]: the columns it sets, each typed by the model's own
/// column constant (`NewRow::new().set(GraphEdge::graph_id, graph.id)`), so the door reads every
/// value before it writes anything. A column left out gets its database default.
pub struct NewRow<M> {
    values: Vec<(&'static str, Value<'static>)>,
    model: PhantomData<fn() -> M>,
}

impl<M: Model> NewRow<M> {
    pub fn new() -> Self {
        Self {
            values: Vec::new(),
            model: PhantomData,
        }
    }

    /// Sets `column` to `value`, replacing a value set before.
    #[must_use]
    pub fn set<T: Into<Value<'static>>>(mut self, column: Column<M, T>, value: T) -> Self {
        let value = value.into();
        match self.values.iter_mut().find(|(name, _)| *name == column.name()) {
            Some((_, existing)) => *existing = value,
            None => self.values.push((column.name(), value)),
        }
        self
    }
}

impl<M: Model> Default for NewRow<M> {
    fn default() -> Self {
        Self::new()
    }
}

/// Rows per `INSERT` in [`CurrentWorkspace::insert_all`] (PHP's ingest inserts chunks of 500).
const INSERT_CHUNK: usize = 500;

/// Keys bound into one statement by the force-delete walk and [`CurrentWorkspace::force_delete_all`]
/// (far below MySQL's 65,535 placeholders per statement).
const KEY_CHUNK: usize = 500;

/// The rows `chunk` (sorted, deduplicated keys, at most [`KEY_CHUNK`]) of `M` locked `FOR UPDATE` by
/// key alone, each with the value of `column` (its owner, re-read by the locking read), in key
/// order. One statement: a `UNION ALL` of point reads `(SELECT key, column FROM t WHERE key = ? FOR
/// UPDATE)`, one per key in ascending order, so MySQL plans every branch `const` on the primary key
/// and InnoDB takes a record lock (`REC_NOT_GAP`) on each row named and on nothing else, whatever
/// share of the table the keys are. A single `WHERE key IN (…) FOR UPDATE` is planned as a full scan
/// of the primary key when the keys are a large share of a small table, and that scan X-locks every
/// row it reads with its gap, other workspaces' rows and the supremum included (Task 4.7, finding F1;
/// fix round 1, I3). A key naming no row is skipped; its point read locks the gap where it would sit,
/// so the callers pass keys they have just read from the table.
async fn point_locks<M: Model<Key = u64>>(column: Column<M, u64>, chunk: &[u64]) -> laravel::Result<Vec<(u64, u64)>> {
    if chunk.is_empty() {
        return Ok(Vec::new());
    }
    let branches = chunk.iter().map(|key| {
        __query::<M>()
            .filter(M::META.key.eq(*key))
            .lock_for_update()
            .select_column(M::META.key)
            .add_select([column.expr()])
    });
    let mut rows: Vec<(u64, u64)> = db::union_all(branches).get().await?;
    rows.sort_unstable();
    Ok(rows)
}

/// `` `name` ``: a table or column name from a model's constants, never from input. Only ASCII
/// letters, digits and `_` are quoted; anything else is refused, since the name also lands inside an
/// optimizer-hint comment ([`primary_key_hint`]), where a `*/` would end the comment and a backquote
/// the identifier (review 4.7, hardening; every model constant passes).
fn quoted(name: &str) -> laravel::Result<String> {
    if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
        return Err(laravel::Error::msg(format!(
            "refusing to quote the identifier {name:?} in a hand-written statement"
        )));
    }
    Ok(format!("`{name}`"))
}

/// Every name a hinted write of the operation will quote, checked by [`quoted`] before the operation
/// sends its first statement (the point locks come before the write; Phase 4 final fix wave, task 4.8
/// review m4: a refusal used to come after the chunk's locks).
fn quotable(names: &[&str]) -> laravel::Result<()> {
    names.iter().try_for_each(|name| quoted(name).map(|_| ()))
}

/// The optimizer hint that keeps a key-alone write on the primary key: `/*+ INDEX(`t` PRIMARY) */`.
/// Without it MySQL plans `WHERE key IN (…)` over a large share of a small table as a scan (`EXPLAIN`
/// `index` for an `UPDATE`, `ALL` for a `DELETE`), which locks every row it reads with its gap, other
/// workspaces' rows and the supremum included (Task 4.7 fix round 1, I3); with it the plan is `range`
/// on `PRIMARY` and the locks are record locks on the rows named (fix round 2, measured at 25 keys of
/// 60 rows of two workspaces, on a 3-row table, and naming every row of the caller's among another
/// workspace's). The query builder cannot emit a hint, so these two statements are written here by
/// hand: names from the model's constants, every value bound.
fn primary_key_hint(table: &str) -> laravel::Result<String> {
    Ok(format!("/*+ INDEX({} PRIMARY) */", quoted(table)?))
}

/// The connection `M`'s queries run on (the model's own, else the default; as the framework's
/// builder resolves it), so a hand-written statement joins the transaction that the builder's point
/// locks of the same rows run in (review 4.7 m3; no model names a connection today).
fn connection_of<M: Model>() -> laravel::Result<db::Connection> {
    match M::META.connection {
        Some(name) => db::connection(name),
        None => db::default_connection(),
    }
}

/// `?, ?, …` for `count` values.
fn placeholders(count: usize) -> String {
    vec!["?"; count].join(", ")
}

/// Deletes the rows `keys` of `M` (locked by the caller; at most [`KEY_CHUNK`]) in one statement,
/// `DELETE /*+ INDEX(t PRIMARY) */ FROM t WHERE key IN (…)` ([`primary_key_hint`]). Returns how many
/// rows went.
async fn hinted_delete<M: Model<Key = u64>>(keys: &[u64]) -> laravel::Result<u64> {
    if keys.is_empty() {
        return Ok(0);
    }
    let sql = format!(
        "DELETE {} FROM {} WHERE {} IN ({})",
        primary_key_hint(M::META.table)?,
        quoted(M::META.table)?,
        quoted(M::META.key.name())?,
        placeholders(keys.len())
    );
    let mut query = connection_of::<M>()?.query(AssertSqlSafe(sql));
    for key in keys {
        query = query.bind(*key);
    }
    query.update().await
}

/// Sets `column` (and `updated_at` when `M` has it) to `at` on the rows `keys` of `M` (locked by the
/// caller; at most [`KEY_CHUNK`]) in one statement, `UPDATE /*+ INDEX(t PRIMARY) */ t SET … WHERE key
/// IN (…)` ([`primary_key_hint`]). Returns how many rows changed.
async fn hinted_touch<M: Model<Key = u64>>(column: &str, at: Timestamp, keys: &[u64]) -> laravel::Result<u64> {
    if keys.is_empty() {
        return Ok(0);
    }
    let stamps_updated_at = M::META.columns.iter().any(|field| field.name == UPDATED_AT);
    let mut set = format!("{} = ?", quoted(column)?);
    if stamps_updated_at {
        set.push_str(&format!(", {} = ?", quoted(UPDATED_AT)?));
    }
    let sql = format!(
        "UPDATE {} {} SET {set} WHERE {} IN ({})",
        primary_key_hint(M::META.table)?,
        quoted(M::META.table)?,
        quoted(M::META.key.name())?,
        placeholders(keys.len())
    );
    let mut query = connection_of::<M>()?.query(AssertSqlSafe(sql)).bind(at);
    if stamps_updated_at {
        query = query.bind(at);
    }
    for key in keys {
        query = query.bind(*key);
    }
    query.update().await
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
    #[error("{model} rows are written only through the door's named functions.")]
    #[status(403)]
    NamedPathsOnly { model: &'static str },
    #[error("`{table}` rows still belong to this row; delete them (and their files) first.")]
    #[status(403)]
    PolymorphicDependants { table: &'static str },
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

/// The column a bulk soft delete stamps besides `deleted_at`, when the model has it.
const UPDATED_AT: &str = "updated_at";

/// The column [`CurrentWorkspace::insert_all`] stamps besides `updated_at`, when the model has it.
const CREATED_AT: &str = "created_at";

/// `M`'s `deleted_at`, or an error for a model PHP does not soft-delete.
fn soft_deletes<M: WorkspaceOwned>() -> laravel::Result<Column<M, Option<Timestamp>>> {
    M::DELETED_AT.ok_or_else(|| laravel::Error::msg(format!("`{}` has no soft deletes", M::META.name)))
}

/// Ownership through a parent: the rows whose `foreign_key` points at a row of `P` in the workspace
/// that is not soft-deleted, nor owned through a soft-deleted row itself (PHP reaches such a row
/// only through its parent's `SoftDeletes` relation, so a comment of a trashed issue is a `404`).
///
/// Only the door's with-trashed paths ([`CurrentWorkspace::query_with_trashed`] and
/// [`CurrentWorkspace::force_delete`]) count the rows under a soft-deleted parent too.
pub fn owned_through<M, P>(foreign_key: Column<M, u64>, workspace_id: u64) -> Condition
where
    P: WorkspaceOwned + Model<Key = u64>,
{
    let parents = __query::<P>().filter(P::in_workspace(workspace_id));
    let parents = match P::DELETED_AT {
        Some(deleted_at) if !TRASHED_PARENTS.with(Cell::get) => parents.filter(deleted_at.is_null()),
        _ => parents,
    };
    foreign_key.is_in(parents.select_column(P::META.key))
}

/// [`owned_through`] a parent named by a NULLABLE column (a GitHub webhook delivery's installation):
/// a row whose column is NULL belongs to no workspace, so it is never read, written nor deleted
/// through the door. The explicit `IS NOT NULL` (redundant for reads: `NULL IN (…)` is not true)
/// also keeps this scope from compiling like the reference's own, so
/// [`CurrentWorkspace::insert_all`] (whose batch check skips NULL ids) and
/// [`CurrentWorkspace::force_delete_owned_by`] refuse the model: its rows go through `create`,
/// whose read-back refuses a NULL owner.
pub fn owned_through_nullable<M, P>(foreign_key: Column<M, Option<u64>>, workspace_id: u64) -> Condition
where
    P: WorkspaceOwned + Model<Key = u64>,
{
    let parents = __query::<P>().filter(P::in_workspace(workspace_id));
    let parents = match P::DELETED_AT {
        Some(deleted_at) if !TRASHED_PARENTS.with(Cell::get) => parents.filter(deleted_at.is_null()),
        _ => parents,
    };
    foreign_key.is_not_null() & foreign_key.is_in(parents.select_column(P::META.key))
}

thread_local! {
    /// Set only while [`owned_whatever_parents`] builds a condition. A condition is built
    /// synchronously (no `await` between setting and resetting), so the flag never leaks into
    /// another task's condition.
    static TRASHED_PARENTS: Cell<bool> = const { Cell::new(false) };
}

/// `M::in_workspace`, with the rows owned through a soft-deleted parent (at any depth) counted too:
/// ownership alone, for the with-trashed paths. Every other caller of `in_workspace` gets the rows
/// whose parents are all live.
fn owned_whatever_parents<M: WorkspaceOwned>(workspace_id: u64) -> Condition {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            TRASHED_PARENTS.with(|flag| flag.set(self.0));
        }
    }
    let _reset = Reset(TRASHED_PARENTS.with(|flag| flag.replace(true)));
    M::in_workspace(workspace_id)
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

    /// A query of `M`'s rows in this workspace, without soft-deleted rows and without rows owned
    /// through a soft-deleted parent (a comment or a plan of a trashed issue, a milestone or a plan
    /// of a trashed project).
    ///
    /// Further `filter` calls are added with `and`, so they can only narrow it.
    pub fn query<M: WorkspaceOwned>(&self) -> Builder<M> {
        scoped(__query::<M>(), self.workspace.id)
    }

    pub fn reads(&self) -> Reads {
        Reads {
            workspace_id: self.workspace.id,
        }
    }

    /// A query of `M`'s rows in this workspace, soft-deleted rows included, and rows owned through
    /// a soft-deleted parent too: the explicit opt-in to see what PHP reaches with `withTrashed`.
    pub fn query_with_trashed<M: WorkspaceOwned>(&self) -> Builder<M> {
        __query::<M>().filter(owned_whatever_parents::<M>(self.workspace.id))
    }

    /// `M`'s rows in this workspace whose parents are all live, the row's own `deleted_at` aside: what
    /// a write may leave behind (`create`, the read-back of `update`) and what `restore` may revive.
    fn under_live_parents<M: WorkspaceOwned>(&self) -> Builder<M> {
        debug_assert!(
            !TRASHED_PARENTS.with(Cell::get),
            "a narrow door path ran inside a widened condition"
        );
        __query::<M>().filter(M::in_workspace(self.workspace.id))
    }

    /// Creates a row of `M` in this workspace.
    ///
    /// `workspace_id` always comes from the door: a value the draft sets is overwritten. A key the
    /// draft sets is kept: the door cannot see which columns a draft sets (the framework keeps a
    /// create builder's values private, hence `insert_all`'s `NewRow`); no caller sets one (Task 4.2,
    /// review n2, pinned by `create_honours_a_drafted_key_pin`). The insert
    /// runs in a transaction that rolls back with a [`WorkspaceViolation`] (a `403`) when the row
    /// is not in this workspace or [`verify_references`](Self::verify_references) refuses it.
    #[track_caller]
    pub fn create<M: WorkspaceOwned>(&self, draft: impl IntoCreate<M>) -> impl Future<Output = laravel::Result<M>> {
        let mut create = draft.__into_create(Location::caller());
        if let Some(workspace_id) = M::WORKSPACE_ID {
            create = create.set(workspace_id, self.workspace.id);
        }

        async move {
            if !M::CREATABLE {
                return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
            }
            db::transaction(async |_| {
                let model = create.await.map_err(foreign_key_violation::<M>)?;
                self.admit(&model).await?;
                if let Some(graph) = (&model as &dyn std::any::Any).downcast_ref::<Graph>() {
                    self.share_graph_owner(graph).await?;
                }
                Ok(model)
            })
            .await
        }
    }

    /// A new graph's owner, read again `FOR SHARE` by key (a current read: a record lock on the live
    /// row, never a range), and for a milestone its project too (`admit` checked them with a plain
    /// read, whose snapshot may predate a trash or a force delete). The lock is held until the
    /// creator's transaction ends, so a force delete that holds the owner (or, for a milestone, its
    /// project) makes the create wait and then find the owner gone: a graph is never inserted for an
    /// owner a concurrent force delete has judged graph-less (Task 4.3, controller item A; Task 4.1
    /// review M3). An owner of an unknown type, or one gone or out of the workspace, is
    /// `OutsideWorkspace`.
    async fn share_graph_owner(&self, graph: &Graph) -> laravel::Result<()> {
        let id = graph.owner_id;
        let live = match graph.owner_type.as_str() {
            OWNER_ISSUE => self
                .query::<Issue>()
                .filter(Issue::id.eq(id))
                .shared_lock()
                .first()
                .await?
                .is_some(),
            OWNER_PROJECT => self.shared_project(id).await?,
            OWNER_MILESTONE => match self
                .query::<ProjectMilestone>()
                .filter(ProjectMilestone::id.eq(id))
                .shared_lock()
                .first()
                .await?
            {
                Some(milestone) => self.shared_project(milestone.project_id).await?,
                None => false,
            },
            _ => false,
        };
        if live {
            Ok(())
        } else {
            Err(WorkspaceViolation::OutsideWorkspace.into())
        }
    }

    /// Whether the live project `id` of this workspace exists, read `FOR SHARE` by key.
    async fn shared_project(&self, id: u64) -> laravel::Result<bool> {
        Ok(self
            .query::<Project>()
            .filter(Project::id.eq(id))
            .shared_lock()
            .first()
            .await?
            .is_some())
    }

    /// The checks a freshly inserted row must pass before its transaction commits: its references,
    /// then its ownership, through parents that are all live (a plan of a trashed issue is
    /// `OutsideWorkspace`).
    async fn admit<M: WorkspaceOwned>(&self, model: &M) -> laravel::Result<()> {
        self.verify_references(model).await?;
        let owned = self
            .under_live_parents::<M>()
            .filter(M::created_in(self.workspace.id))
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
    /// `FOR UPDATE` (a row of another workspace, a soft-deleted one or one owned through a
    /// soft-deleted parent is `OutsideWorkspace`), the
    /// changes are written to that locked row like the model's own `update` (only changed columns,
    /// `updated_at` stamped only when something changed, hooks and `Updated` events as usual), and
    /// the row is read back through the door. Then:
    /// - a row that left the workspace (a `workspace_id` or parent change), or moved under a
    ///   soft-deleted parent, is `OutsideWorkspace`;
    /// - a changed key, `workspace_id`, `deleted_at`, counter or [`WorkspaceOwned::IMMUTABLE`]
    ///   column is `Immutable`;
    /// - each reference whose value changed must pass the same check as on `create`; unchanged
    ///   references are left alone, valid or not.
    ///
    /// Any refusal rolls the update back.
    pub async fn update<M: WorkspaceOwned>(&self, row: &M, changes: impl Fill<M>) -> laravel::Result<M> {
        if !M::UPDATABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            let before = self.locked::<M>(key.clone()).await?;
            let mut current = before.clone();
            UpdateBuilder::new(&mut current)
                .fill(changes)
                .await
                .map_err(foreign_key_violation::<M>)?;
            let after = self
                .under_live_parents::<M>()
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
    /// `FOR UPDATE` first, so a row of another workspace, one already trashed or one owned through a
    /// trashed parent is `OutsideWorkspace` (PHP never loads a trashed row without `withTrashed`).
    /// Trash children before their parent (PHP's project delete trashes its milestones first).
    ///
    /// Quiet, as PHP's soft delete fires no `updated`: no `Updated` event is dispatched (the
    /// model's `updating` hook, if any, still runs). Code PHP attached to `deleted`/`trashed`
    /// observers is called explicitly after `trash`.
    pub async fn trash<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<()> {
        if !M::REMOVABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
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
    /// trashed rows included, with `FOR UPDATE`; a row of another workspace, one that is not
    /// trashed or one owned through a parent that is still trashed is `OutsideWorkspace` (restore
    /// the parent first). Like PHP's `restore`, which saves the model, `Updated` is dispatched and
    /// `updated_at` is stamped.
    pub async fn restore<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<M> {
        if !M::UPDATABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        let deleted_at =
            M::DELETED_AT.ok_or_else(|| laravel::Error::msg(format!("`{}` has no soft deletes", M::META.name)))?;
        let key = M::META.key.get(row).clone();
        db::transaction(async |_| {
            let mut current = self
                .under_live_parents::<M>()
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

    /// Soft-deletes, with one `UPDATE`, every row of `M` that `filter` matches among the rows
    /// [`query`](Self::query) sees (this workspace, not trashed, under live parents), setting
    /// `deleted_at` and `updated_at` to `at`: PHP's `Model::query()->where(..)->update(['deleted_at'
    /// => $now])` in the project trash cascade, so every row gets the same instant. No hooks and no
    /// events, as PHP's query `update`. Joins the caller's transaction. Returns how many rows changed.
    /// A model without [`WorkspaceOwned::DELETED_AT`] is an error.
    pub async fn trash_all<M: WorkspaceOwned>(&self, filter: Condition, at: Timestamp) -> laravel::Result<u64> {
        if !M::REMOVABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        let deleted_at = soft_deletes::<M>()?;
        let mut values = db::Values::new().set(deleted_at.name(), at);
        if M::META.columns.iter().any(|field| field.name == UPDATED_AT) {
            values = values.set(UPDATED_AT, at);
        }
        self.query::<M>().filter(filter).update_values(values).await
    }

    /// Un-trashes, with one `UPDATE`, every trashed row of `M` in this workspace that `filter`
    /// matches and whose parents are all live (a milestone of a project that is still trashed stays
    /// trashed: restore the parent first), setting `deleted_at` to `NULL` and `updated_at` to now: PHP's
    /// query `update(['deleted_at' => null])` in the project restore. No hooks and no events. Joins
    /// the caller's transaction. Returns how many rows changed. A model without
    /// [`WorkspaceOwned::DELETED_AT`] is an error.
    pub async fn restore_all<M: WorkspaceOwned>(&self, filter: Condition) -> laravel::Result<u64> {
        if !M::UPDATABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        let deleted_at = soft_deletes::<M>()?;
        self.under_live_parents::<M>()
            .filter(deleted_at.is_not_null())
            .filter(filter)
            .update_values(db::Values::new().set(deleted_at.name(), None::<Timestamp>))
            .await
    }

    /// PHP's `Model::query()->insert($chunk)` for many rows: writes `rows` with one `INSERT` per 500
    /// rows (per run of rows that set the same columns), with no hooks and no model events, in one
    /// transaction that joins the caller's, and returns the number of rows inserted. An empty list
    /// runs no statement.
    ///
    /// Before anything is written, and for the whole batch:
    /// - `CREATABLE = false` is `NamedPathsOnly`;
    /// - the row's workspace must follow from what the door checks: the door stamps `workspace_id`
    ///   (a value a row sets is overwritten) when `in_workspace` is exactly that column, or
    ///   `in_workspace` is exactly [`owned_through`] a declared parent reference, whose check below
    ///   is then the row's ownership. Any other model (a graph, whose owner decides too; a plan) is
    ///   refused with an error: its rows go through [`create`](Self::create);
    /// - a row that sets the key is an error (the database chooses it);
    /// - every declared reference is checked ONCE per column, for the distinct ids of the whole
    ///   batch (one read each): each must name a parent row [`query`](Self::query) sees, or a member.
    ///   One id outside the workspace, naming no row or under a trashed parent, in any row, refuses
    ///   the whole call with that reference's violation.
    ///
    /// The timestamps the model has are stamped with now when a row leaves them out. A unique key
    /// the batch violates fails the call and nothing of it stays.
    pub async fn insert_all<M: WorkspaceOwned>(&self, rows: Vec<NewRow<M>>) -> laravel::Result<u64> {
        if !M::CREATABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        if rows.is_empty() {
            return Ok(0);
        }
        if !ownership_is_checked::<M>() {
            return Err(laravel::Error::msg(format!(
                "insert_all cannot prove the workspace of `{}` rows from its columns: create them with ws.create",
                M::META.name
            )));
        }
        let now = Value::Timestamp(Some(laravel::now().timestamp()));
        let mut stamped = Vec::with_capacity(rows.len());
        for row in rows {
            let mut values = row.values;
            if values.iter().any(|(column, _)| *column == M::META.key.name()) {
                return Err(laravel::Error::msg(format!(
                    "insert_all sets no key of `{}`: the database chooses it",
                    M::META.name
                )));
            }
            if let Some(workspace_id) = M::WORKSPACE_ID {
                values.retain(|(column, _)| *column != workspace_id.name());
                values.push((workspace_id.name(), Value::UnsignedInteger(Some(self.workspace.id))));
            }
            for timestamp in [CREATED_AT, UPDATED_AT] {
                let has = M::META.columns.iter().any(|field| field.name == timestamp);
                if has && !values.iter().any(|(column, _)| *column == timestamp) {
                    values.push((timestamp, now.clone()));
                }
            }
            values.sort_by_key(|(column, _)| M::META.columns.iter().position(|field| field.name == *column));
            stamped.push(values);
        }
        db::transaction(async |_| {
            for reference in M::REFERENCES {
                let ids = ids_in(reference.column, &stamped)?;
                if !ids.is_empty() && !reference.admits_all(self, ids).await? {
                    return Err(reference.violation().into());
                }
            }
            let mut inserted = 0;
            let same_columns = |one: &Vec<(&str, Value)>, other: &Vec<(&str, Value)>| {
                one.len() == other.len() && one.iter().zip(other).all(|(left, right)| left.0 == right.0)
            };
            for run in stamped.chunk_by(same_columns) {
                for chunk in run.chunks(INSERT_CHUNK) {
                    let values = chunk
                        .iter()
                        .map(|row| {
                            row.iter().fold(db::Values::new(), |values, (column, value)| {
                                values.set(column, value.clone())
                            })
                        })
                        .collect::<Vec<_>>();
                    inserted += db::table(M::META.table)
                        .insert(values)
                        .await
                        .map_err(foreign_key_violation::<M>)?;
                }
            }
            Ok(inserted)
        })
        .await
    }

    /// `SELECT group, COUNT(*) | COUNT(DISTINCT distinct) FROM M WHERE <the door's scope> AND filter
    /// GROUP BY group ORDER BY count DESC, group ASC [LIMIT top]`: PHP's grouped counts
    /// (`COUNT(DISTINCT ..)` of the map's hotspots and graph counts), as `(group value, count)`
    /// pairs. The scope is [`query`](Self::query)'s (this workspace, no trashed rows, live parents),
    /// and `filter` is its own AND group after it, so it can only narrow. Every column is a typed
    /// column of `M` (no name from input), and the order and the cut run in SQL.
    pub async fn count_by<M: WorkspaceOwned, T: IdColumn>(
        &self,
        filter: Condition,
        group: Column<M, T>,
        distinct: Option<Column<M, u64>>,
        top: Option<u64>,
    ) -> laravel::Result<Vec<(Option<u64>, u64)>> {
        let count = || match distinct {
            Some(column) => column.expr().count_distinct(),
            None => col("*").count(),
        };
        let query = self
            .query::<M>()
            .filter(filter)
            .select_column(group)
            .select((group.expr(), count().alias("aggregate")))
            .group_by([group.expr()])
            .order_by(count().desc())
            .order_by(group.expr().asc());
        let query = match top {
            Some(top) => query.limit(top),
            None => query,
        };
        let rows: Vec<(Option<u64>, i64)> = query.get().await?;
        Ok(rows
            .into_iter()
            .map(|(group, count)| (group, u64::try_from(count).unwrap_or_default()))
            .collect())
    }

    /// Deletes `row` for good: PHP's `delete()` on a model without soft deletes, `forceDelete()` on
    /// one with them. The row is read through the door like [`query_with_trashed`](Self::query_with_trashed)
    /// (trashed rows and rows under a trashed parent included: a trashed issue's plans are deleted
    /// before the issue), with `FOR UPDATE`, so a row of another workspace is `OutsideWorkspace`.
    /// The model's `deleting` hook runs and
    /// `Deleted` is dispatched, as PHP fires `deleting`/`deleted`.
    ///
    /// The schema's `ON DELETE` actions do not know about workspaces, so before deleting, every row
    /// the delete would reach through a foreign key (read from the database, and followed through
    /// `CASCADE` into the rows it deletes) must be in this workspace: a row of another workspace is
    /// `OutsideWorkspace`, and a row of a table with no classified model is refused too, since its
    /// workspace cannot be told. Rows in this workspace then follow the schema's actions, as in PHP.
    pub async fn force_delete<M: WorkspaceOwned + Model<Key = u64>>(&self, row: &M) -> laravel::Result<()> {
        if !M::REMOVABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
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

    /// [`force_delete`](Self::force_delete) for every row of `M` that `filter` matches among the rows
    /// [`query_with_trashed`](Self::query_with_trashed) sees, with a few statements per [`KEY_CHUNK`]
    /// rows, never per row:
    /// 1. the matching keys, read plainly (no lock: a locking range read would gap-lock the index it
    ///    scans, which may not be scoped by workspace; when nothing matches, nothing is locked);
    /// 2. per chunk of keys: those rows locked `FOR UPDATE` by key alone (a current read served by the
    ///    primary key: record locks on the rows found only), the same walk of the foreign keys
    ///    `force_delete` runs over the locked keys, and one `DELETE` of exactly them, by key alone.
    ///
    /// By key alone because any other predicate let MySQL pick another index and take next-key locks
    /// on its range: with `filter`, the graphs' owner index (not scoped by workspace); with the scope
    /// only, the workspace index, whose range borders other workspaces' entries. Both plans are pinned
    /// by `EXPLAIN` in the real-server suite. A matched row cannot leave the workspace between the read
    /// and the lock through the door: `M` must be owned by its own `workspace_id`, which the door never
    /// changes; any other model is refused (an error, before any statement). The locking statement
    /// does not rely on that alone: it also selects each row's current `workspace_id` (only its
    /// select list, so the plan is unchanged) and any row no longer in this workspace (a raw update, an
    /// explicit-id insert reusing a deleted key) is `OutsideWorkspace` before the walk or the delete,
    /// and the whole call rolls back (Task 4.2, review M1; forced in the real-server suite). `filter` is
    /// checked by the plain read only: name only columns that never change (graphs: `owner_type` and
    /// `owner_id` are `IMMUTABLE`), or a row changed between the read and the lock is deleted all the
    /// same.
    ///
    /// So it removes exactly what one `force_delete` per row removes, the schema's cascades included,
    /// and refuses where any of them would (a dependant of another workspace or of an unclassified
    /// table, media, plans or graphs left); a refusal in any chunk rolls the whole call back. Joins
    /// the caller's transaction. Returns how many rows were deleted (0 when nothing matches: a key of
    /// another workspace and one that names no row are alike). A row that matches only after the plain
    /// read is not deleted. For the project force delete (D68): the project is trashed first, so
    /// `Graph::created_in` refuses a new graph of it or of its milestones. A creator whose snapshot
    /// predates the trash (a handler that reads the owner, then creates, in one transaction) is caught
    /// when its insert precedes `force_delete(project)`'s polymorphic graph count, a current read that
    /// then refuses the whole delete; an insert after the count waits for the delete (the accepted N1
    /// wait) and then reads its owner `FOR SHARE` by key (`share_graph_owner`, Task 4.3), a current
    /// read that finds the project gone, so the create is refused: no orphan graph is committed.
    ///
    /// Unlike `force_delete`, no `deleting` hook runs and no `Deleted` event is dispatched (PHP's
    /// query `delete()`): only for models whose delete has neither (no owned model has a `deleting`
    /// hook today). The matched keys are held in memory (8 bytes each; graphs per owner are unbounded,
    /// D70); no statement binds more than [`KEY_CHUNK`] of them.
    pub async fn force_delete_all<M: WorkspaceOwned + Model<Key = u64>>(
        &self,
        filter: Condition,
    ) -> laravel::Result<u64> {
        if !M::REMOVABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        quotable(&[M::META.table, M::META.key.name()])?;
        if !directly_owned::<M>() {
            return Err(laravel::Error::msg(format!(
                "force_delete_all locks and deletes by key alone: `{}` must be owned by its own workspace_id",
                M::META.name
            )));
        }
        let Some(workspace_id) = M::WORKSPACE_ID else {
            return Err(laravel::Error::msg(
                "force_delete_all: a directly owned model has its own workspace_id",
            ));
        };
        db::transaction(async |_| {
            let keys = self
                .query_with_trashed::<M>()
                .filter(filter)
                .order_by(M::META.key)
                .pluck(M::META.key)
                .await?;
            let mut deleted = 0;
            for chunk in keys.chunks(KEY_CHUNK) {
                // Point locks by key alone (see [`point_locks`]); each row's current `workspace_id` is
                // selected with it (a locking read is a current read), so a row that left this
                // workspace since the plain read refuses the whole call.
                let rows = point_locks::<M>(workspace_id, chunk).await?;
                if rows.iter().any(|(_, owner)| *owner != self.workspace.id) {
                    return Err(WorkspaceViolation::OutsideWorkspace.into());
                }
                let locked: Vec<u64> = rows.into_iter().map(|(key, _)| key).collect();
                if locked.is_empty() {
                    continue;
                }
                self.refuse_foreign_dependants(M::META.table, locked.clone()).await?;
                let count = locked.len() as u64;
                let gone = hinted_delete::<M>(&locked).await?;
                if gone != count {
                    // The keys are locked: a row cannot go before the delete. Fail closed all the same.
                    return Err(laravel::Error::msg(format!(
                        "force_delete_all deleted {gone} `{}` rows of the {count} it locked",
                        M::META.name
                    )));
                }
                deleted += gone;
            }
            Ok(deleted)
        })
        .await
    }

    /// Hard-deletes every row of `C` owned through the one row `parent` (`column` pointing at it), a
    /// few statements per [`KEY_CHUNK`] rows: PHP's `$graph->references()->delete()` and
    /// `$graph->edges()->delete()` (Task 4.3 fix round 1, review I4). In one transaction that joins the
    /// caller's, which must exist (an error outside one):
    /// 1. `parent` locked `FOR UPDATE` through the door, by key (a record lock; already held by the
    ///    caller, re-entrant): it is in this workspace and live, or `OutsideWorkspace`;
    /// 2. the keys of `C` with `column = parent` read plainly (no range lock on `column`'s index,
    ///    which other workspaces' parents share);
    /// 3. per chunk of keys, the same foreign-key walk `force_delete` runs, then one `DELETE` by key
    ///    alone; a chunk that deletes fewer rows than it read refuses the call.
    ///
    /// Refused before any statement (an error): `C` not `REMOVABLE`, and any `C` whose
    /// `in_workspace` is not exactly [`owned_through`] `P` by `column` (compared as compiled SQL), so
    /// the parent's lock proves every row's workspace. **Precondition (the caller's):** the caller
    /// has held `parent` locked since before its read view opened, and every writer of `C` rows of
    /// that parent locks it too (an insert's foreign-key check takes a shared lock on `parent`); the
    /// plain read then sees every row there is. The graph ingest holds its owner, then the graph,
    /// and only an ingest under that owner's lock writes a graph's references and edges. No hooks
    /// and no events (PHP's query `delete()`). Returns how many rows were deleted.
    pub async fn force_delete_owned_by<C, P>(&self, parent: &P, column: Column<C, u64>) -> laravel::Result<u64>
    where
        C: WorkspaceOwned + Model<Key = u64>,
        P: WorkspaceOwned + Model<Key = u64>,
    {
        if !C::REMOVABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: C::META.name }.into());
        }
        quotable(&[C::META.table, C::META.key.name()])?;
        let proven = PROBE_WORKSPACES
            .into_iter()
            .all(|probe| same_sql::<C>(C::in_workspace(probe), owned_through::<C, P>(column, probe)));
        if !proven {
            return Err(laravel::Error::msg(format!(
                "force_delete_owned_by: `{}` is not owned through `{}` by `{}` alone",
                C::META.name,
                P::META.name,
                column.name()
            )));
        }
        let parent_id = *P::META.key.get(parent);
        db::transaction(async |transaction| {
            if transaction.level() < 2 {
                return Err(laravel::Error::msg(
                    "force_delete_owned_by outside a transaction: the caller must hold the parent locked",
                ));
            }
            self.locked::<P>(parent_id).await?;
            let keys = __query::<C>()
                .filter(column.eq(parent_id))
                .order_by(C::META.key)
                .pluck(C::META.key)
                .await?;
            for chunk in keys.chunks(KEY_CHUNK) {
                // The rows locked by key alone (point locks, see [`point_locks`]); each row's current
                // parent is selected with it, so a row repointed since the plain read (a raw write:
                // the door keeps the column `IMMUTABLE`) refuses the whole call instead of being
                // deleted where it now lives (review 4.3 fix 1 N2, as `force_delete_all` since 4.2 M1).
                let rows = point_locks::<C>(column, chunk).await?;
                if rows.iter().any(|(_, owner)| *owner != parent_id) {
                    return Err(WorkspaceViolation::OutsideWorkspace.into());
                }
                self.refuse_foreign_dependants(C::META.table, chunk.to_vec()).await?;
                let gone = hinted_delete::<C>(chunk).await?;
                if gone != chunk.len() as u64 {
                    return Err(laravel::Error::msg(format!(
                        "force_delete_owned_by deleted {gone} `{}` rows of the {} it read",
                        C::META.name,
                        chunk.len()
                    )));
                }
            }
            Ok(keys.len() as u64)
        })
        .await
    }

    /// Sets `column` (a timestamp, such as a node's `last_referenced_at`) and `updated_at` to `at` on
    /// the rows `keys` of this workspace, PHP's `fill(['last_referenced_at' => now()])->save()` for
    /// rows whose other values did not change, without a read and a write per row (Task 4.3 fix round
    /// 1, review I4). By key alone, as `force_delete_all` (review 4.3 fix 1 N1): the keys sorted
    /// ascending, then per [`KEY_CHUNK`] keys the rows locked `FOR UPDATE` by key alone (selecting
    /// each row's current `workspace_id`; a row of another workspace refuses the whole call,
    /// `OutsideWorkspace`, fail closed as 4.2 M1; [`point_locks`]) and one `UPDATE` of exactly them,
    /// kept on the primary key by its hint ([`hinted_touch`]), so every statement is a point or range
    /// access on the primary key (pinned by `EXPLAIN` and by `data_locks` in the real-server suite)
    /// and locks only those rows, in ascending key order. A key naming no row is skipped. No hooks and
    /// no events. Joins the caller's transaction. Refused (an error, before any statement): `M` not
    /// `UPDATABLE`, not owned by its own `workspace_id`, soft-deleting (`DELETED_AT`: a key-alone
    /// statement cannot skip a trashed row; Task 4.4, review 4.3 fix 2 m2), and a `column` that is the key,
    /// `workspace_id`, `deleted_at`, `updated_at`, `created_at` or `IMMUTABLE`. Returns how many rows
    /// changed.
    pub async fn touch_all<M: WorkspaceOwned + Model<Key = u64>>(
        &self,
        keys: &[u64],
        column: Column<M, Option<Timestamp>>,
        at: Timestamp,
    ) -> laravel::Result<u64> {
        if !M::UPDATABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: M::META.name }.into());
        }
        let name = column.name();
        let frozen = name == M::META.key.name()
            || M::WORKSPACE_ID.is_some_and(|workspace_id| workspace_id.name() == name)
            || M::DELETED_AT.is_some_and(|deleted_at| deleted_at.name() == name)
            || [UPDATED_AT, CREATED_AT].contains(&name)
            || M::IMMUTABLE.contains(&name);
        if frozen {
            return Err(WorkspaceViolation::Immutable { column: name }.into());
        }
        quotable(&[M::META.table, M::META.key.name(), name, UPDATED_AT])?;
        let workspace_id = key_alone_owner::<M>("touch_all")?;
        let mut keys = keys.to_vec();
        keys.sort_unstable();
        keys.dedup();
        db::transaction(async |_| {
            let mut touched = 0;
            for chunk in keys.chunks(KEY_CHUNK) {
                let locked = self.lock_by_key_alone::<M>(workspace_id, chunk).await?;
                if locked.is_empty() {
                    continue;
                }
                // One `UPDATE` per chunk, kept on the primary key by its hint ([`hinted_touch`]).
                touched += hinted_touch::<M>(name, at, &locked).await?;
            }
            Ok(touched)
        })
        .await
    }

    /// Locks the rows `keys` of this workspace until the caller's transaction ends, writing nothing:
    /// [`touch_all`](Self::touch_all)'s lock without its `UPDATE` (Task 4.5, review 4.4 carried m1),
    /// for a caller that must hold rows it reads but does not write in the same ascending order as
    /// the rows it writes (the graph ingest's existing nodes). The keys sorted ascending and
    /// deduplicated, then per [`KEY_CHUNK`] keys one statement of point locks by key alone
    /// ([`point_locks`]: record locks on the rows named only; pinned by `EXPLAIN` and `data_locks` in
    /// the real-server suite); a row of another workspace refuses
    /// the whole call (`OutsideWorkspace`, fail closed as `touch_all`); a key naming no row is skipped.
    /// Refused with an error: `M` not owned by its own `workspace_id` and `M` soft-deleting
    /// (`DELETED_AT`: a key-alone lock cannot skip a trashed row), before any statement; outside a
    /// transaction (it would lock nothing), before any locking statement (the join of
    /// `db::transaction` has begun and rolls back). Returns how many rows it locked.
    pub async fn lock_all<M: WorkspaceOwned + Model<Key = u64>>(&self, keys: &[u64]) -> laravel::Result<u64> {
        let workspace_id = key_alone_owner::<M>("lock_all")?;
        let mut keys = keys.to_vec();
        keys.sort_unstable();
        keys.dedup();
        db::transaction(async |transaction| {
            if transaction.level() < 2 {
                return Err(laravel::Error::msg(
                    "lock_all outside a transaction locks nothing: call it inside db::transaction",
                ));
            }
            let mut locked = 0;
            for chunk in keys.chunks(KEY_CHUNK) {
                locked += self.lock_by_key_alone::<M>(workspace_id, chunk).await?.len() as u64;
            }
            Ok(locked)
        })
        .await
    }

    /// The rows `chunk` (sorted keys) of `M` locked `FOR UPDATE` by key alone in key order, with each
    /// row's current `workspace_id` selected; any row outside this workspace is `OutsideWorkspace`.
    /// The keys found.
    async fn lock_by_key_alone<M: WorkspaceOwned + Model<Key = u64>>(
        &self,
        workspace_id: Column<M, u64>,
        chunk: &[u64],
    ) -> laravel::Result<Vec<u64>> {
        let rows = point_locks::<M>(workspace_id, chunk).await?;
        if rows.iter().any(|(_, owner)| *owner != self.workspace.id) {
            return Err(WorkspaceViolation::OutsideWorkspace.into());
        }
        Ok(rows.into_iter().map(|(key, _)| key).collect())
    }

    /// Walks the foreign keys into `table` for the rows `keys`: a referencing row outside this
    /// workspace, or in a table no classified model owns, refuses the delete; the referencing rows
    /// of this workspace that `ON DELETE CASCADE` would delete are walked in turn.
    ///
    /// Every statement binds at most [`KEY_CHUNK`] keys: a table's keys are checked chunk by chunk,
    /// in the same order of checks as one statement over all of them would take.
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
            for chunk in keys.chunks(KEY_CHUNK) {
                refuse_polymorphic_dependants(table, chunk).await?;
            }
            for inbound in inbound_foreign_keys(table).await? {
                let Some(owned) = OWNED_TABLES.iter().find(|owned| owned.table == inbound.table) else {
                    for chunk in keys.chunks(KEY_CHUNK) {
                        if unclassified_rows_reference(&inbound, chunk).await? {
                            return Err(WorkspaceViolation::Unjudged {
                                column: format!("{}.{}", inbound.table, inbound.column),
                            }
                            .into());
                        }
                    }
                    continue;
                };
                let mut inside = Vec::new();
                for chunk in keys.chunks(KEY_CHUNK) {
                    let found = (owned.rows)(self.workspace.id, inbound.column.clone(), chunk.to_vec()).await?;
                    if found.outside {
                        return Err(WorkspaceViolation::OutsideWorkspace.into());
                    }
                    inside.extend(found.inside);
                }
                if inbound.cascades && !inside.is_empty() {
                    pending.push((owned.table, inside));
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

    /// Creates the account of an AI agent and makes it a `member`. Nobody signs in as it: its password
    /// is random and told to no one, and the login refuses agents; it works through its tokens.
    pub async fn enrol_agent(&self, name: &str, email: &str) -> laravel::Result<User> {
        self.require_admin("Only administrators can create agents.")?;
        db::transaction(async |_| {
            let agent = create!(User {
                name,
                email,
                password: Password::from(laravel::str::random(64)),
                email_verified_at: laravel::now(),
                is_agent: true,
            })
            .await?;
            create!(WorkspaceMember {
                workspace_id: self.workspace.id,
                user_id: agent.id,
                role: "member",
                joined_at: laravel::now(),
            })
            .await?;
            Ok(agent)
        })
        .await
    }

    /// Applies `changes` to this door's own workspace row and returns it as stored. Only the
    /// columns in [`WORKSPACE_EDITABLE`] may change (PHP's settings form edits `name` and the
    /// `settings` JSON; the agents' page, their instructions); any other changed column is `Immutable` and rolls the update back. Who may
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

    /// `row` read again through the door with `FOR UPDATE`, as stored now; a row of another workspace
    /// (directly or through its parent), a soft-deleted one or one owned through a soft-deleted
    /// parent is `OutsideWorkspace`. No events, no
    /// writes. The lock lasts until the caller's transaction ends, so call it inside the transaction
    /// that reads and then writes: demoting the current plan before inserting a new one, refusing a
    /// duplicate relation (lock both issues in id order), ensuring labels (lock the team). Outside a
    /// transaction the lock is released at once.
    pub async fn lock<M: WorkspaceOwned>(&self, row: &M) -> laravel::Result<M> {
        self.locked::<M>(M::META.key.get(row).clone()).await
    }

    /// Locks this door's own workspace row (`workspaces`, by primary key, `FOR UPDATE`: one record
    /// lock, no gap) until the caller's transaction ends. Takes no argument, reads nothing back,
    /// writes nothing.
    ///
    /// It serialises EVERY caller in the workspace, and every insert of a row with a foreign key to
    /// `workspaces` waits for it, not only while it is held but also while it is WAITING: InnoDB
    /// queues a new shared lock behind a waiting exclusive one, so a queued `lock_workspace` stalls
    /// every later foreign-key insert of the workspace (each bounded by `DB_LOCK_WAIT_TIMEOUT`) and
    /// can close a deadlock cycle with two writers that hold the workspace row and a team row in
    /// opposite order (task 3.11, review I1). So: only for rare, workspace-wide uniqueness decisions
    /// that a plain read cannot make safely and a locking probe would make with gap locks (team keys
    /// today), never for per-team, per-project or per-issue work (lock that row instead), and every
    /// caller must run again after a deadlock.
    ///
    /// Call it as the FIRST statement of the outermost transaction: its snapshot then opens after
    /// the lock, so plain reads see what earlier holders committed; called after an insert whose
    /// foreign-key check already took a shared lock on the row, two callers can deadlock upgrading
    /// it. Right after [`create_workspace`](Self::create_workspace) in the same transaction it is
    /// harmless: the row is this transaction's own insert. Outside a transaction it would lock
    /// nothing, so it is an error there.
    ///
    /// Callers: `teams::provisioner::create_team_with` (`POST /teams`, `teams-create`, and workspace
    /// onboarding after `create_workspace`), each root run again after a deadlock
    /// (`actions::deadlocks::retrying_deadlocks`). "First statement" is not checked here: the
    /// statement-order test of those callers pins it.
    pub async fn lock_workspace(&self) -> laravel::Result<()> {
        let id = self.workspace.id;
        db::transaction(async |transaction| {
            if transaction.level() < 2 {
                return Err(laravel::Error::msg(
                    "lock_workspace outside a transaction locks nothing: call it inside db::transaction",
                ));
            }
            Workspace::query()
                .filter(Workspace::id.eq(id))
                .lock_for_update()
                .first()
                .await?
                .ok_or(WorkspaceViolation::OutsideWorkspace)?;
            Ok(())
        })
        .await
    }

    /// The row with `key` as [`query`](Self::query) sees it, locked until the transaction ends.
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

    /// Checks every [`WorkspaceOwned::REFERENCES`] of `row`: each non-null parent id names a row
    /// [`query`](Self::query) sees (in this workspace, not soft-deleted, not under a soft-deleted
    /// parent), and each user id names a member.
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
    /// rows are loaded through their own workspace condition and soft-delete filter (as
    /// [`query`](Self::query): a child of a soft-deleted parent is not loaded either), so a related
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

/// The role of the door with no member behind it ([`CurrentWorkspace::for_system`]): none of the
/// roles a member has, so nothing a role allows is allowed.
pub const SYSTEM_ROLE: &str = "system";

impl CurrentWorkspace {
    /// D106: the door of the app's own work in the workspace of `scope` (the Telegram feed's batch,
    /// written after a commit and flushed from the queue), which no member asked for: `user_id` is
    /// `0`, which is nobody's, and `role` is [`SYSTEM_ROLE`]. The workspace is the one the scope
    /// took from a row's own ownership chain, never one a payload names. Only the modules the arch
    /// rule `system-door` lists may call it.
    pub fn for_system(scope: EventScope) -> Self {
        Self {
            workspace: scope.workspace,
            user_id: 0,
            role: SYSTEM_ROLE.to_owned(),
        }
    }
}

/// D105: the read-only door of an after-commit listener, opened from the row a door-dispatched
/// `Created<M>` event carries (an issue or project activity, a comment). Model events carry no
/// actor, and a write with no principal (a webhook's) has none to open [`CurrentWorkspace`] with.
///
/// [`for_row`](Self::for_row) takes the workspace from the row's own ownership chain only, never
/// from a payload: the candidates come from the row's `workspace_id` or its typed parents (followed
/// by key, at most [`EVENT_SCOPE_DEPTH`] levels), and the decision is `M::in_workspace` exactly as
/// [`CurrentWorkspace::query`] applies it, re-reading the row by key in each candidate. A row that is
/// gone, under a trashed parent, whose owners disagree, that has no typed parent to start from
/// (polymorphic rows) or that two workspaces would claim opens nothing.
///
/// The scope only reads: [`query`](Self::query) gives a [`ReadQuery`], which has no write, delete or
/// lock, and only [`CurrentWorkspace::for_system`] (D106, its callers listed by the arch rule
/// `system-door`) turns a scope into a door. There is no user: whoever the event
/// concerns is the listener's business, read through the scope (a recipient who is no longer a
/// `WorkspaceMember` is not one). Only listener modules (`src/modules/*/notify.rs`) may name it
/// (arch rule `event-scope`).
#[derive(Debug)]
pub struct EventScope {
    workspace: Workspace,
}

/// How many parents [`EventScope::for_row`] follows to find a row's candidate workspaces (a pull
/// request: its repository, then the installation).
pub const EVENT_SCOPE_DEPTH: usize = 4;

type Candidates = Pin<Box<dyn Future<Output = laravel::Result<BTreeSet<u64>>> + Send>>;

impl EventScope {
    /// The scope of the workspace `row` belongs to now, or `None` (see the type). Plain reads, no
    /// lock: one per parent followed, one per candidate workspace (one for every row whose owners
    /// agree), and the workspace row.
    pub async fn for_row<M: WorkspaceOwned + Model<Key = u64>>(row: &M) -> laravel::Result<Option<Self>> {
        let key = *M::META.key.get(row);
        let mut owner = None;
        for workspace_id in candidate_workspaces(row, 0).await? {
            let owned = scoped(__query::<M>(), workspace_id)
                .filter(M::META.key.eq(key))
                .exists()
                .await?;
            if owned && owner.replace(workspace_id).is_some() {
                return Ok(None);
            }
        }
        let Some(workspace_id) = owner else {
            return Ok(None);
        };
        Ok(Workspace::find(workspace_id).await?.map(|workspace| Self { workspace }))
    }

    /// [`for_row`](Self::for_row) of the row of `M` with this key, read by key (a queued job carries
    /// the key, never the row); `None` when it is gone.
    pub async fn for_key<M: WorkspaceOwned + Model<Key = u64>>(key: u64) -> laravel::Result<Option<Self>> {
        match __query::<M>().filter(M::META.key.eq(key)).first().await? {
            Some(row) => Self::for_row(&row).await,
            None => Ok(None),
        }
    }

    /// [`for_row`](Self::for_row) of the one row of `M` whose `column` is `value` (D108: a webhook
    /// names an installation by GitHub's id, a unique column; the row tells the workspace). `None`
    /// when no row has it, or more than one.
    pub async fn for_unique<M, T>(
        column: Column<M, T>,
        value: impl laravel::model::ComparableTo<T>,
    ) -> laravel::Result<Option<Self>>
    where
        M: WorkspaceOwned + Model<Key = u64>,
        T: Send + Sync + 'static,
    {
        let mut rows = __query::<M>().filter(column.eq(value)).limit(2).get().await?;
        match (rows.pop(), rows.pop()) {
            (Some(row), None) => Self::for_row(&row).await,
            _ => Ok(None),
        }
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// `M`'s rows in this workspace, as [`CurrentWorkspace::query`] sees them.
    pub fn query<M: WorkspaceOwned>(&self) -> ReadQuery<M> {
        self.reads().query()
    }

    pub fn reads(&self) -> Reads {
        Reads {
            workspace_id: self.workspace.id,
        }
    }
}

/// Only the reads of a workspace, for what the team and a client's portal compute alike: it comes
/// from either door and opens neither.
#[derive(Clone, Copy, Debug)]
pub struct Reads {
    workspace_id: u64,
}

impl Reads {
    pub fn query<M: WorkspaceOwned>(&self) -> ReadQuery<M> {
        ReadQuery(scoped(__query::<M>(), self.workspace_id))
    }
}

/// A query of an [`EventScope`] or of [`Reads`]: filters narrow it (`and`), and it can only be read.
pub struct ReadQuery<M>(Builder<M>);

impl<M: WorkspaceOwned> ReadQuery<M> {
    pub fn filter(self, condition: impl db::IntoCondition) -> Self {
        Self(self.0.filter(condition))
    }

    pub fn order_by(self, order: impl Into<db::Order>) -> Self {
        Self(self.0.order_by(order))
    }

    pub fn limit(self, limit: u64) -> Self {
        Self(self.0.limit(limit))
    }

    pub async fn get(&self) -> laravel::Result<Vec<M>> {
        self.0.get().await
    }

    pub async fn first(&self) -> laravel::Result<Option<M>> {
        self.0.first().await
    }

    pub async fn exists(&self) -> laravel::Result<bool> {
        self.0.exists().await
    }

    pub async fn count(&self) -> laravel::Result<u64> {
        self.0.count().await
    }

    pub async fn pluck<T: db::Decode + Send + 'static>(&self, column: Column<M, T>) -> laravel::Result<Vec<T>> {
        self.0.pluck(column).await
    }

    pub async fn value<T: db::Decode + Send + 'static>(&self, column: Column<M, T>) -> laravel::Result<Option<T>> {
        self.0.value(column).await
    }
}

/// The workspaces `row` may belong to: its own `workspace_id`, or else what its typed parents may
/// belong to (a parent of its own model aside: a reply's parent comment never decides, its issue
/// does). Hints only; [`EventScope::for_row`] decides with `in_workspace`.
async fn candidate_workspaces<M: WorkspaceOwned>(row: &M, depth: usize) -> laravel::Result<BTreeSet<u64>> {
    if let Some(workspace_id) = M::WORKSPACE_ID {
        return Ok(BTreeSet::from([*workspace_id.get(row)]));
    }
    let mut candidates = BTreeSet::new();
    if depth >= EVENT_SCOPE_DEPTH {
        return Ok(candidates);
    }
    for reference in M::REFERENCES {
        let Target::Parent { model, workspaces, .. } = reference.target else {
            continue;
        };
        if model == M::META.name {
            continue;
        }
        if let Some(id) = reference.id(row)? {
            candidates.extend(workspaces(id, depth + 1).await?);
        }
    }
    Ok(candidates)
}

/// [`candidate_workspaces`] of the row of `P` with key `id` (none when it is gone), read by key.
fn parent_workspaces<P: WorkspaceOwned + Model<Key = u64>>(id: u64, depth: usize) -> Candidates {
    Box::pin(async move {
        match __query::<P>().filter(P::META.key.eq(id)).first().await? {
            Some(parent) => candidate_workspaces(&parent, depth).await,
            None => Ok(BTreeSet::new()),
        }
    })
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

/// What an insert the join table's unique key refuses means: the pair was joined meanwhile
/// (`attach`, `sync`), or a misuse of [`Pivot::attach_new`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Duplicate {
    AlreadyJoined,
    Refuse,
}

/// How [`Pivot`] reads the owner's join rows before writing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinRead {
    /// `FOR UPDATE`: locks the rows read and, for an owner with none, the gap they would sit in.
    Locking,
    /// A consistent read, under the owner's lock ([`Pivot::attach_locked`]).
    Plain,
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
        db::transaction(async |_| self.attach_with(JoinRead::Locking, ids).await).await
    }

    /// [`attach`](Self::attach) for an EXISTING owner without the gap lock: the owner is locked as
    /// `attach` locks it, then its join rows are read with a PLAIN (non-locking) read, and the
    /// missing pairs inserted as `attach` inserts them (the unique key on the pair is the backstop: a
    /// pair inserted meanwhile is read back with a record lock and counted as already joined).
    /// Same checks, same answers, same rows as `attach`.
    ///
    /// Why: `attach`'s `FOR UPDATE` read of an owner with no join rows locks the gap after the
    /// highest owner that has rows, which every label-less owner shares, so first attaches on
    /// different owners deadlock (Phase 3 close-out, I2).
    ///
    /// **Precondition** (the caller's): the owner row is locked (`ws.lock(&owner)`, `lock_project`)
    /// as the FIRST statement of the outermost transaction. InnoDB opens a transaction's read view
    /// at its first non-locking read; the plain read of the join rows is correct only when that view
    /// opens after the owner lock was granted, so it sees every pair another writer of this owner
    /// committed before releasing the owner (every writer of an owner's join rows locks the owner
    /// first). A plain read earlier in the transaction would pin an older view, and then the call
    /// can LOSE A WRITE: a pair removed meanwhile still looks joined, so `attach_locked` skips it and
    /// answers as if it were there, and `sync_locked` can miss a pair added meanwhile that it should
    /// detach. It can also try to insert a pair that exists, which the unique key refuses and the
    /// locking re-read reports as already joined. Never a duplicate row nor a row of another
    /// workspace.
    ///
    /// Enforced here: it runs only inside a transaction (an error outside one, before any
    /// statement), and only for an owner whose lock statement runs no subquery: a model owned by its
    /// own `workspace_id` (an issue, a project, a team, an initiative) or a user's membership. The
    /// lock of a row owned through a parent holds the parent's scope as a subquery, a plain read
    /// that would open the view before the lock is granted; that owner is refused with an error
    /// (use `attach`). Not enforced: that the owner lock is the transaction's first statement
    /// (the callers' statement-order tests pin it).
    pub async fn attach_locked(&self, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        db::transaction(async |transaction| {
            self.locked_read_allowed(transaction.level())?;
            self.attach_with(JoinRead::Plain, ids).await
        })
        .await
    }

    /// [`sync`](Self::sync) for an EXISTING owner without the gap lock: the owner's join rows read
    /// with a plain read under the owner's lock, removals as `sync` removes them, inserts as
    /// [`attach_locked`](Self::attach_locked) inserts them. Same precondition and refusals as
    /// `attach_locked`, and `sync`'s `REMOVABLE` check first.
    pub async fn sync_locked(&self, ids: &[u64]) -> laravel::Result<Synced> {
        removable::<P>()?;
        db::transaction(async |transaction| {
            self.locked_read_allowed(transaction.level())?;
            self.sync_with(JoinRead::Plain, ids).await
        })
        .await
    }

    /// The checks of `attach_locked` and `sync_locked` that can be made: a caller's transaction
    /// (`level` is the one the method opened inside it) and an owner locked by a statement with no
    /// subquery.
    fn locked_read_allowed(&self, level: usize) -> laravel::Result<()> {
        if level < 2 {
            return Err(laravel::Error::msg(
                "attach_locked/sync_locked outside a transaction: lock the owner first in the caller's transaction",
            ));
        }
        if !self.reference(self.owner)?.locks_directly() {
            return Err(laravel::Error::msg(format!(
                "attach_locked/sync_locked need an owner directly owned by the workspace (`{}.{}`'s lock reads a parent first): use attach or sync",
                P::META.name,
                self.owner.name()
            )));
        }
        Ok(())
    }

    /// `attach`'s body, with the owner's join rows read as `read` says.
    async fn attach_with(&self, read: JoinRead, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        let existing = self.joined(read).await?;
        self.insert(
            ids.iter().copied().filter(|id| !existing.contains(id)),
            Duplicate::AlreadyJoined,
        )
        .await
    }

    /// [`attach`](Self::attach) for an owner row inserted earlier in the caller's transaction (a
    /// new issue's labels, a new project's teams): adds a join row for each distinct id and returns
    /// them, with `attach`'s checks (both columns, the owner admitted and locked, `CREATABLE`, every
    /// inserted row admitted) but WITHOUT `attach`'s `FOR UPDATE` read of the owner's join rows.
    ///
    /// Why that read can be skipped: the owner row is this transaction's own uncommitted insert, so
    /// no other transaction can hold or create a join row for it (their foreign-key check waits on
    /// the uncommitted owner row). And why it should be: for an owner with no join rows, that read
    /// locks the gap after the newest owner's rows, which every concurrent create shares, and their
    /// inserts deadlock (task 3.1, I1). A plain read checks the misuse instead, as far as a snapshot
    /// read can: an owner that already has join rows in this transaction's view is an error, and an
    /// insert the unique key refuses is an error. A caller whose view predates another writer's
    /// commit can still add ids disjoint from that writer's, which is what `attach` would do; misuse
    /// therefore gives an error or `attach`'s result, never a duplicate (every join table has a
    /// unique key over its pair) and never a row of another workspace.
    pub async fn attach_new(&self, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        db::transaction(async |_| {
            self.lock_owner().await?;
            let joined = self
                .door
                .query::<P>()
                .filter(self.owner.eq(self.owner_id))
                .exists()
                .await?;
            if joined {
                return Err(self.not_new());
            }
            self.insert(ids.iter().copied(), Duplicate::Refuse).await
        })
        .await
    }

    fn not_new(&self) -> laravel::Error {
        laravel::Error::msg(format!(
            "`{}` row {} already has join rows: attach_new is only for an owner created in this transaction",
            P::META.name,
            self.owner_id
        ))
    }

    /// Removes the join rows to `ids` and returns the ids that were joined. A join model with
    /// `REMOVABLE = false` is `NamedPathsOnly`, before anything is read.
    pub async fn detach(&self, ids: &[u64]) -> laravel::Result<Vec<u64>> {
        removable::<P>()?;
        db::transaction(async |_| {
            let existing = self.joined(JoinRead::Locking).await?;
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

    /// Makes `ids` exactly the joined rows: removes the others, adds the missing ones. It may remove,
    /// so a join model with `REMOVABLE = false` is `NamedPathsOnly`, before anything is read.
    pub async fn sync(&self, ids: &[u64]) -> laravel::Result<Synced> {
        removable::<P>()?;
        db::transaction(async |_| self.sync_with(JoinRead::Locking, ids).await).await
    }

    /// `sync`'s body, with the owner's join rows read as `read` says.
    async fn sync_with(&self, read: JoinRead, ids: &[u64]) -> laravel::Result<Synced> {
        let existing = self.joined(read).await?;
        let detached = existing
            .iter()
            .copied()
            .filter(|id| !ids.contains(id))
            .collect::<Vec<_>>();
        self.remove(&detached).await?;
        let attached = self
            .insert(
                ids.iter().copied().filter(|id| !existing.contains(id)),
                Duplicate::AlreadyJoined,
            )
            .await?;
        Ok(Synced { attached, detached })
    }

    /// The ids joined to the owner now, after [`lock_owner`](Self::lock_owner), read as `read` says.
    async fn joined(&self, read: JoinRead) -> laravel::Result<Vec<u64>> {
        self.lock_owner().await?;
        let rows = self.door.query::<P>().filter(self.owner.eq(self.owner_id));
        let rows = match read {
            JoinRead::Locking => rows.lock_for_update(),
            JoinRead::Plain => rows,
        };
        let rows = rows.get().await?;
        Ok(rows.iter().map(|row| *self.related.get(row)).collect())
    }

    /// Checks that both columns are declared references and the table's joined pair, and that the
    /// owner is in the workspace, and locks the owner row (or, for a user owner, their membership)
    /// until the transaction ends.
    async fn lock_owner(&self) -> laravel::Result<()> {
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
        Ok(())
    }

    async fn insert(&self, ids: impl Iterator<Item = u64>, duplicate: Duplicate) -> laravel::Result<Vec<u64>> {
        if !P::CREATABLE {
            return Err(WorkspaceViolation::NamedPathsOnly { model: P::META.name }.into());
        }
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
                Err(error) if db::is_unique_violation(&error) && duplicate == Duplicate::Refuse => {
                    return Err(self.not_new());
                }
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

/// `NamedPathsOnly` for a join model the generic door must not remove rows of.
fn removable<P: JoinRow>() -> laravel::Result<()> {
    if P::REMOVABLE {
        Ok(())
    } else {
        Err(WorkspaceViolation::NamedPathsOnly { model: P::META.name }.into())
    }
}

/// The `join_policy` values PHP accepts (`WorkspaceProvisioner::JOIN_POLICIES`).
pub const JOIN_POLICIES: &[&str] = &["open", "request", "private"];

/// The workspace columns [`CurrentWorkspace::update_workspace`] may change.
pub const WORKSPACE_EDITABLE: &[&str] = &["name", "settings", "agent_instructions"];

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

// ---------------------------------------------------------------------------------------------
// Across workspaces: invitations, join requests and discovery.
//
// Each function below is a named, narrow cross-workspace read or write, ported from the PHP site
// that bypassed the workspace scope (`InvitationAcceptController`, `InvitationInboxController`,
// `WorkspaceDiscoveryController`). They return only the fields PHP shows. A `user_id` parameter is
// always the authenticated principal (or, for a new account created from an invitation, the user
// the caller just created in the same transaction with the invitation's email).

/// A workspace as shown to someone who is not (yet) a member: PHP's inbox and join mails show its
/// name and slug, never its id.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PublicWorkspace {
    pub name: String,
    pub slug: String,
}

impl From<&Workspace> for PublicWorkspace {
    fn from(workspace: &Workspace) -> Self {
        Self {
            name: workspace.name.clone(),
            slug: workspace.slug.clone(),
        }
    }
}

/// Someone to mail about a workspace (a join request's owners and admins): for mail only, never
/// returned to the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub id: u64,
    pub name: String,
    pub email: String,
}

/// Emails compared as PHP's `strtolower`: ASCII letters only, so `josé@x` and `jose@x` differ even
/// where the database's collation calls them equal. Every invitation check uses it.
pub fn same_email(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// Shorter tokens are refused before any lookup: PHP's route only accepts 64 characters.
const MIN_TOKEN_LENGTH: usize = 32;

/// Which invitation: by the token in its link (the guest page `invite/{token}`), or by id (the
/// signed-in inbox).
#[derive(Clone, Copy, Debug)]
pub enum InvitationRef<'a> {
    Token(&'a str),
    Id(u64),
}

/// Why an invitation cannot be used, with PHP's statuses and messages.
#[derive(Clone, Debug, thiserror::Error, Status, PartialEq, Eq)]
pub enum InvitationError {
    /// Unknown, accepted, declined or expired (PHP's `isAcceptable`); one answer for all, so a
    /// caller cannot tell them apart.
    #[error("Invitation not available.")]
    #[status(404)]
    Unavailable,
    /// The signed-in user's email is not the invited one (compared lowercased, as PHP).
    #[error("This invitation is not addressed to you.")]
    #[status(403)]
    NotAddressedToYou,
}

/// What PHP's invitation page (`auth/AcceptInvitation`) shows for a usable token: the email, the
/// workspace's name, and whether an account exists.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct InvitationPreview {
    pub email: String,
    pub workspace_name: String,
    /// Whether a user with the invited email exists (PHP: the page asks to sign in instead of to
    /// register).
    pub account_exists: bool,
}

/// An invitation in the signed-in user's inbox (PHP's `invitations/pending` rows).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PendingInvitation {
    pub id: u64,
    pub role: String,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub expires_at: Timestamp,
    pub workspace: PublicWorkspace,
    /// The inviter's name, when the inviter still exists.
    pub invited_by: Option<String>,
}

/// How the signed-in user stands towards a discoverable workspace (PHP's `relationship`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Relationship {
    Member,
    Pending,
    Open,
    Request,
}

/// A row of PHP's workspace discovery search: name, slug and relationship only.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DiscoveredWorkspace {
    pub name: String,
    pub slug: String,
    pub relationship: Relationship,
}

/// Why joining by slug is refused, with PHP's statuses and messages. A private workspace answers
/// 403 and an unknown slug 404, which tells a private slug exists (as PHP).
#[derive(Debug, thiserror::Error, Status, PartialEq, Eq)]
pub enum JoinError {
    #[error("Workspace not found.")]
    #[status(404)]
    NotFound,
    #[error("This workspace is private.")]
    #[status(403)]
    Private,
}

/// What [`join_workspace`] did.
#[derive(Debug)]
pub enum JoinOutcome {
    /// The user is a member: already, or just now (`join_policy = open`, role `member`). The door
    /// is for the session's current workspace, as PHP switches to it.
    Member(Box<CurrentWorkspace>),
    /// A pending join request now exists (`join_policy = request`); `notify` are the workspace's
    /// owners and admins, whom PHP mails (for mail only, never returned to the client).
    Requested {
        workspace: PublicWorkspace,
        notify: Vec<Recipient>,
    },
}

/// A user an owner or admin may invite (PHP's `workspace/users/search` rows).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct InviteCandidate {
    pub id: u64,
    pub name: String,
    pub email: String,
    /// A usable invitation to this email exists in the workspace.
    pub invited: bool,
}

/// What [`CurrentWorkspace::decide_join_request`] decided, for PHP's notification to the requester.
#[derive(Debug)]
pub struct JoinDecision {
    pub requester: Option<User>,
    pub approved: bool,
}

const ADMIN_ROLES: [&str; 2] = ["owner", "admin"];
const EDITOR_ROLES: [&str; 3] = ["owner", "admin", "member"];

/// The invitation behind a usable token, for the guest invitation page: the invited email, the
/// workspace's public fields and whether an account exists; `None` when the token is unknown or the
/// invitation is accepted, declined or expired (PHP renders the page as invalid for all of them).
/// The token is compared as PHP does: by the database's collation.
pub async fn invitation_preview(token: &str) -> laravel::Result<Option<InvitationPreview>> {
    if token.chars().count() < MIN_TOKEN_LENGTH {
        return Ok(None);
    }
    let Some(invitation) =
        WorkspaceInvitation::first_where(WorkspaceInvitation::token.eq(RememberToken::from(token))).await?
    else {
        return Ok(None);
    };
    if !invitation.is_acceptable() {
        return Ok(None);
    }
    let Some(workspace) = Workspace::find(invitation.workspace_id).await? else {
        return Ok(None);
    };
    let account_exists = User::query()
        .filter(User::email.eq(invitation.email.as_str()))
        .get()
        .await?
        .iter()
        .any(|user| same_email(&user.email, &invitation.email));
    Ok(Some(InvitationPreview {
        email: invitation.email,
        workspace_name: workspace.name,
        account_exists,
    }))
}

/// Accepts an invitation for `user_id` and returns the door into its workspace (the session's next
/// current workspace, as PHP). In one transaction that joins the caller's: the invitation is locked;
/// an unusable one is [`InvitationError::Unavailable`]; a user whose email is not the invited one
/// (lowercased) is [`InvitationError::NotAddressedToYou`]; the membership is created with the
/// invitation's role (never the caller's, and the column cannot hold `owner`), or left as it is when
/// it exists (PHP's `firstOrCreate`); the invitation is marked accepted (`Updated` dispatched, as
/// PHP's `save`).
///
/// For the guest page's "create the account" branch, create the user with the preview's email
/// inside the same transaction, then call this with the new id.
pub async fn accept_invitation(invitation: InvitationRef<'_>, user_id: u64) -> laravel::Result<CurrentWorkspace> {
    db::transaction(async |_| {
        let mut invitation = locked_invitation_for(invitation, user_id).await?;
        if invitation.role == "owner" {
            return Err(InvitationError::Unavailable.into());
        }
        let workspace_id = invitation.workspace_id;
        add_member_once(workspace_id, user_id, &invitation.role).await?;
        UpdateBuilder::new(&mut invitation)
            .set(WorkspaceInvitation::accepted_at, laravel::now().timestamp())
            .await?;
        let workspace = Workspace::find(workspace_id)
            .await?
            .ok_or(InvitationError::Unavailable)?;
        Ok(CurrentWorkspace::for_member(workspace, user_id)
            .await?
            .ok_or(InvitationError::Unavailable)?)
    })
    .await
}

/// Declines an invitation addressed to `user_id` (PHP's inbox `decline`): the same checks as
/// [`accept_invitation`], then `declined_at` is set.
pub async fn decline_invitation(invitation: InvitationRef<'_>, user_id: u64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut invitation = locked_invitation_for(invitation, user_id).await?;
        UpdateBuilder::new(&mut invitation)
            .set(WorkspaceInvitation::declined_at, laravel::now().timestamp())
            .await
    })
    .await
}

/// The usable invitation `invitation` names, locked, if it is addressed to `user_id`.
///
/// By token, the link proves the mailbox: another account's email is `NotAddressedToYou`. By id
/// (the inbox), only a user whose email is verified gets anything, and every refusal is
/// `Unavailable`, so pending ids cannot be enumerated (both stricter than PHP: a PHP user could
/// change their profile email to someone else's and accept that address's invitations).
async fn locked_invitation_for(invitation: InvitationRef<'_>, user_id: u64) -> laravel::Result<WorkspaceInvitation> {
    let by_id = matches!(invitation, InvitationRef::Id(_));
    let query = match invitation {
        InvitationRef::Token(token) if token.chars().count() < MIN_TOKEN_LENGTH => {
            return Err(InvitationError::Unavailable.into());
        }
        InvitationRef::Token(token) => {
            WorkspaceInvitation::query().filter(WorkspaceInvitation::token.eq(RememberToken::from(token)))
        }
        InvitationRef::Id(id) => WorkspaceInvitation::query().filter(WorkspaceInvitation::id.eq(id)),
    };
    let found = query
        .lock_for_update()
        .first()
        .await?
        .filter(WorkspaceInvitation::is_acceptable)
        .ok_or(InvitationError::Unavailable)?;
    let refusal = if by_id {
        InvitationError::Unavailable
    } else {
        InvitationError::NotAddressedToYou
    };
    let user = User::find(user_id).await?.ok_or(refusal.clone())?;
    if by_id && user.email_verified_at.is_none() {
        return Err(refusal.into());
    }
    if !same_email(&found.email, &user.email) {
        return Err(refusal.into());
    }
    Ok(found)
}

/// Makes `user_id` a member of `workspace_id` with `role` unless they already are (PHP's
/// `firstOrCreate`). The insert runs in its own savepoint, so a concurrent insert of the same
/// membership (the unique key) reads as "already a member".
async fn add_member_once(workspace_id: u64, user_id: u64, role: &str) -> laravel::Result<()> {
    let existing = WorkspaceMember::query()
        .filter(WorkspaceMember::workspace_id.eq(workspace_id) & WorkspaceMember::user_id.eq(user_id))
        .lock_for_update()
        .first()
        .await?;
    if existing.is_some() {
        return Ok(());
    }
    let inserted = db::transaction(async |_| {
        create!(WorkspaceMember {
            workspace_id,
            user_id,
            role,
            joined_at: laravel::now(),
        })
        .await
    })
    .await;
    match inserted {
        Ok(_) => Ok(()),
        Err(error) if db::is_unique_violation(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

/// The usable invitations addressed to `user_id`'s email, newest first, as PHP's inbox lists them.
///
/// Empty for a user whose email is not verified (stricter than PHP; see [`accept_invitation`]).
/// Rows the database's collation matches but [`same_email`] does not are dropped.
pub async fn pending_invitations(user_id: u64) -> laravel::Result<Vec<PendingInvitation>> {
    let Some(user) = User::find(user_id).await? else {
        return Ok(Vec::new());
    };
    if user.email_verified_at.is_none() {
        return Ok(Vec::new());
    }
    let invitations = WorkspaceInvitation::query()
        .filter(WorkspaceInvitation::email.eq(user.email.as_str()))
        .filter(WorkspaceInvitation::accepted_at.is_null() & WorkspaceInvitation::declined_at.is_null())
        .filter(WorkspaceInvitation::expires_at.gt(laravel::now().timestamp()))
        .order_by(WorkspaceInvitation::id.desc())
        .get()
        .await?
        .into_iter()
        .filter(|invitation| same_email(&invitation.email, &user.email))
        .collect::<Vec<_>>();
    let workspace_ids = invitations
        .iter()
        .map(|invitation| invitation.workspace_id)
        .collect::<Vec<_>>();
    let inviter_ids = invitations
        .iter()
        .map(|invitation| invitation.invited_by_user_id)
        .collect::<Vec<_>>();
    let workspaces = Workspace::query()
        .filter(Workspace::id.is_in(workspace_ids))
        .get()
        .await?;
    let inviters = User::query().filter(User::id.is_in(inviter_ids)).get().await?;
    Ok(invitations
        .into_iter()
        .filter_map(|invitation| {
            let workspace = workspaces
                .iter()
                .find(|workspace| workspace.id == invitation.workspace_id)?;
            Some(PendingInvitation {
                id: invitation.id,
                role: invitation.role,
                expires_at: invitation.expires_at,
                workspace: PublicWorkspace::from(workspace),
                invited_by: inviters
                    .iter()
                    .find(|inviter| inviter.id == invitation.invited_by_user_id)
                    .map(|inviter| inviter.name.clone()),
            })
        })
        .collect())
}

/// PHP's discovery search: up to ten workspaces whose `join_policy` is `open` or `request` and
/// whose name or slug contains `query` (trimmed; empty finds nothing; `LIKE` wildcards in the query
/// are not escaped, as in PHP), by name, each with `user_id`'s relationship to it.
pub async fn discover_workspaces(user_id: u64, query: &str) -> laravel::Result<Vec<DiscoveredWorkspace>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let pattern = format!("%{query}%");
    let workspaces = Workspace::query()
        .filter(Workspace::join_policy.is_in(vec!["open", "request"]))
        .filter(Workspace::name.like(&pattern) | Workspace::slug.like(&pattern))
        .order_by(Workspace::name)
        .limit(10)
        .get()
        .await?;
    let member_of = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .get()
        .await?
        .into_iter()
        .map(|membership| membership.workspace_id)
        .collect::<Vec<_>>();
    let pending_in = WorkspaceJoinRequest::query()
        .filter(WorkspaceJoinRequest::user_id.eq(user_id) & WorkspaceJoinRequest::status.eq("pending"))
        .get()
        .await?
        .into_iter()
        .map(|request| request.workspace_id)
        .collect::<Vec<_>>();
    Ok(workspaces
        .into_iter()
        .map(|workspace| {
            let relationship = if member_of.contains(&workspace.id) {
                Relationship::Member
            } else if pending_in.contains(&workspace.id) {
                Relationship::Pending
            } else if workspace.join_policy == "open" {
                Relationship::Open
            } else {
                Relationship::Request
            };
            DiscoveredWorkspace {
                name: workspace.name,
                slug: workspace.slug,
                relationship,
            }
        })
        .collect())
}

/// PHP's `workspaces/{slug}/join` for `user_id`, in one transaction that joins the caller's: an
/// unknown slug is [`JoinError::NotFound`]; a member gets the door; otherwise a `private` workspace
/// is [`JoinError::Private`], an `open` one makes the user a `member` (never another role), and a
/// `request` one creates or resets the user's join request to `pending` (PHP's `updateOrCreate`,
/// clearing the response) and returns the owners and admins to notify.
pub async fn join_workspace(slug: &str, user_id: u64) -> laravel::Result<JoinOutcome> {
    db::transaction(async |_| {
        let workspace = Workspace::first_where(Workspace::slug.eq(slug))
            .await?
            .ok_or(JoinError::NotFound)?;
        if let Some(door) = CurrentWorkspace::for_member(workspace.clone(), user_id).await? {
            return Ok(JoinOutcome::Member(Box::new(door)));
        }
        match workspace.join_policy.as_str() {
            "open" => {
                add_member_once(workspace.id, user_id, "member").await?;
                let door = CurrentWorkspace::for_member(workspace, user_id)
                    .await?
                    .ok_or(JoinError::NotFound)?;
                Ok(JoinOutcome::Member(Box::new(door)))
            }
            "request" => {
                let existing = WorkspaceJoinRequest::query()
                    .filter(
                        WorkspaceJoinRequest::workspace_id.eq(workspace.id) & WorkspaceJoinRequest::user_id.eq(user_id),
                    )
                    .lock_for_update()
                    .first()
                    .await?;
                match existing {
                    Some(mut request) => {
                        UpdateBuilder::new(&mut request)
                            .set(WorkspaceJoinRequest::status, "pending")
                            .set(WorkspaceJoinRequest::responded_by_user_id, None::<u64>)
                            .set(WorkspaceJoinRequest::responded_at, None::<Timestamp>)
                            .await?;
                    }
                    None => {
                        let inserted = db::transaction(async |_| {
                            create!(WorkspaceJoinRequest {
                                workspace_id: workspace.id,
                                user_id,
                                status: "pending",
                            })
                            .await
                        })
                        .await;
                        // A concurrent request of the same user won the unique key: it is pending too.
                        if let Err(error) = inserted
                            && !db::is_unique_violation(&error)
                        {
                            return Err(error);
                        }
                    }
                }
                let admin_ids = WorkspaceMember::query()
                    .filter(
                        WorkspaceMember::workspace_id.eq(workspace.id)
                            & WorkspaceMember::role.is_in(ADMIN_ROLES.to_vec()),
                    )
                    .get()
                    .await?
                    .into_iter()
                    .map(|membership| membership.user_id)
                    .collect::<Vec<_>>();
                let notify = User::query()
                    .filter(User::id.is_in(admin_ids))
                    .get()
                    .await?
                    .into_iter()
                    .map(|user| Recipient {
                        id: user.id,
                        name: user.name,
                        email: user.email,
                    })
                    .collect();
                Ok(JoinOutcome::Requested {
                    workspace: PublicWorkspace::from(&workspace),
                    notify,
                })
            }
            _ => Err(JoinError::Private.into()),
        }
    })
    .await
}

/// The roles an invitation may carry: PHP's `in:admin,member,guest` (never `owner`). An admin may
/// invite admins, as in PHP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteRole {
    Admin,
    Member,
    Guest,
}

impl InviteRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Member => "member",
            Self::Guest => "guest",
        }
    }

    /// PHP's validation list: `admin`, `member` or `guest`; anything else is `None`.
    pub fn parse(role: &str) -> Option<Self> {
        match role {
            "admin" => Some(Self::Admin),
            "member" => Some(Self::Member),
            "guest" => Some(Self::Guest),
            _ => None,
        }
    }
}

/// What [`CurrentWorkspace::invite`] wrote, and what PHP's invitation mail needs: the link's token
/// (returned here once, in plain text; never serialized from the row), the workspace's name and the
/// inviter's name. The invitation itself holds the email and `expires_at` the mail shows.
#[derive(Debug)]
pub struct Invited {
    pub invitation: WorkspaceInvitation,
    pub token: String,
    pub workspace_name: String,
    pub inviter_name: String,
}

/// PHP's `email` column is `varchar(255)`, and its rule `max:255`.
const MAX_EMAIL_LENGTH: usize = 255;

/// PHP's `InvitationWriteController::store` lifetime: `now()->addDays(3)`.
const INVITATION_LIFETIME_HOURS: i64 = 72;

impl CurrentWorkspace {
    /// PHP's `InvitationWriteController::store` for this door's workspace: only an `owner` or
    /// `admin` (else `403` "Only owners or admins can invite.", checked here). The email is trimmed
    /// and lowercased (PHP's `strtolower`); an empty or over-long one is refused (the handler
    /// validates the format and words the validation error). As PHP's `updateOrCreate` on
    /// (workspace, email), an existing invitation to that email (compared with [`same_email`]) is
    /// re-issued, whatever its state: new role, new 64-character token from the CSPRNG
    /// (`Str::random(64)`), the door's user as inviter, `expires_at` three days ahead, and
    /// `accepted_at`/`declined_at` cleared; otherwise one is created. As PHP, an email that is
    /// already a member's is invited all the same. PHP has no revoke and no separate resend:
    /// re-inviting is the resend.
    pub async fn invite(&self, email: &str, role: InviteRole) -> laravel::Result<Invited> {
        self.require_admin("Only owners or admins can invite.")?;
        let email = email.trim().to_ascii_lowercase();
        if email.is_empty() || email.chars().count() > MAX_EMAIL_LENGTH {
            return Err(laravel::abort_with(
                422,
                laravel::lang::get!("The email field must be a valid email address."),
            ));
        }
        let token = laravel::str::random(64);
        let expires_at = laravel::now().timestamp() + SignedDuration::from_hours(INVITATION_LIFETIME_HOURS);
        db::transaction(async |_| {
            let existing = self
                .query::<WorkspaceInvitation>()
                .filter(WorkspaceInvitation::email.eq(email.as_str()))
                .lock_for_update()
                .get()
                .await?
                .into_iter()
                .find(|invitation| same_email(&invitation.email, &email));
            let invitation = match existing {
                Some(mut invitation) => {
                    UpdateBuilder::new(&mut invitation)
                        .set(WorkspaceInvitation::role, role.as_str())
                        .set(WorkspaceInvitation::token, token.clone())
                        .set(WorkspaceInvitation::invited_by_user_id, self.user_id)
                        .set(WorkspaceInvitation::expires_at, expires_at)
                        .set(WorkspaceInvitation::accepted_at, None::<Timestamp>)
                        .set(WorkspaceInvitation::declined_at, None::<Timestamp>)
                        .await?;
                    invitation
                }
                None => {
                    create!(WorkspaceInvitation {
                        workspace_id: self.workspace.id,
                        email: email.as_str(),
                        role: role.as_str(),
                        token: token.clone(),
                        invited_by_user_id: self.user_id,
                        expires_at,
                    })
                    .await?
                }
            };
            let inviter_name = User::find(self.user_id)
                .await?
                .map(|user| user.name)
                .unwrap_or_default();
            Ok(Invited {
                invitation,
                token: token.clone(),
                workspace_name: self.workspace.name.clone(),
                inviter_name,
            })
        })
        .await
    }

    /// Refused unless this door's member is an `owner` or `admin`, with PHP's message.
    /// Owners and admins only, else a `403` with `message`.
    pub fn require_admin(&self, message: &'static str) -> laravel::Result<()> {
        if self.is_admin() {
            Ok(())
        } else {
            Err(laravel::abort_with(403, laravel::lang::get!(message)))
        }
    }

    pub fn is_admin(&self) -> bool {
        ADMIN_ROLES.contains(&self.role.as_str())
    }

    /// Everyone but a guest, else a `403` with `message`.
    pub fn require_editor(&self, message: &'static str) -> laravel::Result<()> {
        if self.is_editor() {
            Ok(())
        } else {
            Err(laravel::abort_with(403, laravel::lang::get!(message)))
        }
    }

    /// Whether the user is an owner, an admin or a member: anyone but a guest.
    pub fn is_editor(&self) -> bool {
        EDITOR_ROLES.contains(&self.role.as_str())
    }

    /// PHP's `workspace/users/search`, for an owner or admin of this workspace (anyone else is a
    /// `403`, checked here): up to ten people the searcher shares another workspace with who are not
    /// members here (PHP searched every account of the instance), whose name or email contains
    /// `query` (trimmed; fewer than two characters finds nothing; wildcards not escaped, as PHP), by
    /// name, each with whether a usable invitation to their email exists here. It returns id, name
    /// and email only, as PHP.
    pub async fn users_to_invite(&self, query: &str) -> laravel::Result<Vec<InviteCandidate>> {
        self.require_admin("Only owners or admins can search users.")?;
        let query = query.trim();
        if query.chars().count() < 2 {
            return Ok(Vec::new());
        }
        let members = self
            .query::<WorkspaceMember>()
            .get()
            .await?
            .into_iter()
            .map(|membership| membership.user_id)
            .collect::<Vec<_>>();
        // The searcher's own memberships: the only rows read outside this workspace.
        let mine = WorkspaceMember::query()
            .filter(WorkspaceMember::user_id.eq(self.user_id))
            .select_column(WorkspaceMember::workspace_id);
        let known = WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.is_in(mine))
            .select_column(WorkspaceMember::user_id);
        let pattern = format!("%{query}%");
        let users = User::query()
            .filter(User::id.is_in(known))
            .filter(User::id.is_not_in(members))
            .filter(User::client_id.is_null() & User::disabled_at.is_null())
            .filter(User::name.like(&pattern) | User::email.like(&pattern))
            .order_by(User::name)
            .limit(10)
            .get()
            .await?;
        let invited = self
            .query::<WorkspaceInvitation>()
            .filter(WorkspaceInvitation::accepted_at.is_null() & WorkspaceInvitation::declined_at.is_null())
            .filter(WorkspaceInvitation::expires_at.gt(laravel::now().timestamp()))
            .get()
            .await?
            .into_iter()
            .map(|invitation| invitation.email)
            .collect::<Vec<_>>();
        Ok(users
            .into_iter()
            .map(|user| InviteCandidate {
                invited: invited.iter().any(|email| same_email(email, &user.email)),
                id: user.id,
                name: user.name,
                email: user.email,
            })
            .collect())
    }

    /// Approves or rejects a join request of this workspace, as PHP's `decide`: only an owner or
    /// admin (else `403`); a request that is not pending is left alone (`Ok(None)`). In one
    /// transaction: approving makes the requester a `member` (never another role; an existing
    /// membership is left as it is), and the request records the decision, who made it and when.
    /// The requester is returned for PHP's decision mail.
    pub async fn decide_join_request(
        &self,
        request: &WorkspaceJoinRequest,
        approve: bool,
    ) -> laravel::Result<Option<JoinDecision>> {
        self.require_admin("Only owners or admins can decide join requests.")?;
        let key = request.id;
        db::transaction(async |_| {
            let mut request = self.locked::<WorkspaceJoinRequest>(key).await?;
            if request.status != "pending" {
                return Ok(None);
            }
            if approve {
                add_member_once(self.workspace.id, request.user_id, "member").await?;
            }
            UpdateBuilder::new(&mut request)
                .set(
                    WorkspaceJoinRequest::status,
                    if approve { "approved" } else { "rejected" },
                )
                .set(WorkspaceJoinRequest::responded_by_user_id, Some(self.user_id))
                .set(WorkspaceJoinRequest::responded_at, laravel::now().timestamp())
                .await?;
            Ok(Some(JoinDecision {
                requester: User::find(request.user_id).await?,
                approved: approve,
            }))
        })
        .await
    }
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

/// `force_delete` would leave rows of a polymorphic table behind: `media`, `plans`, `graphs` and
/// `github_links` have no foreign key to their owner, so no `ON DELETE` reaches them. A row (or a row
/// the delete cascades into) that still owns media, plans, graphs or links refuses the delete, so the caller deletes
/// those, and the media files, first (PHP's medialibrary deletes them with the model; PHP never
/// hard-deletes an issue; PHP's project force delete leaves its graphs with a dangling owner, D68).
async fn refuse_polymorphic_dependants(table: &str, keys: &[u64]) -> laravel::Result<()> {
    let refuse = |table: &'static str| -> laravel::Result<()> {
        Err(WorkspaceViolation::PolymorphicDependants { table }.into())
    };
    let mediable = [
        (IssueResource::META.table, ISSUE_RESOURCE_MEDIA),
        (ProjectResource::META.table, PROJECT_RESOURCE_MEDIA),
        (CycleResource::META.table, CYCLE_RESOURCE_MEDIA),
        (Delivery::META.table, DELIVERY_MEDIA),
    ];
    if let Some((_, model_type)) = mediable.into_iter().find(|(mediable, _)| *mediable == table) {
        let media = __query::<Media>()
            .filter(Media::model_type.eq(model_type) & Media::model_id.is_in(keys.to_vec()))
            .shared_lock()
            .count()
            .await?;
        if media > 0 {
            return refuse(Media::META.table);
        }
    }
    let planable = if table == Issue::META.table {
        Some(ISSUE_PLANABLE)
    } else if table == Project::META.table {
        Some(PROJECT_PLANABLE)
    } else {
        None
    };
    if let Some(planable) = planable {
        let plans = __query::<Plan>()
            .filter(Plan::planable_type.eq(planable) & Plan::planable_id.is_in(keys.to_vec()))
            .shared_lock()
            .count()
            .await?;
        if plans > 0 {
            return refuse(Plan::META.table);
        }
    }
    let graph_owner = [
        (Issue::META.table, OWNER_ISSUE),
        (Project::META.table, OWNER_PROJECT),
        (ProjectMilestone::META.table, OWNER_MILESTONE),
    ];
    if let Some((_, owner_type)) = graph_owner.into_iter().find(|(owner, _)| *owner == table) {
        // Any workspace's graph naming the row: a corrupt one of another workspace refuses too.
        let graphs = __query::<Graph>()
            .filter(Graph::owner_type.eq(owner_type) & Graph::owner_id.is_in(keys.to_vec()))
            .shared_lock()
            .count()
            .await?;
        if graphs > 0 {
            return refuse(Graph::META.table);
        }
    }
    // `github_links` names its linkable and its source polymorphically, with no foreign key: any
    // workspace's link naming the row refuses (Phase 5; the callers delete their links first).
    let linked = [
        (
            Issue::META.table,
            GithubLink::linkable_type,
            GithubLink::linkable_id,
            LINKABLE_ISSUE,
        ),
        (
            Project::META.table,
            GithubLink::linkable_type,
            GithubLink::linkable_id,
            LINKABLE_PROJECT,
        ),
        (
            GithubBranch::META.table,
            GithubLink::source_type,
            GithubLink::source_id,
            SOURCE_BRANCH,
        ),
        (
            GithubPullRequest::META.table,
            GithubLink::source_type,
            GithubLink::source_id,
            SOURCE_PULL_REQUEST,
        ),
    ];
    if let Some((_, kind, id, value)) = linked.into_iter().find(|(linked, ..)| *linked == table) {
        // One statement of point reads, `(SELECT id, id FROM github_links WHERE type = ? AND id = ?
        // LIMIT 1 FOR SHARE) UNION ALL …`, one per key in ascending order: each is a `ref` lookup on the
        // `(type, id)` index that locks that key's entries or its gap and nothing else. A single
        // `type = ? AND id IN (…)` over a full chunk was planned as a scan of that index (`index`),
        // which S-locked every link of every workspace (Task 5.0 fix round 1, I1; as Task 4.7 found for
        // the key-alone locks). `LIMIT 1`: one link found is enough to refuse.
        let mut sorted = keys.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let branches = sorted.into_iter().map(|key| {
            __query::<GithubLink>()
                .filter(kind.eq(value) & id.eq(key))
                .shared_lock()
                .select_column(GithubLink::id)
                .add_select([id.expr()])
                .limit(1)
        });
        let found: Vec<(u64, u64)> = db::union_all(branches).get().await?;
        if !found.is_empty() {
            return refuse(GithubLink::META.table);
        }
    }
    Ok(())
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
    narrowing: fn() -> Option<Narrowing>,
}

const fn owned_table<C: WorkspaceOwned + Model<Key = u64>>() -> OwnedTable {
    OwnedTable {
        table: C::META.table,
        rows: dependants::<C>,
        narrowing: narrowing::<C>,
    }
}

/// A model whose [`WorkspaceOwned::created_in`] narrows its `in_workspace`: the columns of its own
/// table that `created_in` names and `in_workspace` does not, and its `IMMUTABLE` columns.
#[doc(hidden)]
#[derive(Debug)]
pub struct Narrowing {
    pub table: &'static str,
    pub columns: Vec<String>,
    pub immutable: &'static [&'static str],
}

fn narrowing<C: WorkspaceOwned>() -> Option<Narrowing> {
    if PROBE_WORKSPACES
        .into_iter()
        .all(|probe| same_sql::<C>(C::created_in(probe), C::in_workspace(probe)))
    {
        return None;
    }
    let probe = PROBE_WORKSPACES[0];
    let scope = own_columns::<C>(C::in_workspace(probe));
    Some(Narrowing {
        table: C::META.table,
        columns: own_columns::<C>(C::created_in(probe))
            .into_iter()
            .filter(|column| !scope.contains(column))
            .collect(),
        immutable: C::IMMUTABLE,
    })
}

/// The columns of `M`'s own table a condition names, from its compiled SQL (a condition that does not
/// compile names `?`, which no model declares immutable: fail closed).
fn own_columns<M: Model>(condition: Condition) -> BTreeSet<String> {
    let Ok(sql) = db::table(M::META.table).filter(condition).to_sql() else {
        return BTreeSet::from(["?".to_owned()]);
    };
    let text = sql.text().replace('"', "`");
    let prefix = format!("`{}`.`", M::META.table);
    text.match_indices(&prefix)
        .filter_map(|(at, _)| {
            let rest = &text[at + prefix.len()..];
            rest.find('`').map(|end| rest[..end].to_owned())
        })
        .collect()
}

/// Every owned model whose `created_in` narrows its `in_workspace`, for the test that pins
/// [`WorkspaceOwned::created_in`]'s rule.
#[doc(hidden)]
pub fn __created_in_narrowings() -> Vec<Narrowing> {
    OWNED_TABLES.iter().filter_map(|owned| (owned.narrowing)()).collect()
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
            .filter(owned_whatever_parents::<C>(workspace_id))
            .shared_lock()
            .pluck(C::META.key)
            .await?;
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
    owned_table::<WorkspaceInvitation>(),
    owned_table::<WorkspaceJoinRequest>(),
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
    owned_table::<Comment>(),
    owned_table::<IssueRelation>(),
    owned_table::<IssueResource>(),
    owned_table::<Media>(),
    owned_table::<IssueSubscription>(),
    owned_table::<InboxRead>(),
    owned_table::<Attachment>(),
    owned_table::<Reaction>(),
    owned_table::<Plan>(),
    owned_table::<ProjectMember>(),
    owned_table::<ProjectActivity>(),
    owned_table::<ProjectResource>(),
    owned_table::<CycleResource>(),
    owned_table::<Initiative>(),
    owned_table::<InitiativeMember>(),
    owned_table::<InitiativeProject>(),
    owned_table::<IssueView>(),
    owned_table::<Graph>(),
    owned_table::<GraphNode>(),
    owned_table::<GraphReference>(),
    owned_table::<GraphEdge>(),
    owned_table::<GithubInstallation>(),
    owned_table::<GithubRepo>(),
    owned_table::<GithubBranch>(),
    owned_table::<GithubPullRequest>(),
    owned_table::<GithubLinkedPullRequest>(),
    owned_table::<GithubLink>(),
    owned_table::<GithubWebhookEvent>(),
    owned_table::<TelegramBatch>(),
    owned_table::<TelegramPendingEvent>(),
    owned_table::<Client>(),
    owned_table::<ClientTeam>(),
    owned_table::<ClientInvitation>(),
    owned_table::<Offer>(),
    owned_table::<OfferPackage>(),
    owned_table::<OfferPackageIssue>(),
    owned_table::<OfferPackageDependency>(),
    owned_table::<OfferDeck>(),
    owned_table::<OfferImage>(),
    owned_table::<SupportWidget>(),
    owned_table::<SupportTicket>(),
    owned_table::<SupportTicketFile>(),
    owned_table::<AgentProfile>(),
    owned_table::<IssueCriterion>(),
    owned_table::<Delivery>(),
    owned_table::<Decision>(),
    owned_table::<IssueQuestion>(),
    owned_table::<PullRequestFile>(),
];

/// The tables of [`OWNED_TABLES`], for the architecture test.
#[doc(hidden)]
pub fn __owned_tables() -> Vec<&'static str> {
    OWNED_TABLES.iter().map(|owned| owned.table).collect()
}

/// `query` narrowed to the workspace's rows that are not soft-deleted, under parents that are not
/// either ([`owned_through`]).
fn scoped<M: WorkspaceOwned>(query: Builder<M>, workspace_id: u64) -> Builder<M> {
    // An `in_workspace` that reached the narrow door while `owned_whatever_parents` builds a
    // condition would be widened with it: a future misuse shows up in the tests.
    debug_assert!(
        !TRASHED_PARENTS.with(Cell::get),
        "a narrow door path ran inside a widened condition"
    );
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

/// Every workspace `user_id` is a member of, by name in the database's order, for the MCP tools.
/// `user_id` must be the authenticated principal, as in [`memberships_of`].
pub async fn workspaces_of(user_id: u64) -> laravel::Result<Vec<Workspace>> {
    let mine = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .select_column(WorkspaceMember::workspace_id);
    Workspace::query()
        .filter(Workspace::id.is_in(mine))
        .order_by(Workspace::name)
        .order_by(Workspace::id)
        .get()
        .await
}

/// How many members each workspace of `user_id` has, by workspace id, in one query. `user_id` must
/// be the authenticated principal, as in [`memberships_of`].
pub async fn member_counts_of(user_id: u64) -> laravel::Result<HashMap<u64, u64>> {
    let mine = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .select_column(WorkspaceMember::workspace_id);
    let members = WorkspaceMember::query()
        .filter(WorkspaceMember::workspace_id.is_in(mine))
        .pluck(WorkspaceMember::workspace_id)
        .await?;
    let mut counts = HashMap::new();
    for workspace_id in members {
        *counts.entry(workspace_id).or_default() += 1;
    }
    Ok(counts)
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

    // A client's contact has no workspace, even if a membership row said otherwise.
    let workspace = match user.client_id {
        Some(_) => None,
        None => resolve(&request, user.id).await?,
    };
    let resolution = match workspace {
        Some(workspace) => {
            let door = CurrentWorkspace::for_member(workspace, user.id)
                .await?
                .ok_or_else(|| laravel::abort_with(403, laravel::lang::get!(NOT_A_MEMBER)))?;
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
            Some(Resolution::NoWorkspace) => Err(laravel::abort_with(403, laravel::lang::get!("No active workspace."))),
            None => Err(laravel::Error::msg(
                "CurrentWorkspace needs the `resolve_workspace` middleware on this route",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quoted name also lands inside the optimizer-hint comment (`/*+ INDEX(`t` PRIMARY) */`): a
    /// `*/` there would end the comment, a backquote the identifier (review 4.7, hardening).
    #[test]
    fn a_quoted_name_can_end_neither_the_hint_nor_the_identifier() {
        assert_eq!(quoted("graph_nodes").unwrap(), "`graph_nodes`");
        for hostile in ["a*/b", "a`b", "a b", ""] {
            let rendered = quoted(hostile);
            assert!(rendered.is_err(), "{hostile:?} rendered as {rendered:?}");
        }
    }

    /// The operations check every name they will quote first (`force_delete_all`,
    /// `force_delete_owned_by`, `touch_all` call this before any statement): one bad name refuses all.
    #[test]
    fn every_name_a_hinted_write_quotes_is_checked_together() {
        assert!(quotable(&["graph_nodes", "id", "last_referenced_at", UPDATED_AT]).is_ok());
        assert!(quotable(&["graph_nodes", "id", "x*/y"]).is_err());
        assert!(quotable(&["graph`nodes", "id"]).is_err());
    }
}
