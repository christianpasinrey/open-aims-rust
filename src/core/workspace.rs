//! The only door to workspace-owned data.
//!
//! PHP constrained every query with a global Eloquent scope (`BelongsToWorkspace`). Laravel Rust has
//! no global scopes and no soft-delete filtering, so a workspace-owned model is read and created
//! only through a [`CurrentWorkspace`], which exists only for a member of that workspace. The
//! architecture test `no_unscoped_queries_on_workspace_owned_models` rejects any other query entry
//! point on these models outside this file.

use std::panic::Location;

use laravel::auth::Auth;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::db::{self, Builder, Condition};
use laravel::http::{Next, middleware};
use laravel::model::{__query, Column, IntoCreate, Model};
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
        let query = self.query_with_trashed::<M>();
        match M::DELETED_AT {
            Some(deleted_at) => query.filter(deleted_at.is_null()),
            None => query,
        }
    }

    /// A query of `M`'s rows in this workspace, soft-deleted rows included.
    pub fn query_with_trashed<M: WorkspaceOwned>(&self) -> Builder<M> {
        __query::<M>().filter(M::in_workspace(self.workspace.id))
    }

    /// Creates a row of `M` in this workspace.
    ///
    /// `workspace_id` always comes from the door: a value the draft sets is overwritten. A model owned
    /// through a parent is created in a transaction that rolls back with a `403` when the parent the
    /// draft names is not in this workspace.
    #[track_caller]
    pub fn create<M: WorkspaceOwned>(&self, draft: impl IntoCreate<M>) -> impl Future<Output = laravel::Result<M>> {
        let mut create = draft.__into_create(Location::caller());
        if let Some(workspace_id) = M::WORKSPACE_ID {
            create = create.set(workspace_id, self.workspace.id);
        }
        let in_workspace = M::in_workspace(self.workspace.id);

        async move {
            db::transaction(async |_| {
                let model = create.await?;
                let owned = __query::<M>()
                    .filter(in_workspace)
                    .filter(M::META.key.eq(M::META.key.get(&model).clone()))
                    .exists()
                    .await?;
                if !owned {
                    return Err(laravel::abort_with(403, NOT_A_MEMBER));
                }
                Ok(model)
            })
            .await
        }
    }

    /// The door for `user_id` into `workspace`, or `None` when they are not a member.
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
