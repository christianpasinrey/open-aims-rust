//! The GitHub settings page: PHP's `GithubIntegrationSettingsController@show`, `GET
//! /workspace/github`, and the redirect from its old address. Read-only, for any member.
//!
//! Where this differs from PHP on purpose:
//! - `installUrl` is the port's own `/gh/install`, which makes the session state GitHub must bring
//!   back (D84). PHP hands the page GitHub's URL with the workspace slug as the state.
//! - D89: a team shows the repository of its own row. PHP builds one map of team keys for every
//!   workspace, so a team shows what another workspace's team of the same key was given.
//! - The pull requests of equal `opened_at` are ordered by id, newest first (PHP leaves them to
//!   the database).
//! - A delivery's payload is never read: the columns the page shows are plucked one by one, since a
//!   model query reads every column and a delivery can carry megabytes.

use std::collections::HashMap;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::app;
use super::models::{
    GithubBranch, GithubInstallation, GithubLinkedPullRequest, GithubPullRequest, GithubRepo, GithubWebhookEvent,
};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::media::models::rawurlencode;
use crate::modules::teams::models::Team;

const RECENT_LINKED: u64 = 20;
const BRANCHES: u64 = 50;
const PULLS: u64 = 50;
const EVENTS: u64 = 25;

/// Every verb of `/settings/github`, the page's address before it moved.
pub async fn moved(_ws: CurrentWorkspace) -> Redirect {
    Redirect::to("/workspace/github")
}

pub async fn show(ws: CurrentWorkspace) -> laravel::Result<Page> {
    let installations = ws
        .query::<GithubInstallation>()
        .order_by(GithubInstallation::id)
        .get()
        .await?;
    let installation_ids: Vec<u64> = installations.iter().map(|installation| installation.id).collect();
    let teams = ws.query::<Team>().order_by(Team::key).get().await?;
    let repos: HashMap<u64, String> = ws
        .query::<GithubRepo>()
        .get()
        .await?
        .into_iter()
        .map(|repo| (repo.id, repo.full_name))
        .collect();
    let repo_ids: Vec<u64> = repos.keys().copied().collect();

    let branches = ws
        .query::<GithubBranch>()
        .filter(GithubBranch::repo_id.is_in(repo_ids.clone()))
        .order_by(GithubBranch::last_pushed_at.desc())
        .order_by(GithubBranch::updated_at.desc())
        .limit(BRANCHES)
        .get()
        .await?;
    let pulls = ws
        .query::<GithubPullRequest>()
        .filter(GithubPullRequest::repo_id.is_in(repo_ids))
        .order_by(GithubPullRequest::opened_at.desc())
        .order_by(GithubPullRequest::id.desc())
        .limit(PULLS)
        .get()
        .await?;

    Ok(inertia::render(
        "workspace/Github",
        props! {
            configured => app::is_configured(),
            installUrl => "/gh/install",
            appName => app::app_name(),
            installations => installations.iter().map(|installation| json!({
                "id": installation.id,
                "installation_id": installation.installation_id,
                "account_login": installation.account_login,
                "account_type": installation.account_type,
                "repository_selection": installation.repository_selection,
                "suspended_at": installation.suspended_at.as_ref().map(iso8601),
                "created_at": installation.created_at.as_ref().map(iso8601),
            })).collect::<Vec<_>>(),
            teams => teams.iter().map(|team| json!({
                "id": team.id,
                "key": team.key,
                "name": team.name,
                "color": team.color,
                "repo_full_name": team.github_repo_full_name,
            })).collect::<Vec<_>>(),
            recentPullRequests => recent_linked(&ws, &installation_ids, &teams).await?,
            branches => branches.iter().map(|branch| {
                let repo = repos.get(&branch.repo_id);
                json!({
                    "id": branch.id,
                    "name": branch.name,
                    "head_sha": branch.head_sha.as_deref().map(|sha| sha.chars().take(8).collect::<String>()),
                    "repo_full_name": repo,
                    "last_pusher_login": branch.last_pusher_login,
                    "last_pushed_at": branch.last_pushed_at.as_ref().map(iso8601),
                    "html_url": repo.map(|repo| format!("https://github.com/{repo}/tree/{}", rawurlencode(&branch.name))),
                })
            }).collect::<Vec<_>>(),
            pulls => pulls.iter().map(|pull| json!({
                "id": pull.id,
                "number": pull.number,
                "title": pull.title,
                "state": pull.state,
                "merged": pull.merged,
                "draft": pull.draft,
                "head_branch_name": pull.head_branch_name,
                "base_ref": pull.base_ref,
                "html_url": pull.html_url,
                "author_login": pull.author_login,
                "opened_at": pull.opened_at.as_ref().map(iso8601),
                "closed_at": pull.closed_at.as_ref().map(iso8601),
                "merged_at": pull.merged_at.as_ref().map(iso8601),
                "repo_full_name": repos.get(&pull.repo_id),
            })).collect::<Vec<_>>(),
            events => events(&ws, &installation_ids).await?,
        },
    ))
}

/// The legacy links, newest first. A link whose issue is trashed is listed without it, as PHP's.
async fn recent_linked(ws: &CurrentWorkspace, installations: &[u64], teams: &[Team]) -> laravel::Result<Vec<Value>> {
    let recent = ws
        .query_with_trashed::<GithubLinkedPullRequest>()
        .filter(GithubLinkedPullRequest::installation_id.is_in(installations.to_vec()))
        .order_by(GithubLinkedPullRequest::opened_at.desc())
        .order_by(GithubLinkedPullRequest::id.desc())
        .limit(RECENT_LINKED)
        .get()
        .await?;
    let issue_ids: Vec<u64> = recent.iter().map(|link| link.issue_id).collect();
    let issues: HashMap<u64, Issue> = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(issue_ids))
        .get()
        .await?
        .into_iter()
        .map(|issue| (issue.id, issue))
        .collect();

    Ok(recent
        .iter()
        .map(|link| {
            let issue = issues.get(&link.issue_id).map(|issue| {
                let key = teams
                    .iter()
                    .find(|team| team.id == issue.team_id)
                    .map_or("ISS", |team| team.key.as_str());
                json!({ "identifier": format!("{key}-{}", issue.number), "title": issue.title })
            });
            json!({
                "id": link.id,
                "number": link.pr_number,
                "title": link.pr_title,
                "state": link.pr_state,
                "url": link.pr_url,
                "branch_name": link.branch_name,
                "author_login": link.author_login,
                "opened_at": link.opened_at.as_ref().map(iso8601),
                "issue": issue,
            })
        })
        .collect())
}

/// The latest deliveries, column by column inside one snapshot, so no payload leaves the database.
async fn events(ws: &CurrentWorkspace, installations: &[u64]) -> laravel::Result<Vec<Value>> {
    let installations = installations.to_vec();
    db::transaction(async |_| {
        let ids = ws
            .query::<GithubWebhookEvent>()
            .filter(GithubWebhookEvent::installation_id.is_in(installations))
            .order_by(GithubWebhookEvent::received_at.desc())
            .order_by(GithubWebhookEvent::id.desc())
            .limit(EVENTS)
            .pluck(GithubWebhookEvent::id)
            .await?;
        let rows = || {
            ws.query::<GithubWebhookEvent>()
                .filter(GithubWebhookEvent::id.is_in(ids.clone()))
                .order_by(GithubWebhookEvent::received_at.desc())
                .order_by(GithubWebhookEvent::id.desc())
        };
        let kinds = rows().pluck(GithubWebhookEvent::event_type).await?;
        let actions = rows().pluck(GithubWebhookEvent::action).await?;
        let repositories = rows().pluck(GithubWebhookEvent::repository_full_name).await?;
        let senders = rows().pluck(GithubWebhookEvent::sender_login).await?;
        let signed = rows().pluck(GithubWebhookEvent::signature_ok).await?;
        let processed = rows().pluck(GithubWebhookEvent::processed_at).await?;
        let errors = rows().pluck(GithubWebhookEvent::processing_error).await?;
        let received = rows().pluck(GithubWebhookEvent::received_at).await?;
        // One snapshot gives every column the same rows; anything else is not worth showing.
        if [
            kinds.len(),
            actions.len(),
            repositories.len(),
            senders.len(),
            signed.len(),
            processed.len(),
            errors.len(),
            received.len(),
        ]
        .iter()
        .any(|length| *length != ids.len())
        {
            return Ok(Vec::new());
        }

        Ok((0..ids.len())
            .map(|row| {
                json!({
                    "id": ids[row],
                    "event_type": kinds[row],
                    "action": actions[row],
                    "repository_full_name": repositories[row],
                    "sender_login": senders[row],
                    "signature_ok": signed[row],
                    "processed_at": processed[row].as_ref().map(iso8601),
                    "processing_error": errors[row],
                    "received_at": iso8601(&received[row]),
                })
            })
            .collect())
    })
    .await
}
