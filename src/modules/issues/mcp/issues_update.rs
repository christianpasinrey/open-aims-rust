//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesUpdate`, with the parts of `ResolvesIssueRefs`,
//! `ResolvesWorkspace::resolveWorkspaceMember` and `AttachesPlan::attachPlan` it uses.
//!
//! The write, the labels, the activity and the plan are one `write::save_edit` (one transaction,
//! decision D17): the same function the web route's `save_update` is, so the two cannot drift.

use super::lookup::{self, Guess, IDENTIFIER_DESCRIPTION, IDENTIFIER_RULE, QUERY_DESCRIPTION, QUERY_RULE, named_issue};
use async_trait::async_trait;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::mcp::validation::{
    Rules, date_of, php_bool, php_float, php_int, php_string, php_trim, text_or_null, validate,
};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::family::{ParentRefusal, parent_refusal};
use crate::modules::issues::refs::{
    find_issue_by_identifier, issue_not_found_text, milestone_not_found, project_milestone, team_labels,
};
use crate::modules::issues::write::{IssueEdit, MilestoneNotInProject, ParentGone, save_edit};
use crate::modules::offers::gate;
use crate::modules::plans::attach::PlanDraft;
use crate::modules::plans::mcp::plan_summary;
use crate::modules::projects::models::Project;
use crate::modules::review::criteria;
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Partial update of an issue. Send only the fields you want to change. State transitions \
     auto-set started_at / completed_at / canceled_at. Supports Scrum fields: `estimate` (story points) and \
     `parent` (issue identifier — set to attach the issue to an epic, pass null to detach). Link the issue to a \
     milestone of its project with `milestone` (name or id; null removes it). Always attach a plan unless \
     skip_plan is true. Plans live with the issue, not in the codebase. Pass `plan_content` (markdown or HTML \
     body) and `plan_format` (\"md\" or \"html\") to refresh the issue plan; previous plan rows are preserved \
     as history but flagged inactive. Plans render in an isolated sandboxed iframe (scripts run but cannot \
     access the AIMS session/API). DIAGRAMS REQUIRE plan_format=\"html\": Mermaid and Chart.js only render for \
     HTML plans. A markdown plan silently renders NO diagrams even if plan_libs is set, so pass \
     plan_format=\"html\" + plan_libs (e.g. [\"mermaid\"]) whenever the plan contains a diagram or chart; you \
     may also load your own external CDNs inside the HTML if needed. Label names that do not exist in the team \
     are NOT created — the response reports them in `labels_unknown` (use `labels-ensure` to create them \
     first). Returns `labels_applied` and `labels_unknown`.";

/// PHP's rules, but `title` is `max:255` (decision D4): PHP's `max:500` let 256 to 500 characters
/// reach the `varchar(255)` column and answer `-32603`.
const RULES: Rules = &[
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
    ("title", "sometimes|required|string|max:255"),
    ("description", "sometimes|nullable|string"),
    ("client_summary", "sometimes|nullable|string|max:20000"),
    ("state", "sometimes|nullable|string|max:64"),
    ("priority", "sometimes|integer|min:0|max:4"),
    ("assignee", "sometimes|nullable|string|max:255"),
    ("project_slug", "sometimes|nullable|string|max:200"),
    ("milestone", "sometimes|nullable|string|max:255"),
    ("cycle_number", "sometimes|nullable|integer|min:1"),
    ("estimate", "sometimes|nullable|numeric|min:0"),
    ("parent", r"sometimes|nullable|string|regex:/^[A-Za-z]+-\d+$/"),
    ("due_date", "sometimes|nullable|date"),
    ("labels", "sometimes|array|max:100"),
    ("labels.*", "string|max:64"),
    ("plan_content", "sometimes|nullable|string"),
    ("plan_format", "sometimes|nullable|string|in:md,html"),
    (
        "plan_libs",
        "sometimes|nullable|array|max:100|prohibited_unless:plan_format,html",
    ),
    ("plan_libs.*", "string|in:mermaid,chart"),
    ("skip_plan", "sometimes|nullable|boolean"),
    ("appetite", "sometimes|nullable|string|in:tarde,dia,semana"),
    ("acceptance_criteria", "sometimes|array|max:30"),
    ("acceptance_criteria.*", "string|max:1000"),
];

pub struct IssuesUpdate;

#[async_trait]
impl Tool for IssuesUpdate {
    fn name(&self) -> &'static str {
        "issues-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        let strings = json!({ "type": "string" });
        json!({
            "properties": {
                "identifier": { "description": IDENTIFIER_DESCRIPTION, "type": "string" },
                "query": { "description": QUERY_DESCRIPTION, "type": "string" },
                "title": { "type": "string" },
                "description": { "type": "string" },
                "client_summary": {
                    "description": "What the CLIENT reads about it in their portal and offers: plain language, what they get. The description stays internal.",
                    "type": "string",
                },
                "state": { "description": "State name to transition to.", "type": "string" },
                "priority": { "type": "integer" },
                "assignee": {
                    "description": "\"me\", numeric user id, or email. Must be a member of the target \
                                    workspace. Pass null to unassign.",
                    "type": "string",
                },
                "project_slug": { "type": "string" },
                "milestone": {
                    "description": "Milestone of the issue's project, by name (case-insensitive) or \
                                    numeric id. Resolved against the project the issue has after this call, \
                                    so it can be combined with project_slug. Pass null to remove the issue \
                                    from its milestone. Moving the issue to another project drops a \
                                    milestone that does not belong to it.",
                    "type": "string",
                },
                "cycle_number": { "type": "integer" },
                "estimate": {
                    "description": "Story points for Scrum planning (e.g. 1, 2, 3, 5, 8).",
                    "type": "number",
                },
                "parent": {
                    "description": "Parent issue identifier (e.g. \"LAM-275\") to attach this issue to an \
                                    epic. Must live in the same workspace. Pass null to detach.",
                    "type": "string",
                },
                "due_date": { "description": "YYYY-MM-DD.", "type": "string" },
                "labels": {
                    "description": "Label names — replaces the current set. They must already exist in the \
                                    team; unknown names are reported back in `labels_unknown` and are NOT \
                                    created. Use `labels-ensure` first.",
                    "items": strings,
                    "type": "array",
                },
                "plan_content": {
                    "description": "Full plan body. Markdown or HTML depending on plan_format. Required \
                                    unless skip_plan=true.",
                    "type": "string",
                },
                "plan_format": {
                    "description": "\"md\" (default) or \"html\". Required if plan_content is set. Use \
                                    \"html\" for ANY plan containing diagrams or charts — plan_libs is \
                                    ignored for \"md\".",
                    "type": "string",
                },
                "plan_libs": {
                    "description": "Local libraries to inject into the rendered plan iframe (no CDN \
                                    needed): \"mermaid\" (diagrams: graph/sequence/gantt — write <pre \
                                    class=\"mermaid\">...</pre>), \"chart\" (Chart.js — write a <canvas \
                                    id=\"...\"> and a small init script). REQUIRES plan_format=\"html\". With \
                                    plan_format=\"md\" the renderer skips the iframe entirely and NO diagram \
                                    is drawn.",
                    "items": strings,
                    "type": "array",
                },
                "skip_plan": {
                    "description": "Set true to bypass the plan requirement (default false). Not needed when \
                                    acceptance_criteria are given.",
                    "type": "boolean",
                },
                "acceptance_criteria": {
                    "description": "Replaces the acceptance criteria: one line each, saying how we will know \
                                    it is right. Deliveries (issues-submit) give evidence per criterion.",
                    "items": strings,
                    "type": "array",
                },
                "appetite": {
                    "description": "How much it is worth spending, instead of estimating: \"tarde\", \"dia\" or \
                                    \"semana\"; null clears it.",
                    "enum": ["tarde", "dia", "semana"],
                    "type": "string",
                },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_update(ctx, &arguments).await)
    }
}

/// A string the tool must write as a number or a date but that is blank: PHP's strict MySQL refuses
/// `''` for a `double` and for a `date` column, an exception (`-32603`).
fn is_blank(value: &Value) -> bool {
    matches!(value, Value::String(text) if php_trim(text).is_empty())
}

async fn issues_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesUpdate, arguments)?;

    let skip_plan = args.get("skip_plan").is_some_and(php_bool);
    let plan_content = args.get("plan_content").and_then(Value::as_str);
    let plan_format = args.get("plan_format").map_or_else(|| "md".to_owned(), php_string);
    let plan_libs: Vec<String> = {
        let mut unique: Vec<String> = Vec::new();
        for lib in args.items("plan_libs").into_iter().map(php_string) {
            if !unique.contains(&lib) {
                unique.push(lib);
            }
        }
        unique
    };
    let criteria: Option<Vec<String>> = args
        .present("acceptance_criteria")
        .map(|_| args.items("acceptance_criteria").into_iter().map(php_string).collect());
    if !skip_plan && criteria.is_none() && plan_content.is_none_or(str::is_empty) {
        return Err(ToolError::message(
            "Plan is required. Pass plan_content (markdown or HTML), acceptance_criteria, or skip_plan=true.",
        ));
    }

    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let (team, issue) = (named.team, named.issue);

    // PHP's `$changes`, in the order PHP fills it: this is also the order of `updated_fields`.
    let mut edit = IssueEdit::default();
    let mut updated: Vec<&str> = Vec::new();
    let mut blank_estimate = false;
    let mut blank_due_date = false;

    if let Some(title) = args.present("title") {
        edit.title = Sometimes::Present(php_string(title));
        updated.push("title");
    }
    if let Some(description) = args.present("description") {
        edit.description = Sometimes::Present(description.as_str().map(str::to_owned));
        updated.push("description");
    }
    if let Some(summary) = args.present("client_summary") {
        edit.client_summary = Sometimes::Present(text_or_null(summary));
        updated.push("client_summary");
    }
    if let Some(appetite) = args.present("appetite") {
        edit.appetite = Sometimes::Present(text_or_null(appetite));
        updated.push("appetite");
    }
    if let Some(priority) = args.present("priority") {
        edit.priority = Sometimes::Present(u8::try_from(php_int(priority)).unwrap_or(0));
        updated.push("priority");
    }
    if let Some(estimate) = args.present("estimate") {
        blank_estimate = is_blank(estimate);
        edit.estimate = Sometimes::Present((!estimate.is_null()).then(|| php_float(estimate)));
        updated.push("estimate");
    }
    if let Some(due_date) = args.present("due_date") {
        blank_due_date = is_blank(due_date);
        edit.due_date = Sometimes::Present(date_of(due_date));
        updated.push("due_date");
    }

    let mut new_state = None;
    if let Some(state) = args.present("state")
        && !state.is_null()
    {
        let name = php_string(state);
        let Some(found) = lookup::state(&ws, team.id, &name).await? else {
            return Err(ToolError::message(format!(
                "State '{name}' not found in team {}.",
                team.key
            )));
        };
        edit.workflow_state_id = Sometimes::Present(found.id);
        updated.push("workflow_state_id");
        match found.kind.as_str() {
            "started" if issue.started_at.is_none() => updated.push("started_at"),
            "completed" => updated.push("completed_at"),
            "canceled" => updated.push("canceled_at"),
            _ => {}
        }
        new_state = Some(found);
    }

    if let Some(assignee) = args.present("assignee") {
        let reference = (!assignee.is_null()).then(|| php_string(assignee));
        match workspace_member(&ws, reference.as_deref(), ctx.user.id).await? {
            Ok(assignee_id) => edit.assignee_user_id = Sometimes::Present(assignee_id),
            Err(()) => {
                return Err(ToolError::message(format!(
                    "Assignee '{}' is not a member of workspace '{}'. Only workspace members can be assigned.",
                    reference.unwrap_or_default(),
                    ws.workspace().slug
                )));
            }
        }
        updated.push("assignee_user_id");
    }

    let mut parent_typed = None;
    if let Some(parent) = args.present("parent") {
        parent_typed = Some(php_string(parent));
        let parent_id = match args.filled("parent") {
            None => None,
            Some(_) => {
                let found = find_issue_by_identifier(&ws, &php_string(parent))
                    .await?
                    .map_err(|error| ToolError::message(format!("Parent issue: {error}")))?;
                match parent_refusal(&ws, &issue, found.id).await? {
                    None => Some(found.id),
                    Some(ParentRefusal::Itself) => {
                        return Err(ToolError::message("An issue cannot be its own parent."));
                    }
                    Some(ParentRefusal::Below) => {
                        return Err(ToolError::message(
                            "That issue already hangs from this one; it cannot be its parent.",
                        ));
                    }
                    Some(ParentRefusal::Missing) => {
                        return Err(ToolError::Message(format!(
                            "Parent issue: {}",
                            issue_not_found_text(&php_string(parent))
                        )));
                    }
                }
            }
        };
        edit.parent_issue_id = Sometimes::Present(parent_id);
        updated.push("parent_issue_id");
    }

    // An unknown project slug or cycle number is not an error: the field becomes null (as PHP).
    let mut project_after = issue.project_id;
    if args.present("project_slug").is_some() {
        let project_id = match args.filled("project_slug") {
            Some(slug) => {
                ws.query::<Project>()
                    .filter(Project::slug.eq(php_string(slug)))
                    .value(Project::id)
                    .await?
            }
            None => None,
        };
        edit.project_id = Sometimes::Present(project_id);
        project_after = project_id;
        updated.push("project_id");
    }

    if args.present("cycle_number").is_some() {
        let cycle_id = match args.filled("cycle_number") {
            Some(number) => {
                ws.query::<Cycle>()
                    .filter(
                        Cycle::team_id.eq(team.id)
                            & Cycle::number.eq(u32::try_from(php_int(number)).unwrap_or(u32::MAX)),
                    )
                    .value(Cycle::id)
                    .await?
            }
            None => None,
        };
        edit.cycle_id = Sometimes::Present(cycle_id);
        updated.push("cycle_id");
    }

    let mut milestone_reference = None;
    if let Some(milestone) = args.present("milestone") {
        let reference = (!milestone.is_null()).then(|| php_string(milestone));
        milestone_reference.clone_from(&reference);
        let milestone_id = match reference.as_deref().filter(|text| !php_trim(text).is_empty()) {
            None => None,
            // Resolved against the project the issue will have after this call, so `project_slug`
            // and `milestone` can move it in one step.
            Some(text) => Some(
                project_milestone(&ws, project_after, text)
                    .await?
                    .map_err(ToolError::Message)?,
            ),
        };
        edit.project_milestone_id = Sometimes::Present(milestone_id);
        updated.push("project_milestone_id");
    }

    // `$issue->fill($changes)->save()` throws on these; the lookups above failed first, as in PHP.
    if blank_estimate {
        return Err(ToolError::failed("blank estimate"));
    }
    if blank_due_date {
        return Err(ToolError::failed("blank due_date"));
    }

    let labels = match args.present("labels") {
        Some(_) => Some(team_labels(&ws, team.id, &args.items("labels")).await?),
        None => None,
    };
    if labels.is_some() {
        updated.push("labels");
    }
    if criteria.is_some() {
        updated.push("acceptance_criteria");
    }

    let plan = plan_content
        .filter(|content| !content.is_empty())
        .map(|content| PlanDraft {
            content: content.to_owned(),
            format: plan_format,
            libs: plan_libs,
            created_by_user_id: Some(ctx.user.id),
        });

    if let Some(reason) = gate::refusal(&ws, &issue, &edit.cycle_id, new_state.as_ref()).await? {
        return Err(ToolError::Message(reason));
    }
    let label_ids = labels.as_ref().map(|labels| labels.ids.as_slice());
    let plan = match save_edit(&ws, &issue, edit, new_state.as_ref(), label_ids, plan).await {
        Ok(plan) => plan,
        Err(error) => match (error.downcast_ref::<MilestoneNotInProject>(), &milestone_reference) {
            // The milestone was resolved against the project read above; the issue was moved before
            // the lock (review M11). Answer as if it had been resolved against the project it is in.
            (Some(refused), Some(reference)) => {
                return Err(ToolError::Message(
                    milestone_not_found(&ws, refused.project_id, reference).await?,
                ));
            }
            // The parent resolved above was trashed since (a project trash takes it): the parent
            // lookup's own answer, as if it had not been found then.
            _ if error.downcast_ref::<ParentGone>().is_some() => {
                let typed = parent_typed.as_deref().unwrap_or_default();
                return Err(ToolError::Message(format!(
                    "Parent issue: {}",
                    issue_not_found_text(typed)
                )));
            }
            // Trashed since the lookup above (a project trash takes its issues): the lookup's answer.
            _ => {
                return Err(lookup::not_found_since_lookup(error, || {
                    format!("Issue {identifier} not found.")
                }));
            }
        },
    };
    let criteria = match criteria {
        Some(lines) => Some(criteria::json(&criteria::replace(&ws, &issue, &lines).await?)),
        None => None,
    };

    Ok(json!({
        "identifier": identifier,
        "updated_fields": updated,
        "acceptance_criteria": criteria,
        "labels_applied": labels.as_ref().map_or_else(Vec::new, |labels| labels.applied.clone()),
        "labels_unknown": labels.as_ref().map_or_else(Vec::new, |labels| labels.unknown.clone()),
        "url": format!("/issues/{identifier}"),
        "plan": plan_summary(plan.as_ref()),
    }))
}
