use async_trait::async_trait;
use serde_json::{Value, json};

use laravel::db;

use super::fields::{price, small};
use super::named::{client_issues, dependencies, named_draft, package_among};
use super::present::{texts, told};
use crate::mcp::names::spelled;
use crate::mcp::validation::{Rules, php_trim, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::editor::{PackageData, change_issues, set_dependencies, set_issues, update_package};
use crate::modules::offers::lookup::packages_of;
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Change a package of a DRAFT offer. `package` is its title or its position in the offer (\"1\" = first, as listed by offers-get; NOT its id). Only what you pass changes: title, price (euros, \"1.250,50\"), description, lead_time_days. Tasks: `add_issues` / `remove_issues`, or `issues` to replace the whole list ([] empties it) — by identifier (\"ENG-12\") or title words, only tasks of the client's projects. `depends_on` REPLACES the dependency list ([] removes all): title, position in this offer, or \"2026-001 Title\" for another offer of the same client; cycles are refused. All or nothing. Returns the offer and a `summary`.";

const RULES: Rules = &[
    ("offer", "required|string|max:200"),
    ("package", "required|string|max:255"),
    ("title", "sometimes|required|string|max:200"),
    ("price", "sometimes|required|string|max:32"),
    ("description", "nullable|string|max:20000"),
    ("lead_time_days", "nullable|integer|min:0|max:3650"),
    ("issues", "nullable|array|max:200"),
    ("issues.*", "string|max:255"),
    ("add_issues", "nullable|array|max:200"),
    ("add_issues.*", "string|max:255"),
    ("remove_issues", "nullable|array|max:200"),
    ("remove_issues.*", "string|max:255"),
    ("depends_on", "nullable|array|max:50"),
    ("depends_on.*", "string|max:255"),
];

pub struct OffersPackagesUpdate;

#[async_trait]
impl Tool for OffersPackagesUpdate {
    fn name(&self) -> &'static str {
        "offers-packages-update"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
                "package": {"description": "Package title, or its 1-based position in the offer (not its id).", "type": "string"},
                "title": {"type": "string"},
                "price": {"description": "Euros before VAT: \"1250\", \"1.250,50\".", "type": "string"},
                "description": {"type": "string"},
                "lead_time_days": {"description": "Delivery time in days.", "type": "integer"},
                "issues": {"description": "Replace all: historias (preferred: a whole historia brings its tasks, and the client reads its client_summary) or tasks of the client's projects: \"ENG-12\" or title words. [] empties it.", "items": {"type": "string"}, "type": "array"},
                "add_issues": {"description": "Historias or tasks to add.", "items": {"type": "string"}, "type": "array"},
                "remove_issues": {"description": "Historias or tasks to take out.", "items": {"type": "string"}, "type": "array"},
                "depends_on": {"description": "Replace all dependencies: title, position in this offer, or \"2026-001 Title\". [] removes them.", "items": {"type": "string"}, "type": "array"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["offer", "package"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(offers_packages_update(ctx, &arguments)).await)
    }
}

async fn offers_packages_update(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let lists = ["issues", "add_issues", "remove_issues", "depends_on"];
    let arguments = spelled(
        arguments,
        &["offer", "package", "price", lists[0], lists[1], lists[2], lists[3]],
    );
    let args = validate(&OffersPackagesUpdate, &arguments)?;
    let offer = named_draft(&ws, &text_of(&args, "offer")).await?;
    let packages = packages_of(&ws, &offer).await?;
    let package = package_among(&offer, &packages, &text_of(&args, "package"))?;

    let sent = |name: &&str| args.present(name).is_some();
    let fields = ["title", "price", "description", "lead_time_days"].iter().any(sent);
    if !fields && !lists.iter().any(sent) {
        return Err(ToolError::message(laravel::lang::get!(
            "Nothing to change: pass title, price, description, lead_time_days, issues, add_issues, remove_issues or depends_on."
        )));
    }
    let (add, remove) = (texts(&args, "add_issues"), texts(&args, "remove_issues"));
    if sent(&"issues") && !(add.is_empty() && remove.is_empty()) {
        return Err(ToolError::message(laravel::lang::get!(
            "Use `issues` (the whole list) or `add_issues`/`remove_issues`, not both."
        )));
    }
    let data = PackageData {
        title: if sent(&"title") {
            php_trim(&text_of(&args, "title")).to_owned()
        } else {
            package.title.clone()
        },
        description: args
            .present("description")
            .map_or(package.description.clone(), text_or_null),
        price_cents: if sent(&"price") {
            price(&args)?
        } else {
            package.price_cents
        },
        lead_time_days: if sent(&"lead_time_days") {
            small(&args, "lead_time_days")
        } else {
            package.lead_time_days
        },
    };
    let whole = if sent(&"issues") {
        Some(client_issues(&ws, &offer, &texts(&args, "issues")).await?)
    } else {
        None
    };
    let add = client_issues(&ws, &offer, &add).await?;
    let remove = client_issues(&ws, &offer, &remove).await?;
    let needs = if sent(&"depends_on") {
        Some(dependencies(&ws, &offer, &texts(&args, "depends_on")).await?)
    } else {
        None
    };

    db::transaction(async |_| {
        if fields {
            update_package(&ws, &offer, package, data).await?;
        }
        if let Some(issues) = &whole {
            set_issues(&ws, &offer, package, issues).await?;
        }
        if !(add.is_empty() && remove.is_empty()) {
            change_issues(&ws, &offer, package, &add, &remove).await?;
        }
        if let Some(needs) = &needs {
            set_dependencies(&ws, &offer, package, needs).await?;
        }
        Ok(())
    })
    .await
    .map_err(ToolError::refusal)?;

    let offer = told(&ws, &offer).await?;
    Ok(json!({
        "summary": laravel::lang::get!(
            "Package updated in :number: :package.",
            number = offer.number,
            package = offer.package_text(package.id)
        ),
        "offer": offer,
    }))
}
