//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesStart`.

use async_trait::async_trait;
use laravel::db;
use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use super::board::{Board, branch_name};
use super::lookup::IDENTIFIER_RULE;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::models::Issue;
use crate::modules::issues::refs::find_issue_by_identifier;
use crate::modules::issues::{activity, transitions};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Pick up an issue in one call. If it is not started yet: assigns it to the \
     caller and moves it to the team's first started state. Always returns the `branch` to work on \
     (stored on the issue so a pull request from that branch links itself) and a `brief`: title, \
     description with its acceptance criteria, branch and URL, ready to hand to a coding agent. Safe \
     to repeat: an issue already started, completed or canceled keeps its state and assignee \
     (`changed: false`).";

/// State types an issue can still be started from.
const STARTABLE: [&str; 3] = ["triage", "backlog", "unstarted"];

const RULES: Rules = &[("identifier", IDENTIFIER_RULE)];

pub struct IssuesStart;

#[async_trait]
impl Tool for IssuesStart {
    fn name(&self) -> &'static str {
        "issues-start"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "description": "Issue id (e.g. \"LAM-275\").", "type": "string" },
                "workspace_slug": { "description": "Optional workspace override.", "type": "string" },
            },
            "type": "object",
            "required": ["identifier"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_start(ctx, &arguments).await)
    }
}

/// What starting writes: the move, the caller and the stamp (only for a startable issue) and the
/// branch (only while none is stored). A field left `Missing` is not touched.
#[derive(Fill)]
#[fills(Issue)]
struct Start {
    workflow_state_id: Sometimes<u64>,
    assignee_user_id: Sometimes<Option<u64>>,
    started_at: Sometimes<Option<Timestamp>>,
    git_branch_name: Sometimes<Option<String>>,
}

async fn issues_start(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesStart, arguments)?;
    let typed = args.get("identifier").map(php_string).unwrap_or_default();

    let issue = find_issue_by_identifier(&ws, &typed)
        .await?
        .map_err(ToolError::Message)?;
    let Some(team) = ws.query::<Team>().filter(Team::id.eq(issue.team_id)).first().await? else {
        return Err(ToolError::failed("a found issue has a team"));
    };
    let identifier = format!("{}-{}", team.key, issue.number);

    // An archived issue is hidden from every list: starting it would put work on something nobody can see.
    if issue.archived_at.is_some() {
        return Err(ToolError::message(format!(
            "{identifier} is archived. Unarchive it before starting work."
        )));
    }
    let current = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id))
        .first()
        .await?;
    let startable = current.is_some_and(|state| STARTABLE.contains(&state.kind.as_str()));

    let started = if startable {
        let state = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::team_id.eq(issue.team_id) & WorkflowState::kind.eq("started"))
            .order_by(WorkflowState::position)
            .order_by(WorkflowState::id)
            .first()
            .await?;
        Some(state.ok_or_else(|| ToolError::message(format!("Team '{}' has no started state.", team.key)))?)
    } else {
        None
    };

    let issue = write_start(&ws, &issue, started.as_ref(), &identifier, ctx.user.id).await?;

    let board = Board::load(&ws, std::slice::from_ref(&issue)).await?;
    let row = board.row(&issue);
    let identifier = board.identifier(&issue);
    let branch = branch_name(issue.git_branch_name.as_deref(), &issue.title, &identifier);
    let url = row["url"].as_str().unwrap_or_default().to_owned();

    Ok(json!({
        "identifier": row["identifier"],
        "changed": started.is_some(),
        "state": row["state"],
        "assignee": row["assignee"],
        "branch": branch,
        "url": row["url"],
        "brief": brief(&issue, &identifier, &branch, &url),
    }))
}

/// The first message for an agent that will work the issue.
fn brief(issue: &Issue, identifier: &str, branch: &str, url: &str) -> String {
    let description = php_trim(issue.description.as_deref().unwrap_or_default());
    format!(
        "# {identifier}: {}\n\n{}Branch: {branch}\nIssue: {url}",
        issue.title,
        if description.is_empty() {
            String::new()
        } else {
            format!("{description}\n\n")
        }
    )
}

/// The write of a start in one transaction: the issue locked, its branch stored while it has none,
/// and, for a startable issue (`started` is its team's first started state), the move, the caller as
/// assignee, the `started_at` stamp and the activity. Public so a test can make the activity fail
/// after the write and see everything undone.
pub async fn write_start(
    ws: &CurrentWorkspace,
    issue: &Issue,
    started: Option<&WorkflowState>,
    identifier: &str,
    user_id: u64,
) -> laravel::Result<Issue> {
    db::transaction(async |_| {
        let issue = ws.lock(issue).await?;
        // A stored branch is what GitHub links pull requests by; keep it.
        let branch = php_trim(issue.git_branch_name.as_deref().unwrap_or_default())
            .is_empty()
            .then(|| branch_name(None, &issue.title, identifier));
        let git_branch_name = match branch {
            Some(branch) => Sometimes::Present(Some(branch)),
            None => Sometimes::Missing,
        };

        let Some(state) = started else {
            if matches!(git_branch_name, Sometimes::Missing) {
                return Ok(issue);
            }
            let only_the_branch = Start {
                workflow_state_id: Sometimes::Missing,
                assignee_user_id: Sometimes::Missing,
                started_at: Sometimes::Missing,
                git_branch_name,
            };
            return ws.update(&issue, only_the_branch).await;
        };

        let snapshot = activity::snapshot(ws, &issue).await?;
        let started_at = match transitions::stamps(&state.kind, &issue).started_at {
            Some(at) => Sometimes::Present(Some(at)),
            None => Sometimes::Missing,
        };
        let updated = ws
            .update(
                &issue,
                Start {
                    workflow_state_id: Sometimes::Present(state.id),
                    assignee_user_id: Sometimes::Present(Some(user_id)),
                    started_at,
                    git_branch_name,
                },
            )
            .await?;
        activity::record(ws, &updated, &snapshot, Some(user_id)).await?;
        Ok(updated)
    })
    .await
}
