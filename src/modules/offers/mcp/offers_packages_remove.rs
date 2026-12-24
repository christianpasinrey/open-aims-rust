use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::{named_draft, package_among};
use super::present::{numbers_of, told};
use crate::mcp::names::{listed, spelled};
use crate::mcp::validation::{Rules, confirmed, text_of, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::offers::editor::remove_package;
use crate::modules::offers::lookup::packages_of;
use crate::modules::offers::models::{OfferPackage, OfferPackageDependency};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Delete a package from a DRAFT offer (for good; its tasks stay, they are just no longer in it). Two steps: a call without `confirm: true` deletes NOTHING and says which package would go and which packages depend on it — read it back to the user and ask; then call again with `confirm: true`. `package` is its title or its 1-based position in the offer (not its id).";

const RULES: Rules = &[
    ("offer", "required|string|max:200"),
    ("package", "required|string|max:255"),
    ("confirm", "sometimes|boolean"),
];

pub struct OffersPackagesRemove;

#[async_trait]
impl Tool for OffersPackagesRemove {
    fn name(&self) -> &'static str {
        "offers-packages-remove"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "offer": {"description": "Offer number (\"2026-001\"), words of its title, or its id.", "type": "string"},
                "package": {"description": "Package title, or its 1-based position in the offer (not its id).", "type": "string"},
                "confirm": {"description": "true only after the user confirmed the package read back by a first call without it.", "type": "boolean"},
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
        ToolError::output(Box::pin(offers_packages_remove(ctx, &arguments)).await)
    }
}

async fn offers_packages_remove(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let arguments = spelled(arguments, &["offer", "package"]);
    let args = validate(&OffersPackagesRemove, &arguments)?;
    let offer = named_draft(&ws, &text_of(&args, "offer")).await?;
    let packages = packages_of(&ws, &offer).await?;
    let package = package_among(&offer, &packages, &text_of(&args, "package"))?;
    let text = told(&ws, &offer).await?.package_text(package.id);

    if !confirmed(&args) {
        let dependents = ws
            .query::<OfferPackageDependency>()
            .filter(OfferPackageDependency::depends_on_package_id.eq(package.id))
            .pluck(OfferPackageDependency::offer_package_id)
            .await?;
        let dependents = ws
            .query::<OfferPackage>()
            .filter(OfferPackage::id.is_in(dependents))
            .order_by(OfferPackage::id)
            .get()
            .await?;
        let numbers = numbers_of(&ws, &dependents).await?;
        let mut message = laravel::lang::get!(
            "Nothing has been deleted. Package :package of offer :number would be deleted.",
            package = text,
            number = offer.number
        );
        if !dependents.is_empty() {
            message.push(' ');
            message += &laravel::lang::get!(
                "These would no longer depend on it: :packages.",
                packages = listed(dependents.iter().map(|package| {
                    let number = numbers.get(&package.offer_id).map_or("", String::as_str);
                    format!("«{}» ({number})", package.title)
                }))
            );
        }
        message.push(' ');
        message += &laravel::lang::get!("Confirm it with the user and repeat with confirm: true.");
        return Err(ToolError::message(message));
    }

    remove_package(&ws, &offer, package).await.map_err(ToolError::refusal)?;
    let offer = told(&ws, &offer).await?;
    Ok(json!({
        "summary": laravel::lang::choice!(
            offer.packages.len(),
            "Package :package deleted from offer :number. :count package left.",
            "Package :package deleted from offer :number. :count packages left.",
            package = text,
            number = offer.number
        ),
        "offer": offer,
    }))
}
