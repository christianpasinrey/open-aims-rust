use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::php_string;
use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::mcp::lookup::{Guess, named_issue, not_found_since_lookup};
use crate::modules::review::questions::{self, Asked};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Ask a human about an issue and wait for the answer. Posts your question as an internal comment (never shown to the client), marks the issue \"waiting for reply\" and makes sure the person who assigned it (or the creator, or the workspace admins) gets it in their inbox. issues-next will not hand you this issue again until a human teammate answers; then it comes back with the answer in its comments. Use it for decisions you should not take alone. Pass `identifier` (e.g. \"LAM-275\"). Several decisions? Send them as `questions` (one item each, with `options` if you see them): the human answers them one by one in \"Para decidir\" and the answers come back together.";

const RULES: Rules = &[
    ("identifier", "required|string|max:255"),
    ("question", "nullable|string|max:10000|required_without:questions"),
    ("questions", "nullable|array|max:30|required_without:question"),
];

pub struct IssuesAsk;

#[async_trait]
impl Tool for IssuesAsk {
    fn name(&self) -> &'static str {
        "issues-ask"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "Issue id, e.g. \"LAM-275\".", "type": "string"},
                "question": {"description": "One question, in Spanish, self-contained: what you need decided and the options you see.", "type": "string"},
                "questions": {"description": "Several questions at once, each self-contained, in Spanish. Use instead of `question`.", "items": {"type": "object", "properties": {"text": {"type": "string"}, "options": {"type": "array", "items": {"type": "string"}}}, "required": ["text"]}, "type": "array"},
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
        ToolError::output(Box::pin(issues_ask(ctx, &arguments)).await)
    }
}

const LONGEST_QUESTION: usize = 5000;

async fn issues_ask(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesAsk, arguments)?;
    let several = args.items("questions");
    let asked = if several.is_empty() {
        vec![Asked {
            text: args.get("question").map(php_string).unwrap_or_default(),
            options: Vec::new(),
        }]
    } else {
        several.into_iter().map(question).collect::<Result<_, _>>()?
    };
    if asked.iter().any(|question| question.text.trim().is_empty()) {
        return Err(unreadable());
    }
    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let notified = questions::ask(&ws, &named.issue, &asked)
        .await
        .map_err(|error| not_found_since_lookup(error, || format!("Issue {identifier} not found.")))?;

    let sent = laravel::lang::choice!(
        asked.len(),
        "Question sent in :identifier.",
        ":count questions sent in :identifier.",
        identifier = identifier
    );
    let heard = if notified.is_empty() {
        String::new()
    } else {
        laravel::lang::get!(" :names will see it.", names = notified.join(", "))
    };
    let then =
        laravel::lang::get!("issues-next gives you this task back when they answer; meanwhile, ask for another one.");
    Ok(json!({
        "identifier": identifier,
        "waiting": true,
        "notified": notified,
        "questions": asked.len(),
        "summary": format!("{sent}{heard} {then}"),
    }))
}

/// One of `questions`: the rules do not reach inside a list of objects.
fn question(item: &Value) -> Result<Asked, ToolError> {
    let text = item["text"].as_str().ok_or_else(unreadable)?;
    if text.chars().count() > LONGEST_QUESTION {
        return Err(unreadable());
    }
    let options = match &item["options"] {
        Value::Null => Vec::new(),
        Value::Array(options) => options
            .iter()
            .map(|option| option.as_str().map(str::to_owned).ok_or_else(unreadable))
            .collect::<Result<_, _>>()?,
        _ => return Err(unreadable()),
    };
    Ok(Asked {
        text: text.to_owned(),
        options,
    })
}

fn unreadable() -> ToolError {
    ToolError::message(laravel::lang::get!(
        "Each question needs its `text`, of up to :count characters, and `options`, if any, as a list of texts.",
        count = LONGEST_QUESTION
    ))
}
