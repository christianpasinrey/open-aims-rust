//! PHP: `App\Modules\Issues\Mcp\Tools\BoardIssue`.

use async_trait::async_trait;
use serde_json::{Map, Value, json};

use super::board::{Board, branch_name, by_id, state_row};
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::refs::find_issue_by_identifier;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "One issue for a client that renders an interface: the `board-issues` \
     row plus the markdown description, comments (oldest first), parent, sub-issues, the \
     workflow states of its team (to offer a status change), the branch to work on, and the \
     workspace slug. Agents that need the plan, relations or graph should use `issues-get`.";

const RULES: Rules = &[("identifier", r"required|string|regex:/^[A-Za-z]+-\d+$/")];

pub struct BoardIssue;

#[async_trait]
impl Tool for BoardIssue {
    fn name(&self) -> &'static str {
        "board-issue"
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
        ToolError::output(board_issue(ctx, &arguments).await)
    }
}

async fn board_issue(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&BoardIssue, arguments)?;
    let typed = args.get("identifier").map(php_string).unwrap_or_default();

    let issue = match find_issue_by_identifier(&ws, &typed).await? {
        Ok(issue) => issue,
        Err(message) => return Err(ToolError::message(message)),
    };

    let parent = match issue.parent_issue_id {
        Some(id) => ws.query::<Issue>().filter(Issue::id.eq(id)).first().await?,
        None => None,
    };
    let children = ws
        .query::<Issue>()
        .filter(Issue::parent_issue_id.eq(issue.id) & Issue::archived_at.is_null())
        .order_by(Issue::number)
        .get()
        .await?;
    let teams = by_id(
        ws.query::<Team>()
            .filter(
                Team::id.is_in(
                    parent
                        .iter()
                        .map(|parent| parent.team_id)
                        .chain(children.iter().map(|child| child.team_id))
                        .collect::<Vec<_>>(),
                ),
            )
            .get()
            .await?,
        |team| team.id,
    );
    let child_states = by_id(
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(children.iter().map(|child| child.workflow_state_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |state| state.id,
    );
    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.eq(issue.id))
        .order_by(Comment::created_at)
        .order_by(Comment::id)
        .get()
        .await?;
    let authors = member_users(&ws, comments.iter().map(|comment| comment.user_id)).await?;
    let states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(issue.team_id))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .get()
        .await?;

    let board = Board::load(&ws, std::slice::from_ref(&issue)).await?;
    // PHP's `issueIdentifier`: the issue's own team's key, empty when the team is not readable.
    let identifier_of = |other: &Issue| {
        let key = teams.get(&other.team_id).map_or("", |team| team.key.as_str());
        format!("{key}-{}", other.number)
    };

    let Value::Object(mut answer) = board.row(&issue) else {
        return Err(ToolError::failed("a board row is an object"));
    };
    let extra: Map<String, Value> = [
        ("description", json!(issue.description)),
        ("created_at", json!(issue.created_at.as_ref().map(php_date::iso8601))),
        (
            "comments",
            json!(
                comments
                    .iter()
                    .map(|comment| json!({
                        "id": comment.id,
                        "author": authors
                            .get(&comment.user_id)
                            .map(|user| json!({ "id": user.id, "name": user.name })),
                        "body": comment.body,
                        "created_at": comment.created_at.as_ref().map(php_date::iso8601),
                    }))
                    .collect::<Vec<_>>()
            ),
        ),
        (
            "parent",
            json!(
                parent
                    .as_ref()
                    .map(|parent| json!({ "identifier": identifier_of(parent), "title": parent.title }))
            ),
        ),
        (
            "children",
            json!(
                children
                    .iter()
                    .map(|child| json!({
                        "identifier": identifier_of(child),
                        "title": child.title,
                        "state": child_states.get(&child.workflow_state_id).map(|state| json!({
                            "id": state.id,
                            "name": state.name,
                            "type": state.kind,
                            "color": state.color,
                        })),
                    }))
                    .collect::<Vec<_>>()
            ),
        ),
        ("states", json!(states.iter().map(state_row).collect::<Vec<_>>())),
        (
            "branch",
            json!(branch_name(
                issue.git_branch_name.as_deref(),
                &issue.title,
                &board.identifier(&issue)
            )),
        ),
        ("workspace_slug", json!(ws.workspace().slug)),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value))
    .collect();
    answer.extend(extra);

    Ok(Value::Object(answer))
}
