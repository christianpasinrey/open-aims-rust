//! PHP's `WorkspaceDiscoveryController`: finding open and request-only workspaces of every tenant,
//! and joining one. Like the inbox, it needs no current workspace.

use laravel::auth::Authenticated;
use laravel::mail;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::{self, JoinOutcome, discover_workspaces, join_workspace};
use crate::models::User;
use crate::modules::issues::handlers as issues;
use crate::modules::workspaces::mails::WorkspaceJoinRequestMail;

#[laravel::query]
pub struct SearchQuery {
    pub q: Option<String>,
}

/// `GET /workspaces/search?q=`: name, slug and the caller's relationship, at most ten.
pub async fn search(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<SearchQuery>,
) -> laravel::Result<Json<Value>> {
    let found = discover_workspaces(user.id, query.q.as_deref().unwrap_or("")).await?;

    Ok(Json(json!({ "data": found })))
}

/// `POST /workspaces/{slug}/join`: a member goes straight there, an `open` workspace takes the user in
/// as a `member`, a `request` one gets a pending request (and its owners and admins a mail).
pub async fn join(
    Authenticated(user): Authenticated<User>,
    Params(slug): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    // PHP's `where('slug', '[A-Za-z0-9\-]+')`.
    if slug.is_empty() || !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(laravel::abort(404));
    }

    match join_workspace(&slug, user.id).await? {
        JoinOutcome::Member(door) => {
            request.session()?.put(workspace::SESSION_KEY, door.workspace().id);

            Ok(Redirect::route(issues::index, ()))
        }
        JoinOutcome::Requested { workspace, notify } => {
            for admin in notify {
                mail::to(admin.email.as_str())
                    .queue(WorkspaceJoinRequestMail {
                        workspace_name: workspace.name.clone(),
                        requester_name: user.name.clone(),
                    })
                    .await?;
            }

            Ok(Redirect::back())
        }
    }
}
