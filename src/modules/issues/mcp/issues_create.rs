//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesCreate`, with the parts of `ResolvesIssueRefs`,
//! `ResolvesWorkspace::resolveWorkspaceMember`, `AttachesPlan::attachPlan` and
//! `IssueActivityRecorder::created` it uses.

use std::sync::LazyLock;

use super::lookup;
use async_trait::async_trait;
use laravel::db;
use laravel::model::Fill;
use laravel::time::civil::Date;
use regex::Regex;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{
    Rules, date_of, php_bool, php_float, php_int, php_string, php_trim, text_or_null, validate,
};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::activity;
use crate::modules::issues::models::Issue;
use crate::modules::issues::refs::{TeamLabels, find_issue_by_identifier, project_milestone, team_labels};
use crate::modules::plans::attach::{PlanDraft, attach_issue_plan};
use crate::modules::plans::mcp::plan_summary;
use crate::modules::plans::models::Plan;
use crate::modules::projects::models::Project;
use crate::modules::review::criteria;
use crate::modules::teams::models::{IssueLabel, Team, WorkflowState};
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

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

const RULES: Rules = &[
    ("team_key", "required|string|max:16"),
    ("title", "required|string|max:255"),
    ("description", "nullable|string"),
    ("client_summary", "nullable|string|max:20000"),
    ("priority", "nullable|integer|min:0|max:4"),
    ("state", "nullable|string|max:64"),
    ("assignee", "nullable|string|max:255"),
    ("project_slug", "nullable|string|max:200"),
    ("milestone", "nullable|string|max:255"),
    ("cycle_number", "nullable|integer|min:1"),
    ("estimate", "nullable|numeric|min:0"),
    ("due_date", "nullable|date"),
    ("appetite", "nullable|string|in:tarde,dia,semana"),
    ("parent", r"nullable|string|regex:/^[A-Za-z]+-\d+$/"),
    ("labels", "nullable|array|max:100"),
    ("labels.*", "string|max:64"),
    ("acceptance_criteria", "nullable|array|max:100"),
    ("acceptance_criteria.*", "string|max:1000"),
    ("skip_scrum", "nullable|boolean"),
    ("plan_content", "nullable|string"),
    ("plan_format", "nullable|string|in:md,html"),
    ("plan_libs", "nullable|array|max:100|prohibited_unless:plan_format,html"),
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
                "client_summary": {
                    "description": "What the CLIENT reads about it in their portal and offers: plain language, what they get. The description stays internal.",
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
                "due_date": { "description": "YYYY-MM-DD.", "type": "string" },
                "appetite": {
                    "description": "How much it is worth spending on this, instead of estimating: \"tarde\" (an \
                                    afternoon), \"dia\", \"semana\".",
                    "enum": ["tarde", "dia", "semana"],
                    "type": "string",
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
                    "description": "Set true to bypass the plan requirement (default false). Not needed when \
                                    acceptance_criteria are given.",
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

#[derive(Clone, Fill)]
#[fills(Issue)]
struct NewIssue {
    team_id: u64,
    number: u64,
    title: String,
    description: Option<String>,
    client_summary: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    assignee_user_id: Option<u64>,
    creator_user_id: u64,
    project_id: Option<u64>,
    project_milestone_id: Option<u64>,
    cycle_id: Option<u64>,
    parent_issue_id: Option<u64>,
    estimate: Option<f64>,
    due_date: Option<Date>,
    appetite: Option<String>,
}

/// The tool. Its write runs under `db::transaction_with_attempts(3, ..)`, which re-runs it after a
/// deadlock only when it is the OUTERMOST transaction: the framework retries a root transaction,
/// never a savepoint. Called inside another transaction (no caller does today), a deadlock would
/// roll the caller back and fail at once, and the attempt count would mean nothing.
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
    let skip_scrum = args.get("skip_scrum").is_some_and(php_bool);
    let criteria: Vec<String> = args
        .items("acceptance_criteria")
        .into_iter()
        .map(|line| php_trim(&php_string(line)).to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    // The criteria say what "done" means: with them a plan is optional.
    if !skip_plan && plan_content.is_none_or(str::is_empty) && criteria.is_empty() {
        return Err(ToolError::message(
            "Plan is required. Pass plan_content (markdown or HTML), acceptance_criteria, or skip_plan=true.",
        ));
    }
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
    let state_id = match &state {
        Some(name) => lookup::state(&ws, team.id, name).await?.map(|state| state.id),
        None => {
            ws.query::<WorkflowState>()
                .filter(WorkflowState::team_id.eq(team.id))
                .order_by(WorkflowState::position)
                .value(WorkflowState::id)
                .await?
        }
    };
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
    for field in ["priority", "estimate", "due_date"] {
        if blank(field) {
            return Err(ToolError::failed(format!("blank {field}")));
        }
    }

    let draft = NewIssue {
        team_id: team.id,
        number: 0,
        title: args.get("title").map(php_string).unwrap_or_default(),
        description: compose_description(args.get("description").map(php_string), &criteria),
        client_summary: args.get("client_summary").and_then(text_or_null),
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
        due_date: args.get("due_date").and_then(date_of),
        appetite: args.filled("appetite").map(php_string),
    };
    let plan = plan_content
        .filter(|content| !content.is_empty())
        .map(|content| PlanDraft {
            content: content.to_owned(),
            format: plan_format,
            libs: plan_libs.unwrap_or_default(),
            created_by_user_id: Some(ctx.user.id),
        });

    // Everything the call writes, in PHP's order, in one transaction: the team's counter (its row
    // stays locked until commit), the issue, its labels, its `created` activity and its plan. A
    // failure anywhere leaves none of them, the counter included. (PHP commits the counter and the
    // issue first and writes the rest after.) Run again from the start, three attempts, when MySQL
    // picks it as a deadlock victim: a backstop since task 3.11 (the label links no longer take the
    // `issue_labels` gap that concurrent creates shared, review 3.1 I1; see `write_issue`). Each
    // attempt works on its own copies and reaches nothing outside the database (model events wait
    // for the commit), so a second run is safe.
    let (issue, plan) = db::transaction_with_attempts(3, async |_| {
        let (mut draft, plan) = (draft.clone(), plan.clone());
        draft.number = ws.increment(&team, Team::issue_counter).await?;
        write_issue(&ws, draft, &labels.ids, &criteria, plan).await
    })
    .await?;

    Ok(json!({
        "identifier": format!("{}-{}", team.key, issue.number),
        "title": issue.title,
        "estimate": issue.estimate.map(crate::core::text::php_number),
        "parent": parent_id.and(parent.as_deref()).map(|parent| php_trim(parent).to_ascii_uppercase()),
        "acceptance_criteria": criteria,
        "labels_applied": labels.applied,
        "labels_unknown": labels.unknown,
        "url": format!("/issues/{}-{}", team.key, issue.number),
        "plan": plan_summary(plan.as_ref()),
    }))
}

/// The issue with its labels (through the pivot, which stamps the join rows like every other
/// writer, decision D57), `created` activity (PHP's `IssueActivityRecorder::created`) and plan
/// (`AttachesPlan::attachPlan`). Runs inside the caller's numbering transaction. The issue is created
/// in it, so no other transaction can attach a plan to it first: `attach_issue_plan`'s lock-first
/// precondition holds, and the plan is version 1.
async fn write_issue(
    ws: &CurrentWorkspace,
    draft: NewIssue,
    label_ids: &[u64],
    criteria: &[String],
    plan: Option<PlanDraft>,
) -> laravel::Result<(Issue, Option<Plan>)> {
    let actor = Some(draft.creator_user_id);
    let issue = ws.create(draft).await?;

    // The issue was created just above: `attach_new` links its labels without the locking read of
    // `issue_labels` that `attach` takes, whose gap lock concurrent creates deadlocked on (task 3.11).
    if !label_ids.is_empty() {
        ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
            .attach_new(label_ids)
            .await?;
    }

    if !criteria.is_empty() {
        criteria::replace(ws, &issue, criteria).await?;
    }
    activity::created(ws, &issue, actor).await?;

    let plan = match plan {
        Some(plan) => Some(attach_issue_plan(ws, &issue, plan).await?),
        None => None,
    };

    Ok((issue, plan))
}

/// The criteria are also told in the description, under a heading, for whoever only reads that.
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
