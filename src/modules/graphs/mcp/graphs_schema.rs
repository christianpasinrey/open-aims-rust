//! PHP: `App\Modules\Graphs\Mcp\Tools\GraphsSchema`. No workspace: the schema is the same for all.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::graphs::schema;

const DESCRIPTION: &str = "Explains the graph schema. Call it before building a graph: required \
     and optional fields per level (graph, reference, function, resource, edge), the canonical \
     key format, every vocabulary value with its meaning (stages, contexts, roles, changes, \
     class types, visibilities, side effects, resource types, relations with direction), limits, \
     and a complete payload that graphs-attach accepts as is. Pass topic to get only one part: \
     graph, reference, function, resource, edge, keys, vocabulary, relations, example.";

const RULES: Rules = &[(
    "topic",
    "nullable|string|in:all,graph,reference,function,resource,edge,keys,vocabulary,relations,example",
)];

pub struct GraphsSchema;

#[async_trait]
impl Tool for GraphsSchema {
    fn name(&self) -> &'static str {
        "graphs-schema"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "topic": {
                    "description": "all (default) | graph | reference | function | resource | edge | keys \
                         | vocabulary | relations | example",
                    "type": "string",
                },
            },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    async fn call(&self, _ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(graphs_schema(&arguments))
    }
}

fn graphs_schema(arguments: &Value) -> Result<Value, ToolError> {
    let args = validate(&GraphsSchema, arguments)?;
    // PHP: `$data['topic'] ?? 'all'`; a blank topic passes `nullable` and answers every part.
    let topic = args.get("topic").map_or_else(|| "all".to_owned(), php_string);
    Ok(schema::topic(&topic))
}
