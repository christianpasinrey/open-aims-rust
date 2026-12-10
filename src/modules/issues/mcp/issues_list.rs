//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesList`.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_empty, php_int, php_is_numeric, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::{User, php_date};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::plans::mcp::plan_summary;
use crate::modules::plans::models::{ISSUE_PLANABLE, Plan};
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List issues in the active workspace with rich filtering. Returns at most `limit` items, \
     ordered by priority then last update. Use `team` to scope to a single team (e.g. \"LAM\"); omit for \
     all teams. Filter by `milestone` (name or id) to see what is left in one milestone of a project. Each \
     issue includes its `milestone` name (or null) and a `plan` summary (or null) so callers can tell at a \
     glance which issues have a plan attached.";

const RULES: Rules<'static> = &[
    ("team", "nullable|string|max:16"),
    (
        "state",
        "nullable|string|in:triage,backlog,unstarted,started,completed,canceled",
    ),
    ("assignee", "nullable|string"),
    ("priority", "nullable|integer|min:0|max:4"),
    ("labels", "nullable|array"),
    ("labels.*", "string"),
    ("project", "nullable|string"),
    ("milestone", "nullable|string|max:255"),
    ("cycle_number", "nullable|integer|min:1"),
    ("limit", "nullable|integer|min:1|max:200"),
];

/// Priority 1 (urgent) first and 0 (no priority) last: PHP's `CASE WHEN priority = 0 THEN 5 ELSE priority END`.
const PRIORITY_ORDER: [u8; 5] = [1, 2, 3, 4, 0];

pub struct IssuesList;

#[async_trait]
impl Tool for IssuesList {
    fn name(&self) -> &'static str {
        "issues-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "team": { "description": "Team key (e.g. \"LAM\"). Omit for all teams.", "type": "string" },
                "state": {
                    "description": "Lifecycle type: triage|backlog|unstarted|started|completed|canceled",
                    "type": "string",
                },
                "assignee": {
                    "description": "\"me\", \"unassigned\", a numeric user id, or an email.",
                    "type": "string",
                },
                "priority": { "description": "0=No priority, 1=Urgent, 2=High, 3=Medium, 4=Low", "type": "integer" },
                "labels": {
                    "description": "Label names; AND across labels.",
                    "items": { "type": "string" },
                    "type": "array",
                },
                "project": { "description": "Project slug.", "type": "string" },
                "milestone": {
                    "description": "Milestone name (case-insensitive) or numeric id. Milestone names only need \
                                    to be unique inside a project, so combine a name with `project`.",
                    "type": "string",
                },
                "cycle_number": { "description": "Cycle number.", "type": "integer" },
                "limit": { "description": "Max results, default 50.", "type": "integer" },
                "workspace_slug": { "description": "Optional workspace override.", "type": "string" },
            },
            "type": "object",
        })
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_list(ctx, &arguments).await)
    }
}

async fn issues_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    // PHP answers every resolution failure here with this fixed text, not with the resolver's
    // message as the other tools do ("PHP quirks carried over" in docs/framework-notes.md).
    let ws = match resolve_workspace(ctx, workspace_slug(arguments)?).await {
        Err(ToolError::Message(_)) => return Err(ToolError::message("No active workspace.")),
        resolved => resolved?,
    };
    validate(arguments, RULES).map_err(ToolError::Message)?;
    let filled = |key: &str| arguments.get(key).filter(|value| !php_empty(Some(value)));

    let mut issues = ws.query::<Issue>().filter(Issue::archived_at.is_null());

    if let Some(team) = filled("team") {
        let team = php_string(team);
        let Some(team_id) = ws
            .query::<Team>()
            .filter(Team::key.eq(team.to_ascii_uppercase()))
            .value(Team::id)
            .await?
        else {
            return Err(ToolError::message(format!("Team '{team}' not found.")));
        };
        issues = issues.filter(Issue::team_id.eq(team_id));
    }

    if let Some(state) = filled("state") {
        let states = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::kind.eq(php_string(state)))
            .select_column(WorkflowState::id);
        issues = issues.filter(Issue::workflow_state_id.is_in(states));
    }

    if let Some(assignee) = filled("assignee") {
        issues = match php_string(assignee).as_str() {
            "me" => issues.filter(Issue::assignee_user_id.eq(ctx.user.id)),
            "unassigned" => issues.filter(Issue::assignee_user_id.is_null()),
            // A negative id names nobody; ids start at 1.
            _ if php_is_numeric(assignee) => {
                issues.filter(Issue::assignee_user_id.eq(u64::try_from(php_int(assignee)).unwrap_or(0)))
            }
            email => issues.filter(
                Issue::assignee_user_id.is_in(User::query().filter(User::email.eq(email)).select_column(User::id)),
            ),
        };
    }

    if let Some(priority) = arguments.get("priority").filter(|priority| !priority.is_null()) {
        issues = issues.filter(Issue::priority.eq(u8::try_from(php_int(priority)).unwrap_or(u8::MAX)));
    }

    if let Some(labels) = filled("labels") {
        for name in values(labels) {
            let label_ids = ws
                .query::<Label>()
                .filter(Label::name.eq(php_string(name)))
                .select_column(Label::id);
            let labelled = ws
                .query::<IssueLabel>()
                .filter(IssueLabel::label_id.is_in(label_ids))
                .select_column(IssueLabel::issue_id);
            issues = issues.filter(Issue::id.is_in(labelled));
        }
    }

    if let Some(project) = filled("project") {
        let projects = ws
            .query::<Project>()
            .filter(Project::slug.eq(php_string(project)))
            .select_column(Project::id);
        issues = issues.filter(Issue::project_id.is_in(projects));
    }

    if let Some(milestone) = filled("milestone") {
        let milestone = php_string(milestone);
        let milestone = php_trim(&milestone);
        let matching = if !milestone.is_empty() && milestone.bytes().all(|byte| byte.is_ascii_digit()) {
            ProjectMilestone::id.eq(milestone.parse::<u64>().unwrap_or(u64::MAX))
        } else {
            ProjectMilestone::name.eq(milestone)
        };
        let milestones = ws
            .query::<ProjectMilestone>()
            .filter(matching)
            .select_column(ProjectMilestone::id);
        issues = issues.filter(Issue::project_milestone_id.is_in(milestones));
    }

    if let Some(cycle_number) = filled("cycle_number") {
        let cycles = ws
            .query::<Cycle>()
            .filter(Cycle::number.eq(u32::try_from(php_int(cycle_number)).unwrap_or(u32::MAX)))
            .select_column(Cycle::id);
        issues = issues.filter(Issue::cycle_id.is_in(cycles));
    }

    let limit = arguments
        .get("limit")
        .filter(|limit| !limit.is_null())
        .map_or(50, php_int);
    let issues = issues
        .in_order_of(Issue::priority, PRIORITY_ORDER)
        .order_by(Issue::updated_at.desc())
        .limit(u64::try_from(limit).unwrap_or(0))
        .get()
        .await?;

    let rows = present(&ws, &issues).await?;
    Ok(json!({ "count": issues.len(), "issues": rows }))
}

/// The items of a validated list (or the values of an object, which PHP iterates the same way).
fn values(list: &Value) -> Vec<&Value> {
    match list {
        Value::Array(items) => items.iter().collect(),
        Value::Object(fields) => fields.values().collect(),
        _ => Vec::new(),
    }
}

/// PHP eager-loads each issue's team, state, assignee, project, milestone, labels and current plan;
/// here each is one door query for the whole page.
async fn present(ws: &CurrentWorkspace, issues: &[Issue]) -> Result<Vec<Value>, ToolError> {
    let ids = |column: fn(&Issue) -> Option<u64>| issues.iter().filter_map(column).collect::<Vec<_>>();
    let issue_ids = ids(|issue| Some(issue.id));

    let teams = by_id(
        ws.query::<Team>()
            .filter(Team::id.is_in(ids(|issue| Some(issue.team_id))))
            .get()
            .await?,
        |team| team.id,
    );
    let states = by_id(
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(ids(|issue| Some(issue.workflow_state_id))))
            .get()
            .await?,
        |state| state.id,
    );
    let assignees = by_id(
        User::query()
            .filter(User::id.is_in(ids(|issue| issue.assignee_user_id)))
            .get()
            .await?,
        |user| user.id,
    );
    let projects = by_id(
        ws.query::<Project>()
            .filter(Project::id.is_in(ids(|issue| issue.project_id)))
            .get()
            .await?,
        |project| project.id,
    );
    let milestones = by_id(
        ws.query::<ProjectMilestone>()
            .filter(ProjectMilestone::id.is_in(ids(|issue| issue.project_milestone_id)))
            .get()
            .await?,
        |milestone| milestone.id,
    );
    let issue_labels = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.is_in(issue_ids.clone()))
        .order_by(IssueLabel::label_id)
        .get()
        .await?;
    let labels = by_id(
        ws.query::<Label>()
            .filter(Label::id.is_in(issue_labels.iter().map(|row| row.label_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |label| label.id,
    );
    let mut plans: HashMap<u64, Plan> = HashMap::new();
    for plan in ws
        .query::<Plan>()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.is_in(issue_ids) & Plan::is_current.eq(true))
        .order_by(Plan::id)
        .get()
        .await?
    {
        plans.entry(plan.planable_id).or_insert(plan);
    }

    issues
        .iter()
        .map(|issue| {
            let team = teams.get(&issue.team_id).ok_or_else(|| {
                ToolError::Failed(laravel::Error::msg(format!(
                    "issue {} has no team in this workspace",
                    issue.id
                )))
            })?;
            let state = states.get(&issue.workflow_state_id);
            let identifier = format!("{}-{}", team.key, issue.number);
            let issue_labels: Vec<&str> = issue_labels
                .iter()
                .filter(|row| row.issue_id == issue.id)
                .filter_map(|row| labels.get(&row.label_id))
                .map(|label| label.name.as_str())
                .collect();

            Ok(json!({
                "identifier": identifier,
                "title": issue.title,
                "state": state.map(|state| &state.name),
                "state_type": state.map(|state| &state.kind),
                "priority": priority_label(issue.priority),
                "assignee": issue.assignee_user_id.and_then(|id| assignees.get(&id)).map(|user| &user.name),
                "project": issue.project_id.and_then(|id| projects.get(&id)).map(|project| &project.name),
                "milestone": issue
                    .project_milestone_id
                    .and_then(|id| milestones.get(&id))
                    .map(|milestone| &milestone.name),
                "labels": issue_labels,
                "updated_at": issue.updated_at.as_ref().map(php_date::iso8601),
                "plan": plan_summary(plans.get(&issue.id)),
                "url": format!("/issues/{identifier}"),
            }))
        })
        .collect()
}

fn by_id<T>(rows: Vec<T>, id: impl Fn(&T) -> u64) -> HashMap<u64, T> {
    rows.into_iter().map(|row| (id(&row), row)).collect()
}

/// PHP's `IssuePriority::label()`.
fn priority_label(priority: u8) -> Option<&'static str> {
    Some(match priority {
        0 => "No priority",
        1 => "Urgent",
        2 => "High",
        3 => "Medium",
        4 => "Low",
        _ => return None,
    })
}
