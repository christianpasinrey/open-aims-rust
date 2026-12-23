//! The fork's `IssuesResources`: the links of an issue. The writes are the page's.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::lookup::{Guess, IDENTIFIER_RULE, Named, QUERY_RULE, named_issue, not_found_since_lookup};
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, php_trim, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::models::IssueResource;
use crate::modules::issues::resources::{remove, save_link};
use crate::modules::media::forms::LinkForm;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "List, add or remove the LINKS of an issue. Leave here, as soon as you have it, the \
     URL where a person can TRY the work (kind \"probar\"), the DESIGN artefacts (kind \"diseno\": mockups, \
     Figma, prototypes) and documents (kind \"documento\"): they show at the top of the issue page. Adding the \
     same url again updates it. `action`: \"list\", \"add\" (needs `name` and an http/https `url`) or \"remove\" \
     (pick the link by `resource` = its name, url or id from \"list\"). Files are uploaded and removed on the web \
     only. Find the issue by `identifier` (LAM-275); `query` (title words) only works for \"list\" and \"add\".";

const RULES: Rules = &[
    ("action", "required|in:list,add,remove"),
    ("identifier", IDENTIFIER_RULE),
    ("query", QUERY_RULE),
    ("name", "required_if:action,add|nullable|string|max:200"),
    ("url", "required_if:action,add|nullable|string|url:http,https|max:1024"),
    ("kind", "nullable|in:probar,diseno,documento"),
    ("resource", "required_if:action,remove|nullable|string|max:1024"),
];

pub struct IssuesResources;

#[async_trait]
impl Tool for IssuesResources {
    fn name(&self) -> &'static str {
        "issues-resources"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "action": {
                    "description": "\"list\", \"add\" or \"remove\".",
                    "enum": ["list", "add", "remove"],
                    "type": "string",
                },
                "identifier": {
                    "description": "Issue id (e.g. \"LAM-275\"). Required to remove.",
                    "type": "string",
                },
                "query": {
                    "description": "Words from the issue title (list/add only); several matches return a list to \
                                    choose from.",
                    "type": "string",
                },
                "name": { "description": "add: link title shown on the issue.", "type": "string" },
                "url": { "description": "add: http(s) URL.", "type": "string" },
                "kind": {
                    "description": "add: what it is for: \"probar\" (try the result), \"diseno\" (design \
                                    artefact), \"documento\".",
                    "enum": ["probar", "diseno", "documento"],
                    "type": "string",
                },
                "resource": {
                    "description": "remove: the link's name, url or id (from \"list\").",
                    "type": "string",
                },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["action"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_resources(ctx, &arguments).await)
    }
}

async fn issues_resources(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesResources, arguments)?;
    let named = named_issue(&ws, &args, Guess::Never).await?;
    let identifier = named.identifier();
    let gone = |error| not_found_since_lookup(error, || format!("Issue {identifier} not found."));
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();

    let summary = match text("action").as_str() {
        "add" => {
            let form = LinkForm {
                name: text("name"),
                url: text("url"),
            };
            let purpose = args.filled("kind").map(php_string);
            let link = save_link(&ws, &named.issue, form, purpose).await.map_err(gone)?;
            laravel::lang::get!("Link “:link” saved on :issue.", link = link.name, issue = named.label())
        }
        "remove" => {
            if named.by_title {
                return Err(ToolError::message(laravel::lang::get!(
                    "Nothing has been removed. The issue found is :issue: repeat with identifier: “:identifier”.",
                    issue = named.label(),
                    identifier = identifier
                )));
            }
            let link = link_to_remove(&ws, &named, php_trim(&text("resource"))).await?;
            remove(&ws, &named.issue, link.id).await.map_err(gone)?;
            laravel::lang::get!(
                "Link “:link” (:url) removed from :identifier.",
                link = link.name,
                url = link.url.unwrap_or_default(),
                identifier = identifier
            )
        }
        _ => String::new(),
    };

    let resources: Vec<Value> = resources_of(&ws, &named)
        .await?
        .iter()
        .map(|resource| {
            json!({
                "id": resource.id,
                "type": resource.kind,
                "kind": resource.purpose,
                "name": resource.name,
                "url": resource.url,
            })
        })
        .collect();
    let summary = if summary.is_empty() {
        laravel::lang::get!(
            "Resources of :identifier: :count.",
            identifier = identifier,
            count = resources.len()
        )
    } else {
        summary
    };
    Ok(json!({ "summary": summary, "identifier": identifier, "resources": resources }))
}

async fn resources_of(ws: &CurrentWorkspace, named: &Named) -> laravel::Result<Vec<IssueResource>> {
    ws.query::<IssueResource>()
        .filter(IssueResource::issue_id.eq(named.issue.id))
        .order_by(IssueResource::id)
        .get()
        .await
}

/// The one link `reference` names, by its name, URL or id.
async fn link_to_remove(ws: &CurrentWorkspace, named: &Named, reference: &str) -> Result<IssueResource, ToolError> {
    let all = resources_of(ws, named).await?;
    let listed = |resources: &[&IssueResource]| {
        resources
            .iter()
            .map(|resource| format!("#{} {}", resource.id, resource.name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let wanted = reference.to_lowercase();
    let matches: Vec<&IssueResource> = all
        .iter()
        .filter(|resource| {
            resource.id.to_string() == reference
                || resource.name.to_lowercase() == wanted
                || resource.url.as_deref() == Some(reference)
        })
        .collect();

    match matches.as_slice() {
        [] => Err(ToolError::message(laravel::lang::get!(
            ":identifier has no resource “:resource”. Resources: :resources.",
            identifier = named.identifier(),
            resource = reference,
            resources = listed(&all.iter().collect::<Vec<_>>())
        ))),
        [link] if link.kind == "link" => Ok((*link).clone()),
        [file] => Err(ToolError::message(laravel::lang::get!(
            "“:resource” is a file: files are removed on the web. Nothing has been removed.",
            resource = file.name
        ))),
        several => Err(ToolError::message(laravel::lang::get!(
            "Several resources match “:resource”: :resources. Repeat with resource = its id. Nothing has been removed.",
            resource = reference,
            resources = listed(several)
        ))),
    }
}
