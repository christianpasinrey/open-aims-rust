//! The published MCP contract: every tool the production registry lists must equal its entry in
//! `tests/fixtures/php/mcp-tools-list.json` (name, title, description, input schema, annotations),
//! and keep PHP's relative order. Its schema, its rules and the fixture's arguments must agree.

mod support;

use std::panic::catch_unwind;

use app::mcp::validation::{Rules, validate};
use app::mcp::{McpContext, Registry, Tool, ToolError, ToolOutput};
use app::models::User;
use async_trait::async_trait;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::mcp::{call_cases, fixture, keys};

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

/// The tools whose description is not PHP's any more, and a sentence only the new one has.
const REDESCRIBED: [(&str, &str); 1] = [("inbox-list", "The caller's own changes never appear.")];

/// Tools whose arguments the fork extends (ruling D138). What PHP's callers send still works: every
/// argument keeps its name and type, and nothing new is required.
const EXTENDED: [&str; 9] = [
    "cycles-get",
    "issues-archive",
    "issues-comment",
    "issues-create",
    "issues-delete",
    "issues-get",
    "issues-start",
    "issues-transition",
    "issues-update",
];

/// Tools PHP does not have.
const FROM_THE_FORK: [&str; 61] = [
    "agents-list",
    "agents-queue-order",
    "backlog-reorder",
    "briefing",
    "changes-map",
    "clients-create",
    "clients-invite",
    "clients-list",
    "clients-revoke-contact",
    "clients-update",
    "cycles-close",
    "cycles-resources",
    "cycles-update",
    "decisions-record",
    "ideas-decide",
    "ideas-list",
    "ideas-propose",
    "initiatives-projects",
    "initiatives-update",
    "issues-ask",
    "issues-changes",
    "issues-handoff",
    "issues-next",
    "issues-resources",
    "issues-submit",
    "labels-delete",
    "labels-update",
    "metrics-get",
    "milestones-update",
    "offers-create",
    "offers-deck-get",
    "offers-deck-save",
    "offers-get",
    "offers-list",
    "offers-packages-add",
    "offers-packages-add-sprint",
    "offers-packages-remove",
    "offers-packages-update",
    "offers-send",
    "offers-update",
    "plan-get",
    "plan-reorder",
    "projects-delete",
    "projects-labels",
    "projects-members",
    "projects-resources",
    "projects-restore",
    "projects-trash",
    "questions-answer",
    "questions-list",
    "reviews-decide",
    "reviews-list",
    "stories-save",
    "teams-members",
    "teams-update",
    "variants-create",
    "views-delete",
    "views-save",
    "workspace-invite",
    "workspace-requests",
    "workspace-update",
];

fn assert_still_takes_what_php_takes(tool: &Value, php: &Value) {
    let (schema, php_schema) = (&tool["inputSchema"], &php["inputSchema"]);
    for (property, php_property) in php_schema["properties"].as_object().unwrap() {
        assert_eq!(
            schema["properties"][property]["type"],
            php_property["type"],
            "`{}`: `{property}`",
            name(tool)
        );
    }
    for required in schema["required"].as_array().into_iter().flatten() {
        assert!(
            php_schema["required"].as_array().unwrap().contains(required),
            "`{}` requires {required}",
            name(tool)
        );
    }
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
        if FROM_THE_FORK.contains(&name(tool)) {
            assert!(
                !php.iter().any(|entry| name(entry) == name(tool)),
                "`{}` is PHP's",
                name(tool)
            );
            continue;
        }
        let Some(expected) = php.iter().find(|entry| name(entry) == name(tool)) else {
            panic!(
                "`{}` is not a PHP tool: the registry may only publish the PHP contract",
                name(tool)
            );
        };
        if EXTENDED.contains(&name(tool)) {
            assert_still_takes_what_php_takes(tool, expected);
            continue;
        }
        let mut expected = expected.clone();
        if let Some((_, sentence)) = REDESCRIBED.iter().find(|(redescribed, _)| *redescribed == name(tool)) {
            assert!(
                tool["description"].as_str().unwrap().contains(sentence),
                "`{}`: {}",
                name(tool),
                tool["description"]
            );
            expected["description"] = tool["description"].clone();
        }
        if name(tool) == "cycles-create" {
            // A sprint without a name is "Sprint N", on the page too (ruling D134).
            expected = serde_json::from_str(&expected.to_string().replace("Cycle N", "Sprint N")).unwrap();
        }
        let expected = &expected;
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

/// Phase 3's twelve tools (task 3.9's five, task 3.10's seven) are all published, in PHP's order, and
/// each equals PHP's entry (`ported_tools_match_the_php_contract` compares the entries).
#[laravel::test]
async fn the_twelve_phase_3_tools_are_listed_in_php_order(app: Application) -> laravel::Result<()> {
    const PHASE_3: [&str; 12] = [
        "cycles-list",
        "cycles-get",
        "cycles-create",
        "initiatives-list",
        "initiatives-create",
        "projects-list",
        "projects-get",
        "projects-create",
        "projects-update",
        "projects-add-milestone",
        "views-list",
        "board-overview",
    ];
    let listed: Vec<String> = listed_tools(&app)
        .await?
        .iter()
        .map(|tool| name(tool).to_owned())
        .filter(|tool| PHASE_3.contains(&tool.as_str()))
        .collect();
    assert_eq!(listed, PHASE_3);
    let php: Vec<String> = php_tools()
        .iter()
        .map(|tool| name(tool).to_owned())
        .filter(|tool| PHASE_3.contains(&tool.as_str()))
        .collect();
    assert_eq!(php, PHASE_3, "PHP lists them in this order");
    Ok(())
}

/// Clients show tools in the order they are listed.
#[laravel::test]
async fn tools_list_order_matches_php_for_ported_tools(app: Application) -> laravel::Result<()> {
    let ported: Vec<String> = listed_tools(&app)
        .await?
        .iter()
        .map(|tool| name(tool).to_owned())
        .filter(|tool| !FROM_THE_FORK.contains(&tool.as_str()))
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

// ---------------------------------------------------------------------------------------------
// Schema, rules and fixture arguments agree, for every registered tool.

/// A tool for the registry's own checks: its schema has the properties `title` and `slug`.
struct Probe {
    rules: Rules,
    unvalidated: &'static [&'static str],
}

#[async_trait]
impl Tool for Probe {
    fn name(&self) -> &'static str {
        "probe"
    }

    fn description(&self) -> &'static str {
        "A probe."
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": { "title": { "type": "string" }, "slug": { "type": "string" } },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        self.rules
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        self.unvalidated
    }

    async fn call(&self, _ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(validate(self, &arguments).map(|_| json!({})))
    }
}

fn registry_with(probe: Probe) -> std::thread::Result<Registry> {
    catch_unwind(move || Registry::new(vec![Box::new(probe)], Vec::new(), Vec::new()))
}

/// An unported rule stops the registry (so the application) from being built, before any request
/// could send the field.
#[test]
fn registry_refuses_a_tool_with_an_unported_rule() {
    let refused = registry_with(Probe {
        rules: &[("title", "required|string"), ("slug", "nullable|email")],
        unvalidated: &[],
    });
    assert!(refused.is_err());

    let accepted = registry_with(Probe {
        rules: &[("title", "required|string")],
        unvalidated: &["slug"],
    });
    assert!(accepted.is_ok());
}

/// A rule field the schema does not publish, or a property no rule or declaration covers, is a
/// misspelling somewhere: the registry refuses it.
#[test]
fn registry_refuses_rules_that_differ_from_the_schema() {
    for (rules, unvalidated) in [
        (&[("titel", "required|string")][..], &["slug"][..]),
        (&[("title", "required|string")][..], &[][..]),
        (
            &[("title", "required|string"), ("extra", "nullable|string")][..],
            &["slug"][..],
        ),
    ] {
        let refused = registry_with(Probe { rules, unvalidated });
        assert!(refused.is_err(), "{rules:?} + {unvalidated:?}");
    }
}

/// The production registry passes the same checks (it is built when the application boots).
#[test]
fn production_tools_declare_exactly_their_schema_properties() {
    let registry = app::mcp_registry();
    assert!(!registry.list_tools().is_empty());
}

/// Arguments PHP's tool logic accepted although they do not fit the published `inputSchema`, each
/// with why. "Accepted" means no JSON-RPC error and no Laravel validation refusal: an answer the
/// tool gives itself (`isError: true` from its own checks) counts.
const LENIENT: &[(&str, &str)] = &[
    ("issues_delete_confirm_zero", "Laravel's `boolean` takes 0"),
    (
        "workspaces_create_without_a_name",
        "no validator: the tool itself answers `name is required.`",
    ),
    (
        "teams_create_numeric_key",
        "teams-create runs no Validator: a key that is not a string is ignored and generated",
    ),
    (
        "teams_create_missing_name",
        "teams-create runs no Validator: a missing name reaches its own check, 'name is required.'",
    ), // ---- Phase 2 task 7 ----
    (
        "issues_update_description_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_estimate_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_due_date_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_state_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_assignee_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_parent_clear",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_project_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_milestone_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_cycle_null",
        "issues-update: `sometimes|nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_priority_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "issues_update_priority_blank",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "issues_update_estimate_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "issues_update_cycle_set_by_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "issues_link_remove_as_a_string_one",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    // ---- end task 7 ----
    // ---- Phase 3 task 9 ----
    (
        "projects_list_limit_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "projects_create_skip_scrum_string_one",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "projects_update_clear_nullable_fields",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "projects_update_lead_null_clears_it",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "projects_update_plan_null",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "projects_add_milestone_sort_order_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    // ---- end Phase 3 task 9 ----
    // ---- Phase 3 task 10 ----
    (
        "cycles_list_view_null",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "cycles_get_number_as_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "cycles_create_number_as_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "cycles_create_name_null_is_the_default",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "initiatives_list_state_null_is_no_filter",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "initiatives_list_limit_string",
        "PHP's `integer`, `numeric` and `boolean` rules accept numeric strings, which the published schema does not say",
    ),
    (
        "initiatives_create_state_null_is_planned",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    (
        "issues_update_date_form_null",
        "PHP's `nullable` accepts null (clears the field), which the published schema does not say",
    ),
    // ---- end Phase 3 task 10 ----
    // ---- Task 2.8 ----
    (
        "issues_unarchive_string_one",
        "Laravel's boolean rule accepts the string '1' where the schema says boolean",
    ),
    (
        "issues_archive_unarchive_zero_string",
        "Laravel's boolean rule accepts the string '0' where the schema says boolean",
    ),
    (
        "issues_delete_confirm_one",
        "Laravel's boolean rule accepts the integer 1 where the schema says boolean, and the tool deletes",
    ),
    (
        "issues_delete_confirm_string_one",
        "Laravel's boolean rule accepts the string '1'; the tool's own strict check then answers 'confirm must be true to delete.'",
    ),
    (
        "labels_ensure_null_colour",
        "color is nullable: an explicit null passes the validator and means no colour",
    ),
    // ---- end Task 2.8 ----
    // ---- Phase 4 task 3 ----
    ("graphs_schema_topic_null", "topic is nullable: null answers every part"),
    (
        "graphs_attach_milestone_by_name_null_project",
        "project_slug is nullable: null is no project",
    ),
    // The graph payload is not validated by the tool's rules but by the ingest, whose problems are a
    // tool error ("Invalid graph: ..."): PHP takes whatever JSON the client sends and names each problem.
    (
        "graphs_attach_empty_payload",
        "the payload's problems are the ingest's tool error",
    ),
    (
        "graphs_attach_graph_fields_wrong_types",
        "the payload's problems are the ingest's tool error",
    ),
    (
        "graphs_attach_graph_fields_blank",
        "the payload's problems are the ingest's tool error",
    ),
    (
        "graphs_attach_edges_not_an_array",
        "the payload's problems are the ingest's tool error",
    ),
    (
        "graphs_attach_resources_and_edges_null",
        "resources and edges are nullable in the ingest's rules",
    ),
    (
        "graphs_attach_references_as_an_object",
        "PHP iterates a JSON object of references as an array",
    ),
    (
        "graphs_attach_references_as_an_object_valid",
        "PHP iterates a JSON object of references as an array",
    ),
    (
        "graphs_attach_edges_as_an_object",
        "PHP iterates a JSON object of edges as an array",
    ),
    (
        "graphs_attach_edges_as_an_object_endpoints",
        "PHP iterates a JSON object of edges as an array",
    ),
    // ---- end Phase 4 task 3 ----
    // ---- Phase 4 task 4 ----
    (
        "graphs_get_id_numeric_string",
        "Laravel's `integer` rule accepts a numeric string id",
    ),
    // ---- end Phase 4 task 4 ----
    // ---- Phase 4 task 5 ----
    (
        "graphs_map_node_null_criteria",
        "PHP's `nullable` accepts null (no criterion), which the published schema does not say",
    ),
    (
        "graphs_map_neighbors_depth_string",
        "Laravel's `integer` rule accepts a numeric string depth",
    ),
    // ---- end Phase 4 task 5 ----
];

/// Cases Laravel's validation refused for a value rule (`regex`, `in`, `min`, `max`, a blank
/// `required`) that fits the schema's types: the published schema cannot say it. Append your own.
const REFUSED_FOR_ITS_VALUE: &[&str] = &[
    // `identifier` or `query`: clients refuse a schema with a top-level `anyOf`, so the description says it.
    "issues_archive_missing_identifier",
    "issues_comment_missing_identifier",
    "issues_delete_missing_identifier",
    "issues_get_missing_identifier",
    "issues_start_missing_identifier",
    "issues_update_missing_identifier",
    // ---- Phase 3 task 9 ----
    "projects_list_team_too_long",
    "projects_list_status_invalid",
    "projects_list_lead_too_long",
    "projects_list_limit_0",
    "projects_list_limit_101",
    "projects_list_validation_errors",
    "projects_get_slug_201",
    "projects_create_plan_format_invalid",
    "projects_create_plan_libs_with_md",
    "projects_create_plan_libs_without_format",
    "projects_create_plan_libs_unknown",
    "projects_create_team_keys_empty",
    "projects_create_team_key_too_long",
    "projects_create_state_invalid",
    "projects_create_color_10_is_a_failure_in_php",
    "projects_create_color_33",
    "projects_create_icon_65",
    "projects_create_start_date_invalid",
    "projects_create_name_201",
    "projects_update_state_invalid",
    "projects_update_color_10_is_a_failure_in_php",
    "projects_update_color_33",
    "projects_update_name_blank",
    "projects_update_name_201",
    "projects_update_start_date_invalid",
    "projects_update_plan_libs_with_md",
    "projects_update_plan_libs_unknown",
    "projects_update_plan_format_invalid",
    "projects_add_milestone_sort_order_negative",
    "projects_add_milestone_bad_date",
    "projects_add_milestone_name_201",
    "projects_add_milestone_validation_errors",
    // ---- end Phase 3 task 9 ----
    // ---- Phase 3 task 10 ----
    "cycles_list_view_invalid",
    "cycles_list_team_17",
    "cycles_list_team_empty",
    "cycles_get_number_zero",
    "cycles_get_number_negative",
    "cycles_get_validation_errors",
    "cycles_create_name_201",
    "cycles_create_number_zero",
    "cycles_create_number_negative",
    "cycles_create_ends_before_starts",
    "cycles_create_dates_not_dates",
    "cycles_create_team_17",
    "initiatives_list_state_invalid",
    "initiatives_list_limit_0",
    "initiatives_list_limit_101",
    "initiatives_list_validation_errors",
    "initiatives_create_owner_too_long",
    "initiatives_create_name_201",
    "initiatives_create_name_empty",
    "initiatives_create_state_invalid",
    "initiatives_create_color_10_is_a_failure_in_php",
    "initiatives_create_color_33",
    "initiatives_create_icon_65",
    "initiatives_create_dates_not_dates",
    "initiatives_create_validation_errors",
    "cycles_create_date_garbage",
    "cycles_create_date_word_tomorrow",
    "cycles_create_date_impossible_day",
    "cycles_create_date_mixed_forms_out_of_order",
    "cycles_create_date_end_one_second_before",
    "initiatives_create_date_garbage",
    "initiatives_create_date_word_tomorrow",
    "initiatives_create_date_impossible_day",
    "issues_update_date_form_garbage",
    "cycles_create_date_numeric_string",
    "cycles_create_date_us_slashes",
    "initiatives_create_date_numeric_string",
    "initiatives_create_date_us_slashes",
    // ---- end Phase 3 task 10 ----
    "issues_get_invalid_identifier",
    "board_issue_invalid_identifier",
    "board_issues_query_too_long",
    "board_issues_state_invalid",
    "board_issues_limit_zero",
    "board_issues_limit_over_max",
    "labels_list_team_key_too_long",
    "search_query_too_long",
    "search_limit_zero",
    "search_limit_over_max",
    "search_validation_errors",
    // ---- Phase 2 task 7 ----
    "issues_update_priority_out_of_range",
    "issues_update_estimate_negative",
    "issues_update_due_date_tomorrow",
    "issues_update_due_date_not_a_date",
    "issues_update_due_date_does_not_exist",
    "issues_update_title_with_a_blank_title",
    "issues_update_title_256_is_a_500_in_php",
    "issues_update_title_501_is_refused",
    "issues_update_state_too_long",
    "issues_update_parent_malformed",
    "issues_update_cycle_zero",
    "issues_update_labels_too_long",
    "issues_update_plan_libs_with_md",
    "issues_update_plan_libs_without_a_format",
    "issues_update_plan_libs_unknown_library",
    "issues_update_plan_format_invalid",
    "issues_update_plan_failing_title_saves_no_plan",
    "issues_update_invalid_identifier",
    "issues_transition_to_too_long",
    "issues_transition_validation_errors",
    "issues_link_unknown_type",
    "issues_link_malformed_identifiers",
    // ---- end task 7 ----
    // ---- Task 2.8 ----
    "issues_start_invalid_identifier",
    "issues_delete_confirm_false",
    "issues_comment_body_20001",
    "issues_comment_empty_body",
    "issues_comment_blank_body",
    "issues_comment_validation_errors",
    "labels_ensure_label_65",
    "labels_ensure_empty_labels",
    "labels_ensure_bad_colour",
    "labels_ensure_colour_too_long",
    // ---- end Task 2.8 ----
    // ---- Phase 4 task 3 ----
    "graphs_schema_topic_unknown",
    "graphs_schema_topic_upper_case",
    "graphs_attach_owner_type_invalid",
    "graphs_attach_owner_too_long",
    "graphs_attach_project_slug_too_long",
    // ---- end Phase 4 task 3 ----
    // ---- Phase 4 task 4 ----
    "graphs_list_owner_type_invalid",
    "graphs_get_id_zero",
    "graphs_get_id_negative",
    "graphs_delete_id_zero",
    "graphs_delete_id_negative",
    // ---- end Phase 4 task 4 ----
    // ---- Phase 4 task 5 ----
    "graphs_map_neighbors_depth_4",
    "graphs_map_hotspots_limit_0",
    "graphs_map_hotspots_limit_101",
    "graphs_map_hotspots_kind_invalid",
    "graphs_map_hotspots_context_invalid",
    "graphs_map_subgraph_milestone_zero",
    "graphs_map_mode_invalid",
    "graphs_impact_graph_id_zero",
    // ---- end Phase 4 task 5 ----
];

/// Checks one `mcp-calls.json` case against its tool's `inputSchema`: arguments PHP accepted fit
/// it (save the `LENIENT` cases, which must misfit), and arguments Laravel's validation refused do
/// not. A JSON-RPC failure can come from data as well as from a type error, so it proves nothing.
fn check_case_against_schema(case: &Value, tool: &dyn Tool) -> Result<(), String> {
    let name = case["name"].as_str().unwrap();
    let arguments = &case["arguments"];
    let schema_problem = schema_problem(arguments, &tool.input_schema());
    let refused_by_validation = matches!(validate(tool, arguments), Err(ToolError::Message(_)));
    let accepted_by_php = case["response"].get("error").is_none() && !refused_by_validation;
    let lenient = LENIENT.iter().any(|(lenient, _)| *lenient == name);

    if accepted_by_php && schema_problem.is_some() != lenient {
        return Err(format!(
            "{name}: accepted by PHP, schema says {schema_problem:?}, lenient: {lenient}"
        ));
    }
    if refused_by_validation && schema_problem.is_none() && !REFUSED_FOR_ITS_VALUE.contains(&name) {
        return Err(format!(
            "{name}: Laravel refused these arguments, the schema should too"
        ));
    }
    Ok(())
}

#[test]
fn fixture_arguments_fit_the_input_schema() {
    let registry = app::mcp_registry();
    let mut checked = 0;
    let mut problems = Vec::new();
    for case in call_cases() {
        if let Some(tool) = registry.find(case["tool"].as_str().unwrap()) {
            if let Err(problem) = check_case_against_schema(&case, tool) {
                problems.push(problem);
            }
            checked += 1;
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(checked > 0);
}

/// An answer from a tool's own logic (here `issues-create`'s unknown team) does not exempt its
/// arguments from the schema: a string `priority` passes Laravel's `integer` rule but not the schema.
#[test]
fn a_tool_error_does_not_exempt_arguments_from_the_schema() {
    let registry = app::mcp_registry();
    let tool = registry.find("issues-create").unwrap();
    let case = json!({
        "name": "synthetic",
        "tool": "issues-create",
        "arguments": { "team_key": "NOPE", "title": "x", "priority": "2" },
        "response": { "content": [{ "type": "text", "text": "Team 'NOPE' not found." }], "isError": true },
    });

    assert!(check_case_against_schema(&case, tool).is_err());
    let mut fitting = case.clone();
    fitting["arguments"]["priority"] = json!(2);
    assert_eq!(check_case_against_schema(&fitting, tool), Ok(()));
}

/// The JSON Schema subset the tools use: `type`, `required`, `items` and `enum`.
fn schema_problem(value: &Value, schema: &Value) -> Option<String> {
    let fits_type = match schema["type"].as_str() {
        None => true,
        Some("object") => value.is_object(),
        Some("array") => value.is_array(),
        Some("string") => value.is_string(),
        Some("boolean") => value.is_boolean(),
        Some("number") => value.is_number(),
        Some("integer") => value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|float| float.fract() == 0.0),
        Some(other) => return Some(format!("type `{other}` is not checked")),
    };
    if !fits_type {
        return Some(format!("{value} is not of type {}", schema["type"]));
    }
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.contains(value)
    {
        return Some(format!("{value} is not one of {allowed:?}"));
    }
    if let Some(required) = schema["required"].as_array() {
        for field in required {
            if value.get(field.as_str().unwrap()).is_none() {
                return Some(format!("{field} is required"));
            }
        }
    }
    if let (Some(fields), Some(properties)) = (value.as_object(), schema["properties"].as_object()) {
        for (name, item) in fields {
            if let Some(property) = properties.get(name)
                && let Some(problem) = schema_problem(item, property)
            {
                return Some(format!("{name}: {problem}"));
            }
        }
    }
    if let (Some(items), Some(item_schema)) = (value.as_array(), schema.get("items")) {
        for (index, item) in items.iter().enumerate() {
            if let Some(problem) = schema_problem(item, item_schema) {
                return Some(format!("[{index}]: {problem}"));
            }
        }
    }
    None
}
