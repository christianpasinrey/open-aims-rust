use std::path::{Path, PathBuf};

use app::mcp::{McpContext, Prompt, PromptArgument, Registry, Resource, Tool, ToolOutput};
use app::models::User;
use async_trait::async_trait;
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use serde_json::Value;

struct Echo;

#[async_trait]
impl Tool for Echo {
    fn name(&self) -> &'static str {
        "echo"
    }

    fn description(&self) -> &'static str {
        "Echo the message back."
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": { "message": { "type": "string" } },
            "type": "object",
            "required": ["message"],
        })
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["message"]
    }

    async fn call(&self, ctx: &McpContext, args: Value) -> ToolOutput {
        match args["message"].as_str() {
            Some("fail") => ToolOutput::Error("Echo refused.".to_owned()),
            Some("json") => ToolOutput::Json(json!({ "user": ctx.user.email, "url": "a/b" })),
            Some(message) => ToolOutput::Text(message.to_owned()),
            None => ToolOutput::Error("message is required.".to_owned()),
        }
    }
}

struct Guide;

impl Resource for Guide {
    fn name(&self) -> &'static str {
        "fake-guide"
    }

    fn title(&self) -> &'static str {
        "Fake guide"
    }

    fn description(&self) -> &'static str {
        "A guide for tests."
    }

    fn uri(&self) -> &'static str {
        "aims://guides/fake"
    }

    fn mime_type(&self) -> &'static str {
        "text/markdown"
    }

    fn text(&self) -> String {
        "# Fake guide".to_owned()
    }
}

struct Greeting;

impl Prompt for Greeting {
    fn name(&self) -> &'static str {
        "greet"
    }

    fn title(&self) -> &'static str {
        "Greet someone"
    }

    fn description(&self) -> &'static str {
        "Write a greeting."
    }

    fn arguments(&self) -> Vec<PromptArgument> {
        vec![
            PromptArgument {
                name: "who",
                description: "Who to greet.",
                required: true,
            },
            PromptArgument {
                name: "tone",
                description: "Optional tone.",
                required: false,
            },
        ]
    }

    fn message(&self, arguments: &Value) -> String {
        format!("Say hello to {}.", arguments["who"].as_str().unwrap_or("<who>"))
    }
}

fn test_registry() -> Registry {
    Registry::new(vec![Box::new(Echo)], vec![Box::new(Guide)], vec![Box::new(Greeting)])
}

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/php")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));

    serde_json::from_str(&text).expect("fixture is JSON")
}

fn transport_case(name: &str) -> Value {
    fixture("mcp-transport.json")
        .as_array()
        .expect("transport fixture is a list")
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no transport case {name}"))
        .clone()
}

fn mcp(app: &Application, user: &User, body: impl Into<laravel::axum::body::Bytes>) -> TestRequest {
    app.post("/mcp")
        .acting_as(user)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(body)
}

fn rpc(app: &Application, user: &User, body: Value) -> TestRequest {
    mcp(app, user, body.to_string())
}

fn transport_body(case: &Value) -> String {
    match &case["request"]["body"] {
        Value::String(raw) => raw.clone(),
        json => json.to_string(),
    }
}

#[laravel::test]
async fn initialize_matches_the_php_fixture(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let case = transport_case("initialize");

    let response = mcp(&app, &user, transport_body(&case)).await;

    response
        .assert_status(200)
        .assert_header("content-type", "application/json");
    // The instructions name the fork's tools (phase 4): they have their own test.
    let without_instructions = |mut result: Value| {
        assert!(result["instructions"].take().is_string());
        result
    };
    assert_eq!(response.json()["jsonrpc"], case["response"]["body"]["jsonrpc"]);
    assert_eq!(response.json()["id"], case["response"]["body"]["id"]);
    assert_eq!(
        without_instructions(response.json()["result"].clone()),
        without_instructions(fixture("mcp-initialize.json"))
    );
    assert!(
        response.text().contains(r"aims:\/\/guides\/documentation"),
        "slashes are escaped like PHP's json_encode"
    );

    let session = response
        .header("mcp-session-id")
        .expect("initialize sends a session id");
    assert!(
        laravel::str::Uuid::parse_str(session).is_ok(),
        "session id {session} is a UUID"
    );

    Ok(())
}

#[laravel::test]
async fn initialize_rejects_unsupported_protocol_versions(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }),
    )
    .await;

    assert_eq!(
        response.json(),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": {
                "code": -32602,
                "message": "Unsupported protocol version",
                "data": { "supported": ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"], "requested": "1999-01-01" },
            },
        })
    );
    response.assert_header_missing("mcp-session-id");

    let old = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
    )
    .await;
    assert_eq!(old.json()["result"]["protocolVersion"], "2025-03-26");
    assert!(
        old.json()["result"].get("instructions").is_none(),
        "old protocol versions get no instructions"
    );

    Ok(())
}

#[laravel::test]
async fn ping_returns_empty_result(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })).await;

    response.assert_status(200);
    assert_eq!(response.json(), json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));
    assert!(
        response.text().contains(r#""result":{}"#),
        "an empty result is an object, not a list"
    );

    Ok(())
}

/// An assistant tries what the instructions name, so each name must be a tool.
#[laravel::test]
async fn the_instructions_name_only_tools_that_exist(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let started = mcp(&app, &user, transport_body(&transport_case("initialize"))).await;
    let instructions = started.json()["result"]["instructions"].as_str().unwrap().to_owned();
    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
    let listed = rpc(&app, &user, list).await.json();
    let tools: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();

    let families: Vec<&str> = tools.iter().filter_map(|tool| tool.split('-').next()).collect();
    let mut named = 0;
    for word in instructions.split(|c: char| !(c.is_ascii_lowercase() || matches!(c, '-' | '*'))) {
        if let Some(family) = word.strip_suffix('*') {
            assert!(tools.iter().any(|tool| tool.starts_with(family)), "{word}");
            named += 1;
        } else if word
            .split_once('-')
            .is_some_and(|(family, _)| families.contains(&family))
        {
            assert!(tools.contains(&word), "{word}");
            named += 1;
        }
    }
    assert!(named > 15, "{named}");
    Ok(())
}

#[laravel::test]
async fn tools_list_returns_registered_tools(app: Application) -> laravel::Result<()> {
    app.swap(test_registry());
    let user = User::factory().create().await?;

    let response = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await;

    assert_eq!(
        response.json(),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "tools": [{
                    "name": "echo",
                    "title": "Echo",
                    "description": "Echo the message back.",
                    "inputSchema": {
                        "properties": { "message": { "type": "string" } },
                        "type": "object",
                        "required": ["message"],
                    },
                    "annotations": {},
                }],
            },
        })
    );
    assert!(
        response.text().contains(
            r#"{"name":"echo","title":"Echo","description":"Echo the message back.","inputSchema":{"properties""#
        ),
        "keys keep PHP's order: {}",
        response.text()
    );

    Ok(())
}

#[laravel::test]
async fn tool_entries_have_the_php_shape() {
    let php = fixture("mcp-tools-list.json");
    let first = &php["tools"][0];
    let keys: Vec<&str> = first.as_object().unwrap().keys().map(String::as_str).collect();

    assert_eq!(keys, ["name", "title", "description", "inputSchema", "annotations"]);
    assert_eq!(
        test_registry().list_tools()[0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        keys
    );
}

#[laravel::test]
async fn tools_call_dispatches_and_wraps_output(app: Application) -> laravel::Result<()> {
    app.swap(test_registry());
    let user = User::factory().create().await?;

    let response = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "echo", "arguments": { "message": "hello" } } })).await;

    response.assert_status(200);
    let result = &response.json()["result"];
    assert_eq!(result["content"][0]["type"], "text");
    assert_eq!(result["content"][0]["text"], "hello");
    assert_ne!(result["isError"], json!(true));
    assert_eq!(
        *result,
        json!({ "content": [{ "type": "text", "text": "hello" }], "isError": false })
    );

    let json_output = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "echo", "arguments": { "message": "json" } } })).await;
    let text = json_output.json()["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        text,
        format!(r#"{{"user":"{}","url":"a/b"}}"#, user.email),
        "compact JSON with unescaped slashes, as PHP's Response::json"
    );

    Ok(())
}

#[laravel::test]
async fn tools_call_result_has_the_php_envelope() {
    let calls = fixture("mcp-calls.json");
    let success = calls
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["response"]["isError"] == false)
        .unwrap();
    let failure = calls
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["response"]["isError"] == true)
        .unwrap();

    for case in [success, failure] {
        let keys: Vec<&str> = case["response"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["content", "isError"]);
        assert_eq!(case["response"]["content"][0]["type"], "text");
    }
}

#[laravel::test]
async fn tool_error_sets_is_error(app: Application) -> laravel::Result<()> {
    app.swap(test_registry());
    let user = User::factory().create().await?;

    let response = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "echo", "arguments": { "message": "fail" } } })).await;

    response.assert_status(200);
    assert_eq!(
        response.json(),
        json!({ "jsonrpc": "2.0", "id": 5, "result": { "content": [{ "type": "text", "text": "Echo refused." }], "isError": true } })
    );

    Ok(())
}

#[laravel::test]
async fn unknown_tool_is_invalid_params(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let case = transport_case("tools_call_unknown_tool");

    let response = mcp(&app, &user, transport_body(&case)).await;

    response
        .assert_status(200)
        .assert_header("content-type", "application/json");
    assert_eq!(response.json()["error"]["code"], -32602);
    assert_eq!(response.json(), case["response"]["body"]);

    let missing = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {} }),
    )
    .await;
    assert_eq!(
        missing.json(),
        json!({ "jsonrpc": "2.0", "id": 9, "error": { "code": -32602, "message": "Missing [name] parameter." } })
    );

    Ok(())
}

#[laravel::test]
async fn unknown_method_is_method_not_found(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let case = transport_case("unknown_method");

    let response = mcp(&app, &user, transport_body(&case)).await;

    response
        .assert_status(200)
        .assert_header("content-type", "application/json");
    assert_eq!(response.json()["error"]["code"], -32601);
    assert_eq!(response.json(), case["response"]["body"]);

    Ok(())
}

#[laravel::test]
async fn malformed_json_is_parse_error(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let case = transport_case("malformed_json_body");

    let response = mcp(&app, &user, transport_body(&case)).await;

    response
        .assert_status(200)
        .assert_header("content-type", "application/json");
    assert_eq!(response.json()["error"]["code"], -32700);
    assert_eq!(response.json(), case["response"]["body"]);

    Ok(())
}

#[laravel::test]
async fn missing_jsonrpc_or_method_is_invalid(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let cases = [
        (
            json!({ "id": 1, "method": "ping" }),
            json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32600, "message": "Invalid Request: The [jsonrpc] member must be exactly [2.0]." } }),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": "a", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": "a", "error": { "code": -32600, "message": "Invalid Request: The [method] member is required and must be a string." } }),
        ),
        (
            json!({ "jsonrpc": "1.0", "method": "notifications/initialized" }),
            json!({ "jsonrpc": "2.0", "error": { "code": -32600, "message": "Invalid Request: Invalid JSON-RPC version. Must be \"2.0\"." } }),
        ),
        (
            json!({ "jsonrpc": "2.0", "method": 5 }),
            json!({ "jsonrpc": "2.0", "error": { "code": -32600, "message": "Invalid Request: Invalid or missing \"method\". Must be a string." } }),
        ),
    ];

    for (body, expected) in cases {
        let response = rpc(&app, &user, body).await;
        response.assert_status(200);
        assert_eq!(response.json(), expected);
    }

    Ok(())
}

#[laravel::test]
async fn notification_without_id_returns_202(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let case = transport_case("notification_initialized");

    let response = mcp(&app, &user, transport_body(&case)).await;

    response
        .assert_status(202)
        .assert_header("content-type", "application/json");
    assert_eq!(response.text(), "");
    assert_eq!(case["response"]["body"], "");

    Ok(())
}

#[laravel::test]
async fn request_with_null_id_is_a_notification(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let response = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": null, "method": "ping" })).await;

    response.assert_status(202);
    assert_eq!(response.text(), "");

    Ok(())
}

#[laravel::test]
async fn ids_are_echoed_with_their_type(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let string_id = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": "abc-1", "method": "ping" }),
    )
    .await;
    assert_eq!(
        string_id.json(),
        json!({ "jsonrpc": "2.0", "id": "abc-1", "result": {} })
    );

    let numeric_string = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": "7", "method": "ping" })).await;
    assert_eq!(numeric_string.json()["id"], json!("7"));

    let number = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": 42, "method": "ping" })).await;
    assert_eq!(number.json()["id"], json!(42));

    let invalid = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": true, "method": "ping" })).await;
    assert_eq!(
        invalid.json(),
        json!({ "jsonrpc": "2.0", "error": { "code": -32600, "message": "Invalid Request: The [id] member must be a string, number." } })
    );

    Ok(())
}

#[laravel::test]
async fn batch_requests_behave_like_php(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let expected = json!({ "jsonrpc": "2.0", "error": { "code": -32600, "message": "Invalid Request: Invalid JSON-RPC version. Must be \"2.0\"." } });

    let batch = rpc(
        &app,
        &user,
        json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }, { "jsonrpc": "2.0", "id": 2, "method": "ping" }]),
    )
    .await;
    batch.assert_status(200);
    assert_eq!(batch.json(), expected);

    let empty = rpc(&app, &user, json!([])).await;
    assert_eq!(empty.json(), expected);

    let scalar = mcp(&app, &user, "\"ping\"").await;
    scalar.assert_status(200);
    assert_eq!(
        scalar.json(),
        json!({ "jsonrpc": "2.0", "error": { "code": -32603, "message": "Something went wrong while processing the request." } })
    );

    Ok(())
}

#[laravel::test]
async fn resources_list_and_read(app: Application) -> laravel::Result<()> {
    app.swap(test_registry());
    let user = User::factory().create().await?;

    let list = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }),
    )
    .await;
    assert_eq!(
        list.json()["result"],
        json!({ "resources": [{ "name": "fake-guide", "title": "Fake guide", "description": "A guide for tests.", "mimeType": "text/markdown", "uri": "aims://guides/fake" }] })
    );
    let php_keys: Vec<String> = fixture("mcp-resources-list.json")["resources"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let keys: Vec<String> = list.json()["result"]["resources"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, php_keys);

    let read = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/read", "params": { "uri": "aims://guides/fake" } }),
    )
    .await;
    assert_eq!(
        read.json(),
        json!({ "jsonrpc": "2.0", "id": 2, "result": { "contents": [{ "text": "# Fake guide", "uri": "aims://guides/fake", "mimeType": "text/markdown" }] } })
    );

    let missing = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": { "uri": "aims://nope" } }),
    )
    .await;
    assert_eq!(
        missing.json(),
        json!({ "jsonrpc": "2.0", "id": 3, "error": { "code": -32002, "message": "Resource [aims://nope] not found." } })
    );

    let no_uri = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/read" }),
    )
    .await;
    assert_eq!(
        no_uri.json(),
        json!({ "jsonrpc": "2.0", "id": 4, "error": { "code": -32002, "message": "Missing [uri] parameter." } })
    );

    let templates = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/templates/list" }),
    )
    .await;
    assert_eq!(templates.json()["result"], json!({ "resourceTemplates": [] }));

    Ok(())
}

#[laravel::test]
async fn prompts_list_and_get(app: Application) -> laravel::Result<()> {
    app.swap(test_registry());
    let user = User::factory().create().await?;

    let list = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "prompts/list" }),
    )
    .await;
    assert_eq!(
        list.json()["result"],
        json!({ "prompts": [{
            "name": "greet",
            "title": "Greet someone",
            "description": "Write a greeting.",
            "arguments": [
                { "name": "who", "description": "Who to greet.", "required": true },
                { "name": "tone", "description": "Optional tone.", "required": false },
            ],
        }] })
    );
    let php = fixture("mcp-prompts-list.json");
    let php_keys: Vec<String> = php["prompts"][0].as_object().unwrap().keys().cloned().collect();
    let keys: Vec<String> = list.json()["result"]["prompts"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, php_keys);
    let php_argument_keys: Vec<String> = php["prompts"][0]["arguments"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let argument_keys: Vec<String> = list.json()["result"]["prompts"][0]["arguments"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(argument_keys, php_argument_keys);

    let get = rpc(&app, &user, json!({ "jsonrpc": "2.0", "id": 2, "method": "prompts/get", "params": { "name": "greet", "arguments": { "who": "Ada" } } })).await;
    assert_eq!(
        get.json(),
        json!({ "jsonrpc": "2.0", "id": 2, "result": {
            "description": "Write a greeting.",
            "messages": [{ "role": "user", "content": { "type": "text", "text": "Say hello to Ada." } }],
        } })
    );

    let missing = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": { "name": "nope" } }),
    )
    .await;
    assert_eq!(
        missing.json(),
        json!({ "jsonrpc": "2.0", "id": 3, "error": { "code": -32602, "message": "Prompt [nope] not found." } })
    );

    let completion = rpc(
        &app,
        &user,
        json!({ "jsonrpc": "2.0", "id": 4, "method": "completion/complete", "params": {} }),
    )
    .await;
    assert_eq!(
        completion.json(),
        json!({ "jsonrpc": "2.0", "id": 4, "error": { "code": -32601, "message": "Server does not support completions capability." } })
    );

    Ok(())
}

#[laravel::test]
async fn guests_get_the_php_401(app: Application) {
    for name in ["post_without_authorization", "post_invalid_bearer_token"] {
        let case = transport_case(name);
        let mut request = app.post("/mcp").body(transport_body(&case));
        for (header, value) in case["request"]["headers"].as_object().unwrap() {
            request = request.header(header, value.as_str().unwrap());
        }

        let response = request.await;

        response
            .assert_status(401)
            .assert_header("content-type", "application/json");
        assert_eq!(response.json(), case["response"]["body"]);
    }
}

#[laravel::test]
async fn get_and_delete_are_405(app: Application) {
    let get = transport_case("get");
    let response = app
        .get("/mcp")
        .header("accept", "application/json, text/event-stream")
        .await;
    response
        .assert_status(405)
        .assert_header("allow", get["response"]["headers"]["allow"].as_str().unwrap())
        .assert_header(
            "content-type",
            get["response"]["headers"]["content-type"].as_str().unwrap(),
        );
    assert_eq!(response.text(), "");

    let delete = transport_case("delete");
    let response = app.delete("/mcp").header("accept", "application/json").await;
    response
        .assert_status(405)
        .assert_header("allow", delete["response"]["headers"]["allow"].as_str().unwrap())
        .assert_header(
            "content-type",
            delete["response"]["headers"]["content-type"].as_str().unwrap(),
        );
    assert_eq!(response.text(), "");
}

#[laravel::test]
fn mcp_module_does_not_import_modules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    assert!(!files.is_empty(), "src/mcp has Rust files");

    let offenders: Vec<String> = files
        .iter()
        .filter(|file| {
            let source = std::fs::read_to_string(file).unwrap();
            source.contains("crate::modules") || source.contains("app::modules")
        })
        .map(|file| file.display().to_string())
        .collect();

    assert!(
        offenders.is_empty(),
        "src/mcp must not import crate::modules: {offenders:?}"
    );
}

fn collect_rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}
