//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesCreate`, with the parts of `ResolvesIssueRefs`,
//! `ResolvesWorkspace::resolveWorkspaceMember`, `AttachesPlan::attachPlan` and
//! `IssueActivityRecorder::created` it uses.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use async_trait::async_trait;
use laravel::db;
use laravel::model::Fill;
use laravel::time::Timestamp;
use regex::Regex;
use serde_json::{Value, json};

use crate::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use crate::mcp::validation::{Rules, php_bool, php_float, php_int, php_is_numeric, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::{Issue, IssueActivity};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::plans::models::{ISSUE_PLANABLE, Plan};
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::models::WorkspaceMember;

const DESCRIPTION: &str = "Create a new issue in a team. Auto-numbers within the team. The creator is the \
     authenticated user. Optional fields: description (markdown), priority (0..4), state name, assignee \
     (\"me\"|user_id|email — must be a member of the workspace), project_slug, cycle_number, labels \
     (string[]), estimate (story points), parent (issue identifier, to break an epic into stories in one \
     call). SCRUM GATE: `acceptance_criteria` (Gherkin lines) is REQUIRED unless skip_scrum=true; the lines \
     are appended to the description under a \"## Acceptance criteria\" heading. Always attach a plan unless \
     skip_plan is true. Plans live with the issue, not in the codebase. Pass `plan_content` (markdown or \
     HTML body) and `plan_format` (\"md\" or \"html\"). The plan is stored with the issue and rendered inline \
     on the issue page; future MCP read calls (issues.get) return the full plan body so later sessions can \
     pick up the work without scanning the repo. Plans render in an isolated sandboxed iframe (scripts run \
     but cannot access the AIMS session/API). DIAGRAMS REQUIRE plan_format=\"html\": Mermaid and Chart.js \
     only render for HTML plans. A markdown plan silently renders NO diagrams even if plan_libs is set, so \
     pass plan_format=\"html\" + plan_libs (e.g. [\"mermaid\"]) whenever the plan contains a diagram or \
     chart; you may also load your own external CDNs inside the HTML if needed. Label names that do not \
     exist in the team are NOT created — the response reports them in `labels_unknown` (use \
     `labels-ensure` to create them first). Returns `labels_applied` and `labels_unknown`.";

const GHERKIN_EXAMPLE: &str =
    "Given a logged-in reviewer, When they open a closed issue, Then the reopen button is visible.";

/// Gherkin keywords in order; Spanish is accepted alongside English (PHP's `GHERKIN_PATTERN`, `/iu`).
static GHERKIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:given|dado)\b.*\b(?:when|cuando)\b.*\b(?:then|entonces)\b").expect("a valid pattern")
});

/// An issue identifier, `TEAMKEY-N` (no `u` flag in PHP, so ASCII digits).
static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z]+)-([0-9]+)$").expect("a valid pattern"));

const RULES: Rules = &[
    ("team_key", "required|string|max:16"),
    ("title", "required|string|max:500"),
    ("description", "nullable|string"),
    ("priority", "nullable|integer|min:0|max:4"),
    ("state", "nullable|string|max:64"),
    ("assignee", "nullable|string|max:255"),
    ("project_slug", "nullable|string|max:200"),
    ("milestone", "nullable|string|max:255"),
    ("cycle_number", "nullable|integer|min:1"),
    ("estimate", "nullable|numeric|min:0"),
    ("parent", r"nullable|string|regex:/^[A-Za-z]+-\d+$/"),
    ("labels", "nullable|array"),
    ("labels.*", "string|max:64"),
    ("acceptance_criteria", "nullable|array"),
    ("acceptance_criteria.*", "string|max:1000"),
    ("skip_scrum", "nullable|boolean"),
    ("plan_content", "nullable|string"),
    ("plan_format", "nullable|string|in:md,html"),
    ("plan_libs", "nullable|array|prohibited_unless:plan_format,html"),
    ("plan_libs.*", "string|in:mermaid,chart"),
    ("skip_plan", "nullable|boolean"),
];

pub struct IssuesCreate;

#[async_trait]
impl Tool for IssuesCreate {
    fn name(&self) -> &'static str {
        "issues-create"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        let strings = json!({ "type": "string" });
        json!({
            "properties": {
                "team_key": { "description": "Team key (e.g. \"LAM\").", "type": "string" },
                "title": { "description": "Issue title.", "type": "string" },
                "description": {
                    "description": "Markdown description. Acceptance criteria are appended to it automatically.",
                    "type": "string",
                },
                "priority": { "description": "0=No priority, 1=Urgent, 2=High, 3=Medium, 4=Low.", "type": "integer" },
                "state": {
                    "description": "State name (e.g. \"Todo\", \"In Progress\"). Defaults to first state.",
                    "type": "string",
                },
                "assignee": {
                    "description": "\"me\", numeric user id, or email. Must be a member of the target workspace.",
                    "type": "string",
                },
                "project_slug": { "description": "Project slug from projects.list.", "type": "string" },
                "milestone": {
                    "description": "Milestone of that project, by name (case-insensitive) or numeric id — see \
                                    `milestones` in projects-get. Requires project_slug.",
                    "type": "string",
                },
                "cycle_number": { "description": "Cycle number for this team.", "type": "integer" },
                "estimate": {
                    "description": "Story points for Scrum planning (e.g. 1, 2, 3, 5, 8).",
                    "type": "number",
                },
                "parent": {
                    "description": "Parent issue identifier (e.g. \"LAM-275\") to create this issue as a \
                                    sub-issue / story of an epic. Must live in the same workspace.",
                    "type": "string",
                },
                "labels": {
                    "description": "Label names. They must already exist in the team — unknown names are \
                                    reported back in `labels_unknown` and are NOT created. Use `labels-ensure` \
                                    to create them first.",
                    "items": strings,
                    "type": "array",
                },
                "acceptance_criteria": {
                    "description": format!(
                        "Gherkin lines, one per criterion: \"Given <context>, When <action>, Then <outcome>\". \
                         Spanish \"Dado … Cuando … Entonces …\" is accepted too. Example: \"{GHERKIN_EXAMPLE}\" \
                         REQUIRED unless skip_scrum=true. Rendered into the description under \
                         \"## Acceptance criteria\"."
                    ),
                    "items": strings,
                    "type": "array",
                },
                "skip_scrum": {
                    "description": "Set true to bypass the acceptance_criteria requirement (default false).",
                    "type": "boolean",
                },
                "plan_content": {
                    "description": "Full plan body. Markdown or HTML depending on plan_format. Required unless \
                                    skip_plan=true.",
                    "type": "string",
                },
                "plan_format": {
                    "description": "\"md\" (default) or \"html\". Required if plan_content is set. Use \"html\" \
                                    for ANY plan containing diagrams or charts — plan_libs is ignored for \"md\".",
                    "type": "string",
                },
                "plan_libs": {
                    "description": "Local libraries to inject into the rendered plan iframe (no CDN needed): \
                                    \"mermaid\" (diagrams: graph/sequence/gantt — write <pre \
                                    class=\"mermaid\">...</pre>), \"chart\" (Chart.js — write a <canvas id=\"...\"> \
                                    and a small init script). REQUIRES plan_format=\"html\". With \
                                    plan_format=\"md\" the renderer skips the iframe entirely and NO diagram is \
                                    drawn.",
                    "items": strings,
                    "type": "array",
                },
                "skip_plan": {
                    "description": "Set true to bypass the plan requirement (default false).",
                    "type": "boolean",
                },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["team_key", "title"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_create(ctx, &arguments).await)
    }
}

#[derive(Fill)]
#[fills(Issue)]
struct NewIssue {
    team_id: u64,
    number: u64,
    title: String,
    description: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    assignee_user_id: Option<u64>,
    creator_user_id: u64,
    project_id: Option<u64>,
    project_milestone_id: Option<u64>,
    cycle_id: Option<u64>,
    parent_issue_id: Option<u64>,
    estimate: Option<f64>,
}

/// PHP's `labels()->sync()` on a pivot relation without `withTimestamps()`: no timestamps.
#[derive(Fill)]
#[fills(IssueLabel)]
struct NewIssueLabel {
    issue_id: u64,
    label_id: u64,
    created_at: Option<Timestamp>,
    updated_at: Option<Timestamp>,
}

#[derive(Fill)]
#[fills(IssueActivity)]
struct NewIssueActivity {
    issue_id: u64,
    actor_user_id: Option<u64>,
    kind: String,
    occurred_at: Timestamp,
}

#[derive(Fill)]
#[fills(Plan)]
struct NewPlan {
    planable_type: String,
    planable_id: u64,
    format: String,
    content: String,
    libs: Option<Value>,
    version: u32,
    is_current: bool,
    created_by_user_id: Option<u64>,
}

async fn issues_create(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesCreate, arguments)?;

    let skip_plan = args.get("skip_plan").is_some_and(php_bool);
    let plan_content = args.get("plan_content").and_then(Value::as_str);
    let plan_format = args.get("plan_format").map_or_else(|| "md".to_owned(), php_string);
    let plan_libs = args.get("plan_libs").map(|_| {
        let mut unique: Vec<String> = Vec::new();
        for lib in args.items("plan_libs").into_iter().map(php_string) {
            if !unique.contains(&lib) {
                unique.push(lib);
            }
        }
        unique
    });
    if !skip_plan && plan_content.is_none_or(str::is_empty) {
        return Err(ToolError::message(
            "Plan is required. Pass plan_content (markdown or HTML) or skip_plan=true.",
        ));
    }

    let skip_scrum = args.get("skip_scrum").is_some_and(php_bool);
    let criteria: Vec<String> = args
        .items("acceptance_criteria")
        .into_iter()
        .map(|line| php_trim(&php_string(line)).to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    if !skip_scrum && criteria.is_empty() {
        return Err(ToolError::message(format!(
            "acceptance_criteria is required. Every issue must state how it will be verified, as one or more \
             Gherkin lines. Example: \"{GHERKIN_EXAMPLE}\" Pass skip_scrum=true only for throwaway or purely \
             administrative issues."
        )));
    }
    if let Some(line) = criteria.iter().find(|line| !GHERKIN.is_match(line)) {
        return Err(ToolError::message(format!(
            "Each acceptance_criteria entry must be a Gherkin line containing Given, When and Then in that \
             order (Spanish \"Dado / Cuando / Entonces\" is accepted too). Offending line: \"{line}\". \
             Example: \"{GHERKIN_EXAMPLE}\""
        )));
    }

    let team_key = args.get("team_key").map(php_string).unwrap_or_default();
    let Some(team) = ws
        .query::<Team>()
        .filter(Team::key.eq(team_key.to_ascii_uppercase()))
        .first()
        .await?
    else {
        return Err(ToolError::message(format!("Team '{team_key}' not found.")));
    };

    let state = args.filled("state").map(php_string);
    let states = ws.query::<WorkflowState>().filter(WorkflowState::team_id.eq(team.id));
    let state_id = match &state {
        Some(name) => states.filter(WorkflowState::name.eq(name)).order_by(WorkflowState::id),
        None => states.order_by(WorkflowState::position),
    }
    .value(WorkflowState::id)
    .await?;
    let Some(state_id) = state_id else {
        // PHP reads `$data['state']` here, a warning (so a failure) when the field is absent.
        let state = args
            .present("state")
            .ok_or_else(|| ToolError::failed(format!("team {} has no workflow state", team.key)))?;
        return Err(ToolError::message(format!(
            "State '{}' not found in team {}.",
            php_string(state),
            team.key
        )));
    };

    let assignee = args.get("assignee").map(php_string);
    let assignee_id = match workspace_member(&ws, assignee.as_deref(), ctx.user.id).await? {
        Ok(assignee_id) => assignee_id,
        Err(()) => {
            return Err(ToolError::message(format!(
                "Assignee '{}' is not a member of workspace '{}'. Only workspace members can be assigned.",
                assignee.unwrap_or_default(),
                ws.workspace().slug
            )));
        }
    };

    let parent = args.filled("parent").map(php_string);
    let parent_id = match &parent {
        Some(identifier) => Some(
            find_issue_by_identifier(&ws, identifier)
                .await?
                .map_err(|error| ToolError::message(format!("Parent issue: {error}")))?
                .id,
        ),
        None => None,
    };

    let project_id = match args.filled("project_slug") {
        Some(slug) => {
            ws.query::<Project>()
                .filter(Project::slug.eq(php_string(slug)))
                .value(Project::id)
                .await?
        }
        None => None,
    };

    let milestone_id = match args.filled("milestone") {
        Some(milestone) => Some(
            project_milestone(&ws, project_id, &php_string(milestone))
                .await?
                .map_err(ToolError::Message)?,
        ),
        None => None,
    };

    let cycle_id = match args.filled("cycle_number") {
        Some(number) => {
            ws.query::<Cycle>()
                .filter(
                    Cycle::team_id.eq(team.id) & Cycle::number.eq(u32::try_from(php_int(number)).unwrap_or(u32::MAX)),
                )
                .value(Cycle::id)
                .await?
        }
        None => None,
    };

    let labels = match args.filled("labels") {
        Some(_) => team_labels(&ws, team.id, &args.items("labels")).await?,
        None => TeamLabels::default(),
    };

    // PHP casts the priority to its enum (`IssuePriority::from`) and writes the estimate to a
    // `double` column: a blank string passes validation (blank values skip the rules) and then
    // throws in both.
    let blank = |field: &str| matches!(args.get(field), Some(Value::String(text)) if php_trim(text).is_empty());
    for field in ["priority", "estimate"] {
        if blank(field) {
            return Err(ToolError::failed(format!("blank {field}")));
        }
    }

    let mut draft = NewIssue {
        team_id: team.id,
        number: 0,
        title: args.get("title").map(php_string).unwrap_or_default(),
        description: compose_description(args.get("description").map(php_string), &criteria),
        workflow_state_id: state_id,
        priority: args
            .get("priority")
            .map_or(0, |priority| u8::try_from(php_int(priority)).unwrap_or(0)),
        assignee_user_id: assignee_id,
        creator_user_id: ctx.user.id,
        project_id,
        project_milestone_id: milestone_id,
        cycle_id,
        parent_issue_id: parent_id,
        estimate: args.get("estimate").map(php_float),
    };
    let plan = plan_content
        .filter(|content| !content.is_empty())
        .map(|content| NewPlan {
            planable_type: ISSUE_PLANABLE.to_owned(),
            planable_id: 0,
            format: if plan_format == "html" { "html" } else { "md" }.to_owned(),
            content: content.to_owned(),
            libs: plan_libs.filter(|libs| !libs.is_empty()).map(|libs| json!(libs)),
            version: 1,
            is_current: true,
            created_by_user_id: Some(ctx.user.id),
        });

    // Everything the call writes, in PHP's order, in one transaction: the team's counter (its row
    // stays locked until commit), the issue, its labels, its `created` activity and its plan. A
    // failure anywhere leaves none of them, the counter included. (PHP commits the counter and the
    // issue first and writes the rest after.)
    let (issue, plan) = db::transaction(async |_| {
        draft.number = ws.increment(&team, Team::issue_counter).await?;
        write_issue(&ws, draft, &labels.ids, plan).await
    })
    .await?;

    Ok(json!({
        "identifier": format!("{}-{}", team.key, issue.number),
        "title": issue.title,
        "estimate": issue.estimate,
        "parent": parent_id.and(parent.as_deref()).map(|parent| php_trim(parent).to_ascii_uppercase()),
        "acceptance_criteria": criteria,
        "labels_applied": labels.applied,
        "labels_unknown": labels.unknown,
        "url": format!("/issues/{}-{}", team.key, issue.number),
        "plan": plan_summary(plan.as_ref()),
    }))
}

/// The issue with its labels, `created` activity (PHP's `IssueActivityRecorder::created`) and plan
/// (`AttachesPlan::attachPlan`). Runs inside the caller's numbering transaction.
async fn write_issue(
    ws: &CurrentWorkspace,
    draft: NewIssue,
    label_ids: &[u64],
    plan: Option<NewPlan>,
) -> laravel::Result<(Issue, Option<Plan>)> {
    let actor = Some(draft.creator_user_id);
    let issue = ws.create(draft).await?;

    for &label_id in label_ids {
        ws.create(NewIssueLabel {
            issue_id: issue.id,
            label_id,
            created_at: None,
            updated_at: None,
        })
        .await?;
    }

    ws.create(NewIssueActivity {
        issue_id: issue.id,
        actor_user_id: actor,
        kind: "created".to_owned(),
        occurred_at: laravel::now().into(),
    })
    .await?;

    let plan = match plan {
        Some(mut plan) => {
            // A plan's parent is polymorphic, so the door cannot check it on insert: read it
            // through the door first. A new issue has no earlier plan, so this is version 1.
            if !ws.query::<Issue>().filter(Issue::id.eq(issue.id)).exists().await? {
                return Err(WorkspaceViolation::OutsideWorkspace.into());
            }
            plan.planable_id = issue.id;
            Some(ws.create(plan).await?)
        }
        None => None,
    };

    Ok((issue, plan))
}

/// Acceptance criteria have no column of their own: they go into the description under a heading.
fn compose_description(description: Option<String>, criteria: &[String]) -> Option<String> {
    let body = description.as_deref().map(php_trim).unwrap_or_default();
    if criteria.is_empty() {
        return (!body.is_empty()).then(|| body.to_owned());
    }

    let lines: Vec<String> = criteria.iter().map(|line| format!("- {line}")).collect();
    let section = format!("## Acceptance criteria\n\n{}", lines.join("\n"));
    Some(if body.is_empty() {
        section
    } else {
        format!("{body}\n\n{section}")
    })
}

/// PHP's `resolveWorkspaceMember`: `"me"`, a numeric id or an email, restricted to members of the
/// workspace. `Ok(None)` without a reference, `Err(())` for anyone who is not a member.
async fn workspace_member(
    ws: &CurrentWorkspace,
    reference: Option<&str>,
    current_user_id: u64,
) -> laravel::Result<Result<Option<u64>, ()>> {
    let Some(reference) = reference.map(php_trim).filter(|reference| !reference.is_empty()) else {
        return Ok(Ok(None));
    };
    let candidate = if reference == "me" {
        i64::try_from(current_user_id).unwrap_or(0)
    } else if php_is_numeric(&json!(reference)) {
        php_int(&json!(reference))
    } else {
        User::query()
            .filter(User::email.eq(reference))
            .value(User::id)
            .await?
            .map_or(0, |id| i64::try_from(id).unwrap_or(0))
    };
    let Ok(candidate) = u64::try_from(candidate) else {
        return Ok(Err(()));
    };
    if candidate == 0 {
        return Ok(Err(()));
    }

    let is_member = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(candidate))
        .exists()
        .await?;
    Ok(if is_member { Ok(Some(candidate)) } else { Err(()) })
}

/// PHP's `findIssueByIdentifier`: a `TEAMKEY-N` issue of this workspace, or why there is none.
async fn find_issue_by_identifier(ws: &CurrentWorkspace, identifier: &str) -> laravel::Result<Result<Issue, String>> {
    let identifier = php_trim(identifier);
    let Some(parts) = IDENTIFIER.captures(identifier) else {
        return Ok(Err(format!(
            "Invalid issue identifier '{identifier}'. Expected TEAMKEY-N (e.g. \"LAM-275\")."
        )));
    };
    let key = parts[1].to_ascii_uppercase();
    let digits = &parts[2];

    let Some(team) = ws.query::<Team>().filter(Team::key.eq(&key)).first().await? else {
        return Ok(Err(format!(
            "Team '{key}' not found in workspace '{}'.",
            ws.workspace().slug
        )));
    };
    let number = digits.parse::<u64>().unwrap_or(u64::MAX);
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;

    Ok(issue.ok_or_else(|| format!("{key}-{digits} not found.")))
}

/// PHP's `resolveProjectMilestone`: a milestone of one project, by id or case-insensitive name.
async fn project_milestone(
    ws: &CurrentWorkspace,
    project_id: Option<u64>,
    reference: &str,
) -> laravel::Result<Result<u64, String>> {
    let reference = php_trim(reference);
    let Some(project_id) = project_id else {
        return Ok(Err(
            "The issue has no project, so it cannot join a milestone. Pass project_slug in the \
                       same call or set the project first."
                .to_owned(),
        ));
    };

    let project_name = ws
        .query::<Project>()
        .filter(Project::id.eq(project_id))
        .value(Project::name)
        .await?
        .unwrap_or_else(|| project_id.to_string());
    let milestones = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project_id))
        .order_by(ProjectMilestone::sort_order)
        .order_by(ProjectMilestone::id)
        .get()
        .await?;

    if !reference.is_empty()
        && reference.bytes().all(|byte| byte.is_ascii_digit())
        && let Some(milestone) = milestones
            .iter()
            .find(|milestone| reference.parse() == Ok(milestone.id))
    {
        return Ok(Ok(milestone.id));
    }

    let describe = |milestone: &ProjectMilestone| format!("{} (id {})", milestone.name, milestone.id);
    let wanted = reference.to_lowercase();
    let matches: Vec<&ProjectMilestone> = milestones
        .iter()
        .filter(|milestone| milestone.name.to_lowercase() == wanted)
        .collect();

    Ok(match matches.as_slice() {
        [milestone] => Ok(milestone.id),
        [] => {
            let available: Vec<String> = milestones.iter().map(describe).collect();
            let available = if available.is_empty() {
                "none yet — create one with projects-add-milestone".to_owned()
            } else {
                available.join(", ")
            };
            Err(format!(
                "Milestone '{reference}' not found in project '{project_name}'. Available: {available}."
            ))
        }
        several => Err(format!(
            "Milestone name '{reference}' is ambiguous in project '{project_name}'. Pass its id instead: {}.",
            several
                .iter()
                .map(|milestone| describe(milestone))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    })
}

#[derive(Default)]
struct TeamLabels {
    ids: Vec<u64>,
    applied: Vec<String>,
    unknown: Vec<String>,
}

/// PHP's `resolveTeamLabels`: the team's labels named in `names` (case-insensitive), and the names
/// that matched none. Unknown labels are reported, never created.
async fn team_labels(ws: &CurrentWorkspace, team_id: u64, names: &[&Value]) -> laravel::Result<TeamLabels> {
    let team_labels = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team_id))
        .order_by(Label::id)
        .get()
        .await?;
    // A later label with the same lower-cased name wins, as in PHP's keyed array.
    let by_name: HashMap<String, &Label> = team_labels
        .iter()
        .map(|label| (label.name.to_lowercase(), label))
        .collect();

    // The list has no size limit in PHP: sets keep the deduplication linear.
    let mut labels = TeamLabels::default();
    let (mut applied, mut unknown) = (HashSet::new(), HashSet::new());
    for name in names.iter().map(|name| php_string(name)) {
        let name = php_trim(&name);
        if name.is_empty() {
            continue;
        }
        match by_name.get(&name.to_lowercase()) {
            Some(label) if applied.insert(label.id) => {
                labels.ids.push(label.id);
                labels.applied.push(label.name.clone());
            }
            Some(_) => {}
            None if unknown.insert(name.to_owned()) => labels.unknown.push(name.to_owned()),
            None => {}
        }
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::GHERKIN;

    #[test]
    fn gherkin_needs_the_three_keywords_in_order() {
        assert!(GHERKIN.is_match("Given a reviewer, When they open it, Then they see it."));
        assert!(GHERKIN.is_match("dado un revisor, cuando abre, entonces ve."));
        assert!(!GHERKIN.is_match("Then a, When b, Given c."));
        assert!(!GHERKIN.is_match("Dada una revisora, Cuando abre, Entonces ve."));
        assert!(!GHERKIN.is_match("Givenness, Whenever, Thence."));
    }

    /// PHP's PCRE pattern backtracks on its greedy `.*`; the `regex` crate matches in linear time.
    #[test]
    fn gherkin_is_linear_on_adversarial_lines() {
        let line = format!("Given {}", "when given ".repeat(100_000));

        let started = Instant::now();
        assert!(!GHERKIN.is_match(&line));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "took {:?}",
            started.elapsed()
        );
    }
}
