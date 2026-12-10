//! The published MCP contract: every tool the production registry lists must equal its entry in
//! `tests/fixtures/php/mcp-tools-list.json` (name, title, description, input schema, annotations),
//! and keep PHP's relative order.

mod support;

use app::models::User;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::mcp::{fixture, keys};

async fn listed_tools(app: &Application) -> laravel::Result<Vec<Value>> {
    let user = User::factory().create().await?;
    let response = app
        .post("/mcp")
        .acting_as(&user)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .await;
    response.assert_status(200);

    Ok(response.json()["result"]["tools"]
        .as_array()
        .expect("a tool list")
        .clone())
}

fn php_tools() -> Vec<Value> {
    fixture("mcp-tools-list.json")["tools"]
        .as_array()
        .expect("the PHP tool list")
        .clone()
}

fn name(tool: &Value) -> &str {
    tool["name"].as_str().expect("a tool name")
}

#[laravel::test]
async fn ported_tools_match_the_php_contract(app: Application) -> laravel::Result<()> {
    let php = php_tools();
    let ported = listed_tools(&app).await?;

    for tool in &ported {
        let Some(expected) = php.iter().find(|entry| name(entry) == name(tool)) else {
            panic!(
                "`{}` is not a PHP tool: the registry may only publish the PHP contract",
                name(tool)
            );
        };
        assert_eq!(tool, expected, "`{}` differs from the PHP contract", name(tool));
        assert_eq!(keys(tool), keys(expected), "`{}`: key order", name(tool));
        assert_eq!(
            keys(&tool["inputSchema"]),
            keys(&expected["inputSchema"]),
            "`{}`: inputSchema key order",
            name(tool)
        );
        assert_eq!(
            keys(&tool["inputSchema"]["properties"]),
            keys(&expected["inputSchema"]["properties"]),
            "`{}`: property order",
            name(tool)
        );
    }

    let missing: Vec<&str> = php
        .iter()
        .map(name)
        .filter(|php_name| !ported.iter().any(|tool| name(tool) == *php_name))
        .collect();
    println!(
        "MCP contract: {} of {} PHP tools ported; {} still missing: {}",
        ported.len(),
        php.len(),
        missing.len(),
        missing.join(", ")
    );
    Ok(())
}

/// Clients show tools in the order they are listed.
#[laravel::test]
async fn tools_list_order_matches_php_for_ported_tools(app: Application) -> laravel::Result<()> {
    let ported: Vec<String> = listed_tools(&app)
        .await?
        .iter()
        .map(|tool| name(tool).to_owned())
        .collect();
    let php_order: Vec<String> = php_tools()
        .iter()
        .map(|tool| name(tool).to_owned())
        .filter(|php_name| ported.contains(php_name))
        .collect();

    assert!(!ported.is_empty(), "the production registry lists tools");
    assert_eq!(ported, php_order);
    Ok(())
}
