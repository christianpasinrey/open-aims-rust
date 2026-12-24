//! Where the issue tools answer differently from PHP on purpose since they took the fork's behaviour
//! (rulings D138 and D139): the fixtures keep PHP's answer, and this is the one place that says what
//! replaces it.

use serde_json::{Value, json};

/// The reply to compare with: PHP's, as the ruling changes it.
pub fn expected_response(case: &Value) -> Value {
    let response = &case["response"];
    let name = case["name"].as_str().unwrap();
    if name == "issues_delete_echoes_the_identifier_as_given" {
        return success(json!({ "identifier": "ENG-14", "deleted": true }));
    }
    if name == "issues_delete_confirm_string_one" {
        return success(json!({ "identifier": "ENG-15", "deleted": true }));
    }
    // ENG-15 is in the trash by then.
    if name == "read_back_board" {
        let mut board: Value = serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
        let issues = board["issues"].as_array_mut().unwrap();
        issues.retain(|issue| issue["identifier"] != "ENG-15");
        board["count"] = json!(issues.len());
        return success(board);
    }
    let instead = match name {
        "issues_archive_again" => "ENG-10 is already archived. Nothing has changed.",
        // Deleted by the case above, which PHP refused.
        "issues_delete_confirm_false" | "issues_delete_confirm_zero" | "issues_delete_confirm_missing" => {
            "Issue ENG-15 not found."
        }
        "issues_delete_confirm_null" | "issues_delete_validation_errors" => "The confirm field must be true or false.",
        "issues_update_plan_empty_content" | "issues_update_plan_required" => {
            "Plan is required. Pass plan_content (markdown or HTML), acceptance_criteria, or skip_plan=true."
        }
        "issues_transition_unknown_state_and_unknown_issue" => "Issue ENG-99 not found.",
        "issues_start_deleted" => "Issue ENG-7 not found.",
        "issues_start_unknown_issue" => "Issue ENG-99 not found.",
        "issues_start_unknown_team" => "Team 'ZZZ' not found.",
        "issues_start_foreign_identifier" => "Team 'OPS' not found.",
        "issues_start_invalid_identifier" | "issues_update_invalid_identifier" => {
            "No issue matches “ENG”. Try other words of its title or its identifier (e.g. ENG-12)."
        }
        "issues_get_invalid_identifier" => {
            "No issue matches “not-an-identifier”. Try other words of its title or its identifier (e.g. ENG-12)."
        }
        _ => "",
    };
    if !instead.is_empty() {
        return refusal(instead);
    }
    if !named_by_the_fork(case) || response["isError"] != true {
        return response.clone();
    }

    let php = response["content"][0]["text"].as_str().unwrap();
    if php == "No active workspace." {
        let slug = case["arguments"]["workspace_slug"].as_str().unwrap();
        return refusal(&format!(
            "Workspace '{slug}' not found or you are not a member. Available: {}.",
            slug.replace("beta-works", "alpha-lab")
        ));
    }
    // An identifier that is not one is a title now, and `query` may replace it.
    refusal(
        &php.replace("The identifier field format is invalid. ", "")
            .replace("The identifier field format is invalid.\n", "")
            .replace(
                "The identifier field is required.",
                "The identifier field is required when query is not present.",
            ),
    )
}

/// `client` is who reads a comment the client is shown.
const ADDED: [&str; 9] = [
    "summary",
    "title",
    "archived",
    "client_summary",
    "visibility",
    "client",
    "acceptance_criteria",
    "you",
    "agent_instructions",
];

/// `actual` without the fields the fork adds to what PHP answers.
pub fn without_additions(case: &Value, mut actual: Value, expected: &Value) -> Value {
    let extended = named_by_the_fork(case) || case["tool"] == "current";
    if let (true, Some(fields)) = (extended, actual.as_object_mut()) {
        fields.retain(|field, _| !ADDED.contains(&field.as_str()) || expected.get(field).is_some());
        if let Some(comments) = fields.get_mut("comments").and_then(Value::as_array_mut) {
            for comment in comments.iter_mut().filter_map(Value::as_object_mut) {
                comment.remove("visibility");
            }
        }
    }
    actual
}

fn named_by_the_fork(case: &Value) -> bool {
    matches!(
        case["tool"].as_str(),
        Some(
            "issues-archive"
                | "issues-comment"
                | "issues-delete"
                | "issues-get"
                | "issues-start"
                | "issues-transition"
                | "issues-update"
        )
    )
}

fn refusal(text: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": true })
}

fn success(payload: Value) -> Value {
    json!({ "content": [{ "type": "text", "text": payload.to_string() }], "isError": false })
}
