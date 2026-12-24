use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_by_text};
use crate::modules::issues::models::Issue;
use crate::modules::review::models::IssueQuestion;
use crate::modules::review::questions;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Questions waiting for a human answer, grouped by issue (agents ask them with issues-ask). Pass `identifier` for one issue (answered ones included), or nothing for every open question in the workspace. Answer with questions-answer. Spanish `summary` to read aloud.";

const RULES: Rules = &[("identifier", "nullable|string|max:255")];

pub struct QuestionsList;

#[async_trait]
impl Tool for QuestionsList {
    fn name(&self) -> &'static str {
        "questions-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "Issue id, e.g. \"LAM-4\". Omit for every open question.", "type": "string"},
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
        ToolError::output(Box::pin(questions_list(ctx, &arguments)).await)
    }
}

const MOST: u64 = 200;
const NAMED: usize = 5;

async fn questions_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&QuestionsList, arguments)?;
    if let Some(text) = args.filled("identifier").map(php_string) {
        let named = named_by_text(&ws, &text, Guess::OnlyOpen).await?;
        let asked = questions::of(&ws, &named.issue).await?;
        let open = asked.iter().filter(|question| question.answered_at.is_none()).count();
        let summary = if asked.is_empty() {
            laravel::lang::get!(":identifier has no questions.", identifier = named.identifier())
        } else {
            laravel::lang::get!(
                ":identifier: :open of :total questions without an answer.",
                identifier = named.identifier(),
                open = open,
                total = asked.len()
            )
        };
        return Ok(json!({
            "identifier": named.identifier(),
            "questions": questions::json(&ws, &asked).await?,
            "summary": summary,
        }));
    }

    let open: Vec<IssueQuestion> = ws
        .query::<IssueQuestion>()
        .filter(IssueQuestion::answered_at.is_null())
        .order_by(IssueQuestion::issue_id)
        .order_by(IssueQuestion::position)
        .limit(MOST)
        .get()
        .await?;
    let shown = questions::json(&ws, &open).await?;
    let teams = ws.query::<Team>().get().await?;
    let issues = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(open.iter().map(|question| question.issue_id).collect::<Vec<_>>()))
        .order_by(Issue::id)
        .get()
        .await?;
    let mut names = Vec::new();
    let mut groups = Vec::new();
    for issue in &issues {
        let key = teams
            .iter()
            .find(|team| team.id == issue.team_id)
            .map_or("ISSUE", |team| team.key.as_str());
        let identifier = format!("{key}-{}", issue.number);
        let of_issue: Vec<&Value> = open
            .iter()
            .zip(&shown)
            .filter(|(question, _)| question.issue_id == issue.id)
            .map(|(_, json)| json)
            .collect();
        groups.push(json!({ "identifier": identifier, "title": issue.title, "questions": of_issue }));
        names.push(identifier);
    }
    let summary = if names.is_empty() {
        laravel::lang::get!("There are no questions waiting.")
    } else {
        names.truncate(NAMED);
        laravel::lang::get!(
            "Questions waiting: :count, in :issues.",
            count = open.len(),
            issues = names.join(", ")
        )
    };

    Ok(json!({ "issues": groups, "summary": summary }))
}
