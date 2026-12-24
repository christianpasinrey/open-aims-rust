use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, validate};
use crate::mcp::validation::{php_int, php_string};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::models::Issue;
use crate::modules::review::models::IssueQuestion;
use crate::modules::review::questions;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Answer one question from questions-list (by `id`). People only: agents ask, humans answer. When the last open question of an issue is answered, all answers go back to the issue as one comment and the agent that asked gets the issue back.";

const RULES: Rules = &[
    ("id", "required|integer|min:1"),
    ("answer", "required|string|max:10000"),
];

pub struct QuestionsAnswer;

#[async_trait]
impl Tool for QuestionsAnswer {
    fn name(&self) -> &'static str {
        "questions-answer"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "id": {"description": "Question id from questions-list.", "type": "integer"},
                "answer": {"description": "The answer, as the human said it.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["id", "answer"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(questions_answer(ctx, &arguments)).await)
    }
}

async fn questions_answer(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    if ctx.user.is_agent {
        return Err(ToolError::message(laravel::lang::get!(
            "A person answers the questions. If you know something useful, leave it as a comment."
        )));
    }
    require_editor(&ws)?;
    let args = validate(&QuestionsAnswer, arguments)?;
    let not_found = || ToolError::message(laravel::lang::get!("That question is not in this workspace."));
    let id = args.get("id").map_or(0, php_int);
    let question = ws
        .query::<IssueQuestion>()
        .filter(IssueQuestion::id.eq(u64::try_from(id).unwrap_or(0)))
        .first()
        .await?
        .ok_or_else(not_found)?;
    let issue = ws
        .query::<Issue>()
        .filter(Issue::id.eq(question.issue_id))
        .first()
        .await?
        .ok_or_else(not_found)?;
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(issue.team_id))
        .first_or_fail()
        .await?;
    let answer = args.get("answer").map(php_string).unwrap_or_default();
    let was_last = questions::answer(&ws, &issue, &question, &answer).await?;
    let left = ws
        .query::<IssueQuestion>()
        .filter(IssueQuestion::issue_id.eq(issue.id) & IssueQuestion::answered_at.is_null())
        .count()
        .await?;

    let identifier = format!("{}-{}", team.key, issue.number);
    let summary = if was_last {
        laravel::lang::get!(
            "All the questions of :identifier are answered; the answers go to the task.",
            identifier = identifier
        )
    } else {
        laravel::lang::get!(
            "Answered. :count left in :identifier.",
            count = left,
            identifier = identifier
        )
    };
    Ok(json!({ "identifier": identifier, "open_left": left, "summary": summary }))
}
