//! What the tools that keep the links of an issue, a sprint or a project share: finding the one a
//! person names.

use serde_json::{Value, json};

use crate::mcp::ToolError;
use crate::mcp::names::listed;

/// A row of `issue_resources`, `cycle_resources` or `project_resources`.
pub(crate) struct Resource {
    pub id: u64,
    pub kind: String,
    pub name: String,
    pub url: Option<String>,
}

impl Resource {
    pub fn json(&self) -> Value {
        json!({ "id": self.id, "type": self.kind, "name": self.name, "url": self.url })
    }

    /// Files are removed on the web, where they can be seen first.
    pub fn require_link(&self) -> Result<(), ToolError> {
        if self.kind == "link" {
            return Ok(());
        }
        Err(ToolError::message(laravel::lang::get!(
            "“:resource” is a file: files are removed on the web. Nothing has been removed.",
            resource = self.name
        )))
    }
}

/// The one resource of `owner` that `reference` names, by its name, URL or id.
pub(crate) fn named_resource<'a>(all: &'a [Resource], reference: &str, owner: &str) -> Result<&'a Resource, ToolError> {
    let wanted = reference.to_lowercase();
    let matches: Vec<&Resource> = all
        .iter()
        .filter(|resource| {
            resource.id.to_string() == reference
                || resource.name.to_lowercase() == wanted
                || resource.url.as_deref() == Some(reference)
        })
        .collect();
    let describe = |resource: &Resource| format!("#{} {}", resource.id, resource.name);
    match matches.as_slice() {
        [one] => Ok(one),
        [] => Err(ToolError::message(laravel::lang::get!(
            ":owner has no resource “:resource”. Resources: :resources.",
            owner = owner,
            resource = reference,
            resources = listed(all.iter().map(describe))
        ))),
        several => Err(ToolError::message(laravel::lang::get!(
            "Several resources match “:resource”: :resources. Repeat with resource = its id. Nothing has been removed.",
            resource = reference,
            resources = listed(several.iter().map(|resource| describe(resource)))
        ))),
    }
}
