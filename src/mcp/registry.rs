use serde_json::{Value, json};

use super::validation::{check_rules, rule_fields};
use super::{Prompt, Resource, Tool};

/// The tool's rules are all ported, and every `inputSchema` property is either a rule field or
/// declared unvalidated, with nothing left over on either side.
fn check_tool(tool: &dyn Tool) -> Result<(), String> {
    check_rules(tool.rules())?;

    let schema = tool.input_schema();
    let mut properties: Vec<&str> = schema["properties"]
        .as_object()
        .map(|properties| properties.keys().map(String::as_str).collect())
        .unwrap_or_default();
    let mut declared = rule_fields(tool.rules());
    declared.extend(tool.unvalidated_properties());
    properties.sort_unstable();
    declared.sort_unstable();
    declared.dedup();

    if properties == declared {
        Ok(())
    } else {
        Err(format!(
            "inputSchema properties {properties:?} differ from rule fields and unvalidated properties {declared:?}"
        ))
    }
}

/// Everything the MCP server exposes, in the order it is listed.
pub struct Registry {
    tools: Vec<Box<dyn Tool>>,
    resources: Vec<Box<dyn Resource>>,
    prompts: Vec<Box<dyn Prompt>>,
}

impl Registry {
    /// # Panics
    ///
    /// When a tool's rules use a rule that is not ported, or its rule fields and unvalidated
    /// properties differ from its `inputSchema` properties: the application refuses to boot rather
    /// than fail on the first request that sends the field.
    pub fn new(tools: Vec<Box<dyn Tool>>, resources: Vec<Box<dyn Resource>>, prompts: Vec<Box<dyn Prompt>>) -> Self {
        for tool in &tools {
            if let Err(problem) = check_tool(tool.as_ref()) {
                panic!("MCP tool `{}`: {problem}", tool.name());
            }
        }

        Self {
            tools,
            resources,
            prompts,
        }
    }

    /// The `tools/list` entries, keys in the order `laravel/mcp` emits them.
    pub fn list_tools(&self) -> Vec<Value> {
        self.tools
            .iter()
            .map(|tool| {
                let mut schema = tool.input_schema();
                if let Some(schema) = schema.as_object_mut() {
                    schema.entry("properties").or_insert_with(|| json!({}));
                }

                json!({
                    "name": tool.name(),
                    "title": tool.title(),
                    "description": tool.description(),
                    "inputSchema": schema,
                    "annotations": {},
                })
            })
            .collect()
    }

    pub fn find(&self, name: &str) -> Option<&dyn Tool> {
        self.tools.iter().find(|tool| tool.name() == name).map(AsRef::as_ref)
    }

    pub fn list_resources(&self) -> Vec<Value> {
        self.resources
            .iter()
            .map(|resource| {
                json!({
                    "name": resource.name(),
                    "title": resource.title(),
                    "description": resource.description(),
                    "mimeType": resource.mime_type(),
                    "uri": resource.uri(),
                })
            })
            .collect()
    }

    pub fn find_resource(&self, uri: &str) -> Option<&dyn Resource> {
        self.resources
            .iter()
            .find(|resource| resource.uri() == uri)
            .map(AsRef::as_ref)
    }

    pub fn list_prompts(&self) -> Vec<Value> {
        self.prompts
            .iter()
            .map(|prompt| {
                let arguments: Vec<Value> = prompt
                    .arguments()
                    .iter()
                    .map(|argument| {
                        json!({
                            "name": argument.name,
                            "description": argument.description,
                            "required": argument.required,
                        })
                    })
                    .collect();

                json!({
                    "name": prompt.name(),
                    "title": prompt.title(),
                    "description": prompt.description(),
                    "arguments": arguments,
                })
            })
            .collect()
    }

    pub fn find_prompt(&self, name: &str) -> Option<&dyn Prompt> {
        self.prompts
            .iter()
            .find(|prompt| prompt.name() == name)
            .map(AsRef::as_ref)
    }
}
