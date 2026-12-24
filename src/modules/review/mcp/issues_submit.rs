use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mail::layout::app_link;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::validation::{php_bool, php_string};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_by_text, not_found_since_lookup};
use crate::modules::issues::resources::{TRY, links_of};
use crate::modules::review::criteria;
use crate::modules::review::deliveries::{Claim, Submission, submit};
use crate::modules::workspaces::mcp::resolve::{
    WORKSPACE_SLUG_DESCRIPTION, require_editor, resolve_workspace, workspace_slug,
};

const DESCRIPTION: &str = "Hand in your work on an issue for human review — instead of marking it done yourself. Give a `summary` of what you did, a `preview_url` where it can be tried, and `evidence`: for each acceptance criterion (by id or exact text, see issues-next) whether it is met and the proof (test output, what to click…). The issue goes \"in review\" and leaves your queue; a human approves it (it is completed) or returns it with feedback (issues-next gives it back). Screenshots, mockups and videos: upload them afterwards with the `upload` command it returns. Spanish `summary` in the reply.";

const RULES: Rules = &[
    ("identifier", "required|string|max:255"),
    ("summary", "required|string|max:20000"),
    ("preview_url", "nullable|string|url:https,http|max:1024"),
    ("evidence", "nullable|array|max:30"),
    ("share_with_client", "nullable|boolean"),
];

pub struct IssuesSubmit;

#[async_trait]
impl Tool for IssuesSubmit {
    fn name(&self) -> &'static str {
        "issues-submit"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "Issue id, e.g. \"LAM-275\".", "type": "string"},
                "summary": {"description": "What you did and how to try it, in Spanish.", "type": "string"},
                "preview_url": {"description": "Where a human can try the result (preview, staging). Also kept on the issue as a \"probar\" link. Designs and other links: issues-resources.", "type": "string"},
                "evidence": {"description": "One entry per acceptance criterion: criterion_id (or exact text), met, note with the proof.", "items": {"type": "object", "properties": {"criterion_id": {"type": "integer"}, "criterion": {"type": "string"}, "met": {"type": "boolean"}, "note": {"type": "string"}}}, "type": "array"},
                "share_with_client": {"description": "Also show this delivery in the client portal for their approval.", "type": "boolean"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["identifier", "summary"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(issues_submit(ctx, &arguments)).await)
    }
}

const LONGEST_CRITERION: usize = 1000;
const LONGEST_NOTE: usize = 4000;
const HOW: &str = "Multipart POST with the field `file` (png, jpg, webp, gif, mp4, webm, mov; up to 200 MB) and an optional `caption`, with your same token.";

async fn issues_submit(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesSubmit, arguments)?;
    let share_with_client = args.get("share_with_client").is_some_and(php_bool);
    if share_with_client {
        require_editor(&ws)?;
    }
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let evidence = args
        .items("evidence")
        .into_iter()
        .map(claim)
        .collect::<Result<Vec<_>, _>>()?;
    let named = named_by_text(&ws, &text("identifier"), Guess::Never).await?;
    let identifier = named.identifier();
    let criteria = criteria::of(&ws, &named.issue).await?;
    if !criteria.is_empty() && evidence.is_empty() {
        return Err(ToolError::message(laravel::lang::get!(
            "This issue has acceptance criteria: pass `evidence` with one entry for each. Criteria: :criteria",
            criteria = criteria::listed(&criteria)
        )));
    }

    let submission = Submission {
        summary: text("summary"),
        preview_url: args.filled("preview_url").map(php_string),
        evidence,
        share_with_client,
    };
    let delivery = submit(&ws, &named.issue, &submission)
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {identifier} not found.")))?
        .map_err(ToolError::Message)?;

    let unmet = delivery
        .evidence
        .as_ref()
        .map_or(0, |evidence| evidence.0.iter().filter(|said| !said.met).count());
    let mut summary = laravel::lang::get!("Delivery of :identifier sent for review.", identifier = identifier);
    if unmet > 0 {
        summary.push(' ');
        summary.push_str(&laravel::lang::choice!(
            unmet,
            ":count criterion is not met.",
            ":count criteria are not met."
        ));
    }
    summary.push(' ');
    summary.push_str(&laravel::lang::get!(
        "Ask for another task with issues-next while it is reviewed."
    ));
    let can_be_tried = links_of(&ws, &named.issue)
        .await?
        .iter()
        .any(|link| link["kind"] == TRY);
    let url = app_link(&format!("/api/deliveries/{}/media", delivery.id));

    Ok(json!({
        "delivery_id": delivery.id,
        "identifier": identifier,
        "status": "in_review",
        "summary": summary,
        "tip": (!can_be_tried).then(|| laravel::lang::get!(
            "There is no link to try it. If there is one, leave it with issues-resources (kind \"probar\"); designs, with kind \"diseno\"."
        )),
        "upload": {
            "url": url,
            "how": laravel::lang::get!(HOW),
            "curl": format!(
                "curl -fsS -H \"Authorization: Bearer $AIMS_TOKEN\" -F file=@captura.png -F caption=\"Pantalla final\" {url}"
            ),
        },
    }))
}

/// One entry of `evidence`: the rules do not reach inside a list of objects.
fn claim(item: &Value) -> Result<Claim, ToolError> {
    let unreadable = || {
        ToolError::message(laravel::lang::get!(
            "Each piece of evidence is an object with criterion_id (or criterion), met and note."
        ))
    };
    let text = |field: &str, longest: usize| match &item[field] {
        Value::Null => Ok(None),
        Value::String(text) if text.chars().count() <= longest => Ok(Some(text.clone())),
        _ => Err(unreadable()),
    };
    if !item.is_object() {
        return Err(unreadable());
    }
    Ok(Claim {
        criterion_id: match &item["criterion_id"] {
            Value::Null => None,
            id => Some(id.as_u64().ok_or_else(unreadable)?),
        },
        criterion: text("criterion", LONGEST_CRITERION)?,
        met: match &item["met"] {
            Value::Null => None,
            met => Some(met.as_bool().ok_or_else(unreadable)?),
        },
        note: text("note", LONGEST_NOTE)?,
    })
}
