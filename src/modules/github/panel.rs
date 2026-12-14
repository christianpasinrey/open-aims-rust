//! The GitHub props of the issue and project pages: PHP's `loadPolymorphicLinks` and
//! `loadAvailableSources` (the same code in `IssueDetailController` and `ProjectDetailController`)
//! and the issue page's legacy list.
//!
//! Everything is read through the door. PHP looks a link's branch or pull request up by id alone,
//! so a link whose source is another workspace's row shows that row's name; here such a link shows
//! nothing. Rows of equal date are ordered by id, newest first (PHP leaves them to the database).

use std::collections::HashMap;

use serde_json::{Value, json};

use super::models::{
    GithubBranch, GithubLink, GithubLinkedPullRequest, GithubPullRequest, GithubRepo, SOURCE_BRANCH,
    SOURCE_PULL_REQUEST,
};
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::media::models::rawurlencode;

/// The branches and pull requests the picker offers, of each.
const AVAILABLE: u64 = 100;

/// `linked_branches` and `linked_pull_requests` of one issue or project.
pub struct Linked {
    pub branches: Vec<Value>,
    pub pull_requests: Vec<Value>,
}

async fn repo_names(ws: &CurrentWorkspace, ids: Vec<u64>) -> laravel::Result<HashMap<u64, String>> {
    Ok(ws
        .query::<GithubRepo>()
        .filter(GithubRepo::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|repo| (repo.id, repo.full_name))
        .collect())
}

/// The live links of the row of class `linkable_type` (the door's `LINKABLE_*`), newest first. A
/// link whose branch is trashed is not listed, as in PHP.
pub async fn linked(ws: &CurrentWorkspace, linkable_type: &str, linkable_id: u64) -> laravel::Result<Linked> {
    let links = ws
        .query::<GithubLink>()
        .filter(GithubLink::linkable_type.eq(linkable_type) & GithubLink::linkable_id.eq(linkable_id))
        .order_by(GithubLink::created_at.desc())
        .order_by(GithubLink::id.desc())
        .get()
        .await?;
    let ids_of = |kind: &str| -> Vec<u64> {
        links
            .iter()
            .filter(|link| link.source_type == kind)
            .map(|link| link.source_id)
            .collect()
    };
    let branches: HashMap<u64, GithubBranch> = ws
        .query::<GithubBranch>()
        .filter(GithubBranch::id.is_in(ids_of(SOURCE_BRANCH)))
        .get()
        .await?
        .into_iter()
        .map(|branch| (branch.id, branch))
        .collect();
    let pulls: HashMap<u64, GithubPullRequest> = ws
        .query::<GithubPullRequest>()
        .filter(GithubPullRequest::id.is_in(ids_of(SOURCE_PULL_REQUEST)))
        .get()
        .await?
        .into_iter()
        .map(|pull| (pull.id, pull))
        .collect();
    let repos = repo_names(ws, branches.values().map(|branch| branch.repo_id).collect()).await?;

    let mut linked = Linked {
        branches: Vec::new(),
        pull_requests: Vec::new(),
    };
    for link in &links {
        let linked_at = link.created_at.as_ref().map(iso8601);
        if link.source_type == SOURCE_BRANCH {
            let Some(branch) = branches.get(&link.source_id) else {
                continue;
            };
            let repo = repos.get(&branch.repo_id).map_or("", String::as_str);
            let url =
                (!repo.is_empty()).then(|| format!("https://github.com/{repo}/tree/{}", rawurlencode(&branch.name)));
            linked.branches.push(json!({
                "id": branch.id,
                "name": branch.name,
                "head_sha": branch.head_sha,
                "repo_full_name": repo,
                "html_url": url,
                "last_pushed_at": branch.last_pushed_at.as_ref().map(iso8601),
                "link_id": link.id,
                "auto": link.auto,
                "linked_at": linked_at,
            }));
        } else if let Some(pull) = pulls.get(&link.source_id) {
            linked.pull_requests.push(json!({
                "id": pull.id,
                "number": pull.number,
                "title": pull.title,
                "state": pull.state,
                "merged": pull.merged,
                "head_branch_name": pull.head_branch_name,
                "html_url": pull.html_url,
                "link_id": link.id,
                "auto": link.auto,
                "linked_at": linked_at,
            }));
        }
    }
    Ok(linked)
}

/// The issue page's `legacy_linked_pull_requests`.
pub async fn legacy(ws: &CurrentWorkspace, issue_id: u64) -> laravel::Result<Vec<Value>> {
    let rows = ws
        .query::<GithubLinkedPullRequest>()
        .filter(GithubLinkedPullRequest::issue_id.eq(issue_id))
        .order_by(GithubLinkedPullRequest::opened_at.desc())
        .order_by(GithubLinkedPullRequest::id.desc())
        .get()
        .await?;
    Ok(rows
        .iter()
        .map(|pull| {
            json!({
                "id": pull.id,
                "number": pull.pr_number,
                "title": pull.pr_title,
                "state": pull.pr_state,
                "url": pull.pr_url,
                "branch_name": pull.branch_name,
                "author_login": pull.author_login,
                "opened_at": pull.opened_at.as_ref().map(iso8601),
                "closed_at": pull.closed_at.as_ref().map(iso8601),
                "merged_at": pull.merged_at.as_ref().map(iso8601),
            })
        })
        .collect())
}

/// `available_github_sources`: the picker's pool, the latest branches and then the latest pull
/// requests of the workspace.
pub async fn available(ws: &CurrentWorkspace) -> laravel::Result<Vec<Value>> {
    let branches = ws
        .query::<GithubBranch>()
        .order_by(GithubBranch::last_pushed_at.desc())
        .order_by(GithubBranch::id.desc())
        .limit(AVAILABLE)
        .get()
        .await?;
    let pulls = ws
        .query::<GithubPullRequest>()
        .order_by(GithubPullRequest::opened_at.desc())
        .order_by(GithubPullRequest::id.desc())
        .limit(AVAILABLE)
        .get()
        .await?;
    let repo_ids = branches
        .iter()
        .map(|branch| branch.repo_id)
        .chain(pulls.iter().map(|pull| pull.repo_id))
        .collect();
    let repos = repo_names(ws, repo_ids).await?;
    let repo = |id: u64| repos.get(&id).map_or("", String::as_str);

    Ok(branches
        .iter()
        .map(|branch| json!({ "kind": "branch", "id": branch.id, "label": branch.name, "sublabel": repo(branch.repo_id) }))
        .chain(pulls.iter().map(|pull| {
            json!({
                "kind": "pull_request",
                "id": pull.id,
                "label": format!("#{} {}", pull.number, pull.title),
                "sublabel": format!("{} · {}", repo(pull.repo_id), pull.head_branch_name.as_deref().unwrap_or("")),
            })
        }))
        .collect())
}
