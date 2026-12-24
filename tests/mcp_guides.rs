//! The MCP server's guides and prompts, word for word against PHP. Ports `ServerPrimitivesTest.php`.

mod support;

use app::models::User;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::fixture;
use support::user_in_workspace;

async fn rpc(app: &Application, user: &User, method: &str, params: Value) -> Value {
    let response = app
        .post("/mcp")
        .acting_as(user)
        .header("accept", "application/json, text/event-stream")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
        .await;
    response.assert_ok();
    response.json()["result"].clone()
}

fn assert_same(actual: &Value, expected: &Value, what: &str) {
    assert_eq!(
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap(),
        "{what}"
    );
}

const DOCUMENTATION: &str = "aims://guides/documentation";

/// The guides that send to the change map of HaTRuM's fork (D160).
const FROM_THE_FORK: [&str; 2] = [DOCUMENTATION, "aims://guides/graphs"];

#[laravel::test]
async fn the_lists_match_php(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;

    let mut resources = rpc(&app, &user, "resources/list", json!({})).await;
    let mut expected = fixture("mcp-resources-list.json");
    for list in [&mut resources, &mut expected] {
        for resource in list["resources"].as_array_mut().unwrap() {
            if FROM_THE_FORK.contains(&resource["uri"].as_str().unwrap()) {
                resource.as_object_mut().unwrap().shift_remove("description");
            }
        }
    }
    assert_same(&resources, &expected, "resources/list");
    let prompts = rpc(&app, &user, "prompts/list", json!({})).await;
    assert_same(&prompts, &fixture("mcp-prompts-list.json"), "prompts/list");

    Ok(())
}

#[laravel::test]
async fn every_guide_reads_as_in_php(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let documents = fixture("mcp-guides-and-prompts.json");
    let guides = documents["resources"].as_array().unwrap();
    assert_eq!(guides.len(), 4);

    for guide in guides {
        let actual = rpc(&app, &user, "resources/read", json!({ "uri": guide["uri"] })).await;
        if guide["uri"] == DOCUMENTATION {
            let text = actual["contents"][0]["text"].as_str().unwrap();
            assert!(text.contains("the change map draws itself"), "{text}");
            continue;
        }
        assert_same(&actual, &guide["result"], guide["uri"].as_str().unwrap());
    }

    Ok(())
}

#[laravel::test]
async fn every_prompt_renders_as_in_php(app: Application) -> laravel::Result<()> {
    let user = user_in_workspace().await?;
    let documents = fixture("mcp-guides-and-prompts.json");
    let prompts = documents["prompts"].as_array().unwrap();
    assert_eq!(prompts.len(), 7);

    for prompt in prompts {
        let actual = rpc(
            &app,
            &user,
            "prompts/get",
            json!({ "name": prompt["name"], "arguments": prompt["arguments"] }),
        )
        .await;
        assert_same(
            &actual,
            &prompt["result"],
            &format!("{} {}", prompt["name"], prompt["arguments"]),
        );
    }

    Ok(())
}
