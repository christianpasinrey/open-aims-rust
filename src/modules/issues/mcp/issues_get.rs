//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesGet`.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::board::{by_id, member_users, priority_label};
use super::graph::issue_graph;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::identifier;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::plans::models::{ISSUE_PLANABLE, Plan};
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Fetch the full detail for a single issue: description (markdown), \
     state, priority, assignee, creator, project, milestone (the project milestone it belongs \
     to, or null), cycle, labels, comments, parent and sub-issues. Use the LAM-N identifier. \
     Also returns the issue RELATION GRAPH as four separate lists — `blocks` (issues this one \
     blocks), `blocked_by` (issues blocking this one), `related`, and `duplicate_of` — each \
     entry being {identifier, title, state}. Use those to reason about dependency order before \
     scheduling work; edit them with the `issues-link` tool. Hierarchy is separate: see `parent` \
     / `children`. Also returns the latest plan attached to the issue — `plan` (summary) and \
     `plan_full_content` (full markdown/HTML body) so future Claude sessions can read the plan \
     without scanning the codebase.";

const RULES: Rules = &[("identifier", r"required|string|regex:/^[A-Za-z]+-\d+$/")];

/// Descriptions longer than this many characters are cut and marked.
const DESCRIPTION_MAX_CHARS: usize = 4000;

/// A plan body longer than this many bytes is not inlined (`plan_full_content` is null).
const PLAN_INLINE_MAX_BYTES: usize = 200 * 1024;

pub struct IssuesGet;

#[async_trait]
impl Tool for IssuesGet {
    fn name(&self) -> &'static str {
        "issues-get"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": { "description": "Issue identifier (e.g. \"LAM-275\").", "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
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
        ToolError::output(issues_get(ctx, &arguments).await)
    }
}

async fn issues_get(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesGet, arguments)?;
    let typed = args.get("identifier").map(php_string).unwrap_or_default();
    let (key, number) =
        identifier::parse(&typed).ok_or_else(|| ToolError::failed("a validated identifier does not parse"))?;

    let Some(team) = ws.query::<Team>().filter(Team::key.eq(&key)).first().await? else {
        return Err(ToolError::message(format!("Team '{key}' not found.")));
    };
    let Some(issue) = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?
    else {
        return Err(ToolError::message(format!("Issue {typed} not found.")));
    };

    let state = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(issue.workflow_state_id))
        .first()
        .await?;
    let project = match issue.project_id {
        Some(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
        None => None,
    };
    let milestone = match issue.project_milestone_id {
        Some(id) => {
            ws.query::<ProjectMilestone>()
                .filter(ProjectMilestone::id.eq(id))
                .first()
                .await?
        }
        None => None,
    };
    let cycle = match issue.cycle_id {
        Some(id) => ws.query::<Cycle>().filter(Cycle::id.eq(id)).first().await?,
        None => None,
    };
    let label_names = labels_of(&ws, &issue).await?;

    let parent = match issue.parent_issue_id {
        Some(id) => ws.query::<Issue>().filter(Issue::id.eq(id)).first().await?,
        None => None,
    };
    let parent_team = match &parent {
        Some(parent) => ws.query::<Team>().filter(Team::id.eq(parent.team_id)).first().await?,
        None => None,
    };
    let children = ws
        .query::<Issue>()
        .filter(Issue::parent_issue_id.eq(issue.id))
        .order_by(Issue::id)
        .get()
        .await?;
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
    let people = member_users(
        &ws,
        [issue.assignee_user_id, Some(issue.creator_user_id)]
            .into_iter()
            .flatten()
            .chain(comments.iter().map(|comment| comment.user_id))
            .collect(),
    )
    .await?;
    let person = |id: Option<u64>| {
        id.and_then(|id| people.get(&id))
            .map(|user| json!({ "id": user.id, "name": user.name, "email": user.email }))
    };

    let (description, truncated) = match issue.description.as_deref() {
        Some(text) if text.chars().count() > DESCRIPTION_MAX_CHARS => {
            let cut: String = text.chars().take(DESCRIPTION_MAX_CHARS).collect();
            (Some(format!("{cut}\n\n…(truncated)")), true)
        }
        other => (other.map(str::to_owned), false),
    };

    let plan = ws
        .query::<Plan>()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(issue.id) & Plan::is_current.eq(true))
        .order_by(Plan::id.desc())
        .first()
        .await?;
    let plan_full_content = plan
        .as_ref()
        .filter(|plan| plan.content.len() <= PLAN_INLINE_MAX_BYTES)
        .map(|plan| &plan.content);

    let graph = issue_graph(&ws, &issue).await?;
    let identifier = format!("{}-{}", team.key, issue.number);
    let iso = |date: &Option<laravel::time::Timestamp>| date.as_ref().map(php_date::iso8601);

    Ok(json!({
        "identifier": identifier,
        "title": issue.title,
        "description": description,
        "description_truncated": truncated,
        "state": state.as_ref().map(|state| &state.name),
        "state_type": state.as_ref().map(|state| &state.kind),
        "priority": priority_label(issue.priority),
        "priority_value": issue.priority,
        "estimate": issue.estimate.map(php_number),
        "due_date": issue.due_date.as_ref().map(|day| day.strftime("%Y-%m-%d").to_string()),
        "started_at": iso(&issue.started_at),
        "completed_at": iso(&issue.completed_at),
        "canceled_at": iso(&issue.canceled_at),
        "assignee": person(issue.assignee_user_id),
        "creator": person(Some(issue.creator_user_id)),
        "project": project.as_ref().map(|project| json!({ "name": project.name, "slug": project.slug })),
        "milestone": milestone.as_ref().map(|milestone| json!({
            "id": milestone.id,
            "name": milestone.name,
            "target_date": milestone.target_date.as_ref().map(|day| day.strftime("%Y-%m-%d").to_string()),
        })),
        "cycle": cycle.as_ref().map(|cycle| json!({ "number": cycle.number, "name": cycle.name })),
        "labels": label_names,
        "parent": parent.as_ref().map(|parent| {
            let key = parent_team.as_ref().map_or(&team.key, |team| &team.key);
            format!("{key}-{}", parent.number)
        }),
        // The caller's team key, not each child's own: PHP builds them with `$team->key`.
        "children": children.iter().map(|child| json!({
            "identifier": format!("{}-{}", team.key, child.number),
            "title": child.title,
            "state": child_states.get(&child.workflow_state_id).map(|state| &state.name),
        })).collect::<Vec<_>>(),
        "blocks": graph.blocks,
        "blocked_by": graph.blocked_by,
        "related": graph.related,
        "duplicate_of": graph.duplicate_of,
        "git_branch_name": issue.git_branch_name,
        "comments": comments.iter().map(|comment| json!({
            "user": people.get(&comment.user_id).map(|user| &user.name),
            "body": comment.body,
            "created_at": iso(&comment.created_at),
        })).collect::<Vec<_>>(),
        "created_at": iso(&issue.created_at),
        "updated_at": iso(&issue.updated_at),
        "plan": plan_summary(plan.as_ref()),
        "plan_full_content": plan_full_content,
        "url": format!("/issues/{identifier}"),
    }))
}

/// A float the way PHP's `json_encode` writes it without `JSON_PRESERVE_ZERO_FRACTION`: `3.0` is `3`.
fn php_number(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

/// The names of the issue's labels, in label id order (PHP's `belongsToMany` load has no `ORDER BY`).
async fn labels_of(ws: &crate::core::workspace::CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<String>> {
    let rows = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .order_by(IssueLabel::label_id)
        .get()
        .await?;
    let labels = by_id(
        ws.query::<Label>()
            .filter(Label::id.is_in(rows.iter().map(|row| row.label_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |label| label.id,
    );
    Ok(rows
        .iter()
        .filter_map(|row| labels.get(&row.label_id))
        .map(|label| label.name.clone())
        .collect())
}
