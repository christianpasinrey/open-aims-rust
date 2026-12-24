use async_trait::async_trait;
use serde_json::{Value, json};

use laravel::db;

use super::fields::{price, small};
use super::named::{client_issues, dependencies, named_draft};
use super::present::{texts, told};
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, php_trim, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::editor::{PackageData, add_package, set_dependencies, set_issues};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Add a package to a DRAFT offer: a block of work the client accepts or rejects on its own. `price` is euros before VAT as said in Spain (\"1250\", \"1.250,50\"). Optional `issues`: tasks of THAT client's projects, by identifier (\"ENG-12\") or title words; a task already in another live package is refused. Optional `depends_on`: packages of the same client that must be done first — title, position in this offer (\"1\"), or \"2026-001 Title\" for another offer. All or nothing: any bad reference writes nothing. A package needs at least one task before the offer can be sent. Returns the offer and a `summary`.";

const RULES: Rules = &[
    ("offer", "required|string|max:200"),
    ("title", "required|string|max:200"),
    ("price", "required|string|max:32"),
    ("description", "nullable|string|max:20000"),
    ("lead_time_days", "nullable|integer|min:0|max:3650"),
    ("issues", "nullable|array|max:200"),
    ("issues.*", "string|max:255"),
    ("depends_on", "nullable|array|max:50"),
    ("depends_on.*", "string|max:255"),
];

pub struct OffersPackagesAdd;

#[async_trait]
impl Tool for OffersPackagesAdd {
    fn name(&self) -> &'static str {
        "offers-packages-add"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
                "title": {"description": "Package title the client sees.", "type": "string"},
                "price": {"description": "Euros before VAT: \"1250\", \"1.250,50\".", "type": "string"},
                "description": {"description": "What the package includes (markdown).", "type": "string"},
                "lead_time_days": {"description": "Delivery time in days.", "type": "integer"},
                "issues": {"description": "Historias (preferred: a whole historia brings its tasks, and the client reads its client_summary) or tasks of the client's projects: \"ENG-12\" or title words.", "items": {"type": "string"}, "type": "array"},
                "depends_on": {"description": "Packages that must be done first: title, position in this offer, or \"2026-001 Title\".", "items": {"type": "string"}, "type": "array"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["offer", "title", "price"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(offers_packages_add(ctx, &arguments)).await)
    }
}

async fn offers_packages_add(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["offer", "price", "issues", "depends_on"]);
    let args = validate(&OffersPackagesAdd, &arguments)?;
    let offer = named_draft(&ws, &text_of(&args, "offer")).await?;
    let data = PackageData {
        title: php_trim(&text_of(&args, "title")).to_owned(),
        description: args.get("description").and_then(text_or_null),
        price_cents: price(&args)?,
        lead_time_days: small(&args, "lead_time_days"),
    };
    let issues = client_issues(&ws, &offer, &texts(&args, "issues")).await?;
    let needs = dependencies(&ws, &offer, &texts(&args, "depends_on")).await?;

    let package = db::transaction(async |_| {
        let package = add_package(&ws, &offer, data).await?;
        set_issues(&ws, &offer, &package, &issues).await?;
        set_dependencies(&ws, &offer, &package, &needs).await?;
        Ok(package)
    })
    .await
    .map_err(ToolError::refusal)?;

    let offer = told(&ws, &offer).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Package :package added to offer :number.",
            package = offer.package_text(package.id),
            number = offer.number
        ),
        "offer": offer,
    }))
}
