//! PHP's `LinkPullRequestAction`: ties a pull request to the issue or issues its head branch names,
//! and completes the issue when the pull request is merged into `main` or `master`.
//!
//! Everything is read and written through the door it is handed, so a branch name can only ever
//! match issues of the installation's own workspace (PHP filters by `workspace_id` by hand).

use std::sync::LazyLock;

use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use regex::Regex;
use serde_json::{Value, json};

use super::ingest::{php_int, text, timestamp};
use super::models::{
    GithubInstallation, GithubLink, GithubLinkedPullRequest, GithubPullRequest, LINKABLE_ISSUE, SOURCE_PULL_REQUEST,
};
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::activity;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::telegram::php_text::str_limit_end;

/// The most issues one branch name links (issues that share a `git_branch_name`).
const ISSUES_PER_BRANCH: u64 = 50;

static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([A-Za-z]+)-([0-9]+)").expect("a pattern"));

#[derive(Fill)]
#[fills(GithubLinkedPullRequest)]
struct LinkedFill {
    issue_id: u64,
    installation_id: u64,
    pr_number: u32,
    pr_node_id: Option<String>,
    pr_title: String,
    pr_state: String,
    pr_url: String,
    branch_name: String,
    author_login: Option<String>,
    opened_at: Option<Timestamp>,
    closed_at: Option<Timestamp>,
    merged_at: Option<Timestamp>,
}

#[derive(Fill)]
#[fills(GithubLink)]
struct NewLink {
    source_type: String,
    source_id: u64,
    linkable_type: String,
    linkable_id: u64,
    linked_by_user_id: Option<u64>,
    auto: bool,
}

#[derive(Fill)]
#[fills(Issue)]
struct Completed {
    workflow_state_id: Sometimes<u64>,
    completed_at: Sometimes<Option<Timestamp>>,
}

/// Links `pull` (GitHub's pull request object) to the issues its head branch names, and returns how
/// many links were created or changed.
///
/// As PHP: one row per `(installation, pr_node_id)`, so when several issues share the branch the
/// row ends on the last of them; `branch_linked` is logged when the row is created, `branch_merged`
/// the first time it is seen merged, and a merge into `main` or `master` moves the issue to its
/// team's first completed state unless it is already completed or canceled.
pub async fn link_pull_request(
    ws: &CurrentWorkspace,
    installation: &GithubInstallation,
    pull: &Value,
) -> laravel::Result<u32> {
    let branch = text(pull.get("head").and_then(|head| head.get("ref"))).unwrap_or_default();
    if branch.is_empty() {
        return Ok(0);
    }
    let issues = matched_issues(ws, &branch).await?;
    if issues.is_empty() {
        return Ok(0);
    }
    let state = pull_state(pull);
    let base_ref = text(pull.get("base").and_then(|base| base.get("ref"))).unwrap_or_else(|| "main".to_owned());
    let node_id = text(pull.get("node_id")).unwrap_or_default();
    let number = u32::try_from(php_int(pull.get("number"))).unwrap_or(0);
    let url = text(pull.get("html_url")).unwrap_or_default();
    let title = text(pull.get("title")).unwrap_or_default();

    let mut linked = 0;
    for issue in &issues {
        let existing = ws
            .query::<GithubLinkedPullRequest>()
            .filter(
                GithubLinkedPullRequest::installation_id.eq(installation.id)
                    & GithubLinkedPullRequest::pr_node_id.eq(node_id.clone()),
            )
            .first()
            .await?;
        let previous_state = existing.as_ref().map(|row| row.pr_state.clone());
        let fill = LinkedFill {
            issue_id: issue.id,
            installation_id: installation.id,
            pr_number: number,
            pr_node_id: Some(node_id.clone()),
            pr_title: str_limit_end(&title, 250, ""),
            pr_state: state.to_owned(),
            pr_url: url.clone(),
            branch_name: branch.clone(),
            author_login: text(pull.get("user").and_then(|user| user.get("login"))),
            opened_at: timestamp(pull.get("created_at")),
            closed_at: timestamp(pull.get("closed_at")),
            merged_at: timestamp(pull.get("merged_at")),
        };
        let created = existing.is_none();
        let row = match &existing {
            Some(row) => ws.update(row, fill).await?,
            None => ws.create(fill).await?,
        };
        if created {
            activity::automatic(
                ws,
                issue.id,
                "branch_linked",
                json!({ "branch_name": branch, "pr_number": number, "pr_url": url, "pr_title": title }),
            )
            .await?;
        }
        if !node_id.is_empty() {
            mirror_link(ws, &node_id, issue).await?;
        }
        if state == "merged" && previous_state.as_deref() != Some("merged") {
            activity::automatic(
                ws,
                issue.id,
                "branch_merged",
                json!({ "branch_name": branch, "base_branch": base_ref, "pr_number": number, "pr_url": url }),
            )
            .await?;
            if base_ref == "main" || base_ref == "master" {
                complete(ws, issue).await?;
            }
        }
        if created || existing.as_ref().is_some_and(|before| changed(before, &row)) {
            linked += 1;
        }
    }
    Ok(linked)
}

/// Whether the upsert changed anything PHP's `wasChanged` would see.
fn changed(before: &GithubLinkedPullRequest, after: &GithubLinkedPullRequest) -> bool {
    (
        before.issue_id,
        before.pr_number,
        &before.pr_title,
        &before.pr_state,
        &before.pr_url,
        &before.branch_name,
        &before.author_login,
        before.opened_at,
        before.closed_at,
        before.merged_at,
    ) != (
        after.issue_id,
        after.pr_number,
        &after.pr_title,
        &after.pr_state,
        &after.pr_url,
        &after.branch_name,
        &after.author_login,
        after.opened_at,
        after.closed_at,
        after.merged_at,
    )
}

/// PHP's `matchIssues`: the issues whose `git_branch_name` is the branch, or else the issue the
/// first `KEY-N` in the branch names (`eng-12-fix` is `ENG-12`).
async fn matched_issues(ws: &CurrentWorkspace, branch: &str) -> laravel::Result<Vec<Issue>> {
    let exact = ws
        .query::<Issue>()
        .filter(Issue::git_branch_name.eq(branch.to_owned()))
        .order_by(Issue::id)
        .limit(ISSUES_PER_BRANCH)
        .get()
        .await?;
    if !exact.is_empty() {
        return Ok(exact);
    }
    let Some(named) = IDENTIFIER.captures(branch) else {
        return Ok(Vec::new());
    };
    // PHP's `(int)` of a run of digits too long for an integer is its largest integer: no issue.
    let Ok(number) = named[2].parse::<u64>() else {
        return Ok(Vec::new());
    };
    let Some(team) = ws
        .query::<Team>()
        .filter(Team::key.eq(named[1].to_ascii_uppercase()))
        .first()
        .await?
    else {
        return Ok(Vec::new());
    };
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;
    Ok(issue.into_iter().collect())
}

/// PHP's `resolveState`.
fn pull_state(pull: &Value) -> &'static str {
    let merged_at = match pull.get("merged_at") {
        None | Some(Value::Null) => false,
        Some(Value::String(at)) => !matches!(at.as_str(), "" | "0"),
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(_)) => true,
    };
    if merged_at || pull.get("merged") == Some(&Value::Bool(true)) {
        "merged"
    } else if pull.get("state").and_then(Value::as_str) == Some("closed") {
        "closed"
    } else {
        "open"
    }
}

/// The automatic `github_links` row between the pull request row of this node id and `issue`,
/// unless it is there (PHP's `firstOrCreate`).
async fn mirror_link(ws: &CurrentWorkspace, node_id: &str, issue: &Issue) -> laravel::Result<()> {
    let Some(pull) = ws
        .query::<GithubPullRequest>()
        .filter(GithubPullRequest::node_id.eq(node_id.to_owned()))
        .first()
        .await?
    else {
        return Ok(());
    };
    let there = ws
        .query::<GithubLink>()
        .filter(
            GithubLink::source_type.eq(SOURCE_PULL_REQUEST)
                & GithubLink::source_id.eq(pull.id)
                & GithubLink::linkable_type.eq(LINKABLE_ISSUE)
                & GithubLink::linkable_id.eq(issue.id),
        )
        .exists()
        .await?;
    if !there {
        ws.create(NewLink {
            source_type: SOURCE_PULL_REQUEST.to_owned(),
            source_id: pull.id,
            linkable_type: LINKABLE_ISSUE.to_owned(),
            linkable_id: issue.id,
            linked_by_user_id: None,
            auto: true,
        })
        .await?;
    }
    Ok(())
}

/// PHP's `autoTransitionToCompleted`: the issue moves to its team's first completed state (by
/// position) unless it is completed or canceled already, and a `status_changed` row with no actor
/// says why. `completed_at` is kept when set.
async fn complete(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<()> {
    let issue = ws.lock(issue).await?;
    let current = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id))
        .first()
        .await?;
    if current
        .as_ref()
        .is_some_and(|state| matches!(state.kind.as_str(), "completed" | "canceled"))
    {
        return Ok(());
    }
    let Some(completed) = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(issue.team_id) & WorkflowState::kind.eq("completed"))
        .order_by(WorkflowState::position)
        .first()
        .await?
    else {
        return Ok(());
    };
    ws.update(
        &issue,
        Completed {
            workflow_state_id: Sometimes::Present(completed.id),
            completed_at: Sometimes::Present(Some(issue.completed_at.unwrap_or_else(|| laravel::now().timestamp()))),
        },
    )
    .await?;
    let described =
        |state: &WorkflowState| json!({ "id": state.id, "name": state.name, "type": state.kind, "color": state.color });
    activity::automatic(
        ws,
        issue.id,
        "status_changed",
        json!({
            "from": current.as_ref().map(described),
            "to": described(&completed),
            "auto": true,
            "reason": "pr_merged",
        }),
    )
    .await
}
