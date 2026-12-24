use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::changes::queries::{Touched, touched_by};
use crate::modules::issues::mcp::lookup::{Guess, named_issue};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "What an issue really touched, from its linked GitHub pull requests: modules and files, test files (and `untested`: code changed without any test), and collisions: other open pull requests that touch the same files, with their issues (variants of the same issue do not count). Use it to review a delivery and to decide which tests to run. Read `summary` aloud.";

const RULES: Rules = &[
    ("identifier", "required_without:query|nullable|string|max:255"),
    ("query", "nullable|string|max:255"),
];

pub struct IssuesChanges;

#[async_trait]
impl Tool for IssuesChanges {
    fn name(&self) -> &'static str {
        "issues-changes"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "identifier": {"description": "Issue id, e.g. \"LAM-275\".", "type": "string"},
                "query": {"description": "Words of the title, when you do not know the id.", "type": "string"},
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
        ToolError::output(Box::pin(issues_changes(ctx, &arguments)).await)
    }
}

const MODULES_READ: usize = 4;

async fn issues_changes(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&IssuesChanges, arguments)?;
    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let Some(touched) = touched_by(&ws, &named.issue).await? else {
        return Ok(json!({
            "identifier": identifier,
            "summary": laravel::lang::get!(
                ":identifier has no linked pull request, so what it touched is not known.",
                identifier = identifier
            ),
            "prs": [],
        }));
    };
    let mut answer = touched.json();
    answer["summary"] = json!(summary(&identifier, &touched));
    answer["identifier"] = json!(identifier);
    Ok(answer)
}

fn summary(identifier: &str, touched: &Touched) -> String {
    let modules: Vec<&str> = touched.modules.iter().take(MODULES_READ).map(String::as_str).collect();
    let mut said = vec![laravel::lang::get!(
        ":identifier: pull requests: :pulls, files: :files (:modules).",
        identifier = identifier,
        pulls = touched.pulls,
        files = touched.files,
        modules = modules.join(", ")
    )];
    if touched.untested {
        said.push(laravel::lang::get!("It changes code without touching any test."));
    } else {
        said.push(laravel::lang::get!(
            "Test files touched: :count.",
            count = touched.tests
        ));
    }
    said.push(match touched.collisions {
        0 => laravel::lang::get!("It does not collide with other open branches."),
        count => laravel::lang::get!("Open pull requests it collides with: :count.", count = count),
    });
    if touched.pending {
        said.push(laravel::lang::get!(
            "The files of some pull request are still being read."
        ));
    }
    said.join(" ")
}
