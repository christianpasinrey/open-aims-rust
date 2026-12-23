//! The ported MCP tools against `tests/fixtures/php/mcp-calls.json`: one test per case, each on a
//! fresh copy of the dump's dataset, through the real `POST /mcp` route.

mod support;

use app::models::User;
use app::modules::issues::models::{Issue, IssueActivity};
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::teams::models::{IssueLabel, Team};
use app::modules::workspaces::models::Workspace;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::actions_world::{ISSUES_ACTIONS_FILE, issues_actions_world};
use support::join;
use support::mcp::{
    call, call_case_files, call_cases, call_cases_by_file, call_tool, error_text, keys, normalize, order_case_files,
    payload, text,
};
use support::php_dataset::{PhpDataset, php_dataset};
use support::read_world::{ISSUES_READ_FILE, issues_read_world};

/// Runs fixture case `name`, after replaying the writing cases that precede it in its own file (the
/// dump runs the cases of one file in order on one dataset), and compares the result with the fixture.
async fn assert_case(app: &Application, name: &str) -> laravel::Result<()> {
    let (file, cases) = call_cases_by_file()
        .into_iter()
        .find(|(_, cases)| cases.iter().any(|case| case["name"] == name))
        .unwrap_or_else(|| panic!("no fixture case {name}"));
    // ---- Phase 2 task 7 ----
    if file == support::write_world::ISSUES_WRITE_FILE {
        return support::write_world::assert_write_case(app, &cases, name).await;
    }
    // ---- end task 7 ----
    // ---- Phase 3 task 9 ----
    if file == support::projects_world::PROJECTS_FILE {
        return support::projects_world::assert_projects_case(app, &cases, name).await;
    }
    // ---- end task 3.9 ----
    // ---- Phase 3 task 10 ----
    if file == support::planning_world::PLANNING_FILE {
        return support::planning_world::assert_planning_case(app, &cases, name).await;
    }
    // ---- end task 3.10 ----
    // ---- Phase 4 task 3 ----
    if file == support::graphs_world::GRAPHS_INGEST_FILE {
        return support::graphs_world::assert_graphs_case(app, &cases, name).await;
    }
    // ---- end task 4.3 ----
    // ---- Phase 4 task 4 ----
    if file == support::graphs_world::GRAPHS_READ_FILE {
        return support::graphs_world::assert_graphs_read_case(app, &cases, name).await;
    }
    // ---- end task 4.4 ----
    // ---- Phase 4 task 5 ----
    if file == support::graphs_world::GRAPHS_MAP_FILE {
        return support::graphs_world::assert_graphs_map_case(app, &cases, name).await;
    }
    // ---- end task 4.5 ----
    let mut data = if file == ISSUES_READ_FILE {
        issues_read_world(app).await?
    } else if file == ISSUES_ACTIONS_FILE {
        issues_actions_world(app).await?
    } else {
        php_dataset(app).await?
    };
    let position = cases.iter().position(|case| case["name"] == name).expect("found above");
    for earlier in &cases[..position] {
        prepare(&mut data, earlier).await?;
        // Every case of the actions file writes: they all replay.
        if earlier["name"] == CREATED_WITHOUT_A_PLAN {
            continue;
        }
        if WRITING_TOOLS.contains(&earlier["tool"].as_str().unwrap()) || file == ISSUES_ACTIONS_FILE {
            run(app, &data, earlier).await;
        }
    }

    let case = &cases[position];
    prepare(&mut data, case).await?;
    let reply = run(app, &data, case).await;
    let expected = &support::fork::expected_response(case);

    // With acceptance criteria the plan is optional (ruling D138), so this one is created.
    if name == CREATED_WITHOUT_A_PLAN {
        assert_eq!(reply["result"]["isError"], false, "{name}: {reply}");
        return Ok(());
    }
    if let Some((_, answer)) = DEVIATIONS.iter().find(|(case, _)| *case == name) {
        assert_eq!(reply["result"]["isError"], true, "{name}: {reply}");
        assert_eq!(text(&reply["result"]), *answer, "{name}: the documented deviation");
        return Ok(());
    }

    if let Some(answer) = actions_deviation(name) {
        assert_eq!(reply["result"]["isError"], false, "{name}: {reply}");
        assert_eq!(
            normalize(&payload(&reply["result"]), "root"),
            answer,
            "{name}: the documented deviation"
        );
        return Ok(());
    }

    // PHP answered with a JSON-RPC error instead of a tool result.
    if let Some(error) = expected.get("error") {
        assert_eq!(reply.get("error"), Some(error), "{name}: {reply}");
        assert_eq!(reply["id"], 1, "{name}: the error carries the request id");
        return Ok(());
    }
    let actual = &reply["result"];
    assert!(reply.get("error").is_none(), "{name}: {reply}");
    assert_eq!(actual["isError"], expected["isError"], "{name}: isError of {actual}");
    let expected_text = text(expected);
    match serde_json::from_str::<Value>(expected_text) {
        Ok(mut expected_payload) if expected_payload.is_object() || expected_payload.is_array() => {
            adjust_for_membership(name, &mut expected_payload);
            let root = if case["tool"] == "current" { "workspace" } else { "root" };
            let actual_payload =
                support::fork::without_additions(case, normalize(&payload(actual), root), &expected_payload);
            assert_eq!(actual_payload, expected_payload, "{name}");
            assert_eq!(keys(&actual_payload), keys(&expected_payload), "{name}: key order");
        }
        _ => assert_eq!(text(actual), expected_text, "{name}"),
    }
    Ok(())
}

const CREATED_WITHOUT_A_PLAN: &str = "issues_create_missing_plan";

/// The tools whose earlier cases change the dataset the later ones see.
const WRITING_TOOLS: [&str; 2] = ["issues-create", "teams-create"];

/// Cases this port answers differently from PHP on purpose (`docs/framework-notes.md`, "Deliberate
/// deviations"): PHP's 500 becomes the tool's own error.
const DEVIATIONS: &[(&str, &str)] = &[
    (
        "teams_create_duplicate_after_truncation",
        "Team key 'DESIGNSY' already exists in this workspace.",
    ),
    (
        "teams_create_key_without_letters",
        "Team key 'TEAM' already exists in this workspace.",
    ),
];

// ---- Task 2.8: cases of `mcp-calls-issues-actions.json` this port answers differently ----

/// `labels-ensure` of `Café` then `Cafe`: the unique key (`utf8mb4_unicode_ci`) calls them the same
/// label, which PHP's case-only matching does not, so PHP's second insert is a 500 (JSON-RPC
/// `-32603`, after `Café` was already written: PHP has no transaction). The port finds the label the
/// column's collation calls the same and reports it as existing.
fn actions_deviation(case: &str) -> Option<Value> {
    (case == "labels_ensure_accent_variant_is_a_500_in_php")
        .then(|| json!({ "team_key": "ENG", "created": ["Café"], "existing": ["Café"] }))
}
// ---- end Task 2.8 ----

/// Users are shown only while members of the workspace (the addendum's rule). In the read-tools
/// fixture ENG-4 is assigned to a user who is not a member, which PHP shows by name; the port
/// answers `null`. These two cases are PHP's answer with that one value overridden.
fn adjust_for_membership(case: &str, expected: &mut Value) {
    if matches!(case, "issues_get_archived" | "board_issue_archived") {
        assert!(expected["assignee"].is_object(), "{case}: PHP names the non-member");
        expected["assignee"] = Value::Null;
    }
}

/// What `dump-contract.php` does before a case (its `before` closures).
async fn prepare(data: &mut PhpDataset, case: &Value) -> laravel::Result<()> {
    match case["name"].as_str().unwrap() {
        "teams_create_as_member" => {
            let cam = create!(User::factory() { name: "Cam Example", email: "cam@example.test" }).await?;
            join(&data.a.workspace, &cam, "member").await?;
            data.c = Some(cam);
        }
        "teams_create_as_guest" => set_role(data, "guest").await?,
        "teams_create_as_admin" => set_role(data, "admin").await?,
        _ => {}
    }
    Ok(())
}

/// `user_c`'s role in workspace A.
async fn set_role(data: &PhpDataset, role: &str) -> laravel::Result<()> {
    let (workspace_id, user_id) = (data.a.workspace.id, data.user("user_c").id);
    laravel::db::query!(
        "UPDATE workspace_members SET role = {role} WHERE workspace_id = {workspace_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// The whole JSON-RPC reply to the case's call.
async fn run(app: &Application, data: &PhpDataset, case: &Value) -> Value {
    let user = data.user(case["as"].as_str().unwrap());
    call(app, user, case["tool"].as_str().unwrap(), case["arguments"].clone()).await
}

macro_rules! fixture_cases {
    ($($name:ident),* $(,)?) => {
        const CASES: &[&str] = &[$(stringify!($name)),*];

        $(
            #[laravel::test]
            async fn $name(app: Application) -> laravel::Result<()> {
                assert_case(&app, stringify!($name)).await
            }
        )*
    };
}

fixture_cases![
    workspaces_list_user_b,
    workspaces_create_without_a_name,
    workspaces_create_blank_name,
    workspaces_create_name_61,
    workspaces_create_unknown_join_policy,
    current_default,
    current_user_b,
    current_explicit_workspace,
    current_foreign_workspace_slug,
    issues_list_no_filters,
    issues_list_no_filters_user_b,
    issues_list_filter_team,
    issues_list_filter_state_started,
    issues_list_filter_state_backlog,
    issues_list_filter_assignee_me,
    issues_list_filter_assignee_unassigned,
    issues_list_filter_assignee_email,
    issues_list_filter_priority,
    issues_list_filter_labels,
    issues_list_filter_project,
    issues_list_filter_milestone,
    issues_list_filter_cycle_number,
    issues_list_filter_limit,
    issues_list_filter_workspace_slug,
    issues_list_foreign_workspace_slug,
    issues_create_valid,
    issues_create_missing_plan,
    issues_create_missing_criteria,
    issues_create_non_gherkin_criterion,
    issues_create_foreign_workspace_slug,
    issues_create_unknown_team,
    issues_list_after_create,
    issues_create_validation_errors,
    issues_create_validation_errors_wildcards,
    issues_create_validation_errors_dotted_key,
    issues_create_non_string_workspace_slug,
    issues_create_blank_priority,
    teams_list_single,
    teams_create_minimal,
    teams_create_with_key,
    teams_create_numeric_key,
    teams_create_duplicate_key,
    teams_create_long_key,
    teams_create_duplicate_after_truncation,
    teams_create_missing_name,
    teams_create_blank_name,
    teams_create_array_name,
    teams_create_foreign_workspace_slug,
    teams_create_as_member,
    teams_create_as_guest,
    teams_list_as_guest,
    teams_list,
    teams_list_explicit_workspace,
    teams_list_foreign_workspace_slug,
    teams_list_user_b,
    teams_create_as_admin,
    teams_create_team_key,
    teams_create_key_without_letters,
    teams_create_long_name,
    issues_get_rich,
    issues_get_lowercase_identifier,
    issues_get_plain,
    issues_get_child,
    issues_get_archived,
    issues_get_as_user_b,
    issues_get_explicit_workspace,
    issues_get_unknown_issue,
    issues_get_unknown_team,
    issues_get_deleted_issue,
    issues_get_foreign_identifier,
    issues_get_foreign_workspace_slug,
    issues_get_missing_identifier,
    issues_get_invalid_identifier,
    board_issues_no_filters,
    board_issues_no_filters_user_b,
    board_issues_view_mine,
    board_issues_view_mine_user_c,
    board_issues_view_all,
    board_issues_query_text,
    board_issues_query_uppercase,
    board_issues_query_without_accent,
    board_issues_query_accent,
    board_issues_query_percent,
    board_issues_query_lone_percent,
    board_issues_query_underscore,
    board_issues_query_lone_underscore,
    board_issues_query_bang,
    board_issues_query_backslash,
    board_issues_query_identifier,
    board_issues_query_identifier_padded,
    board_issues_query_unknown_identifier,
    board_issues_query_foreign_identifier,
    board_issues_query_blank,
    board_issues_query_no_match,
    board_issues_query_too_long,
    board_issues_team,
    board_issues_team_unknown,
    board_issues_team_foreign,
    board_issues_state_started,
    board_issues_state_invalid,
    board_issues_assignee_me,
    board_issues_assignee_email,
    board_issues_assignee_unassigned,
    board_issues_assignee_unknown_email,
    board_issues_priority_zero,
    board_issues_priority_urgent,
    board_issues_labels_two,
    board_issues_labels_one,
    board_issues_labels_unknown,
    board_issues_labels_foreign,
    board_issues_project,
    board_issues_project_foreign,
    board_issues_cycle_number,
    board_issues_cycle_number_one,
    board_issues_limit_one,
    board_issues_limit_max,
    board_issues_limit_zero,
    board_issues_limit_over_max,
    board_issues_combined,
    board_issues_validation_errors,
    board_issues_foreign_workspace_slug,
    board_issues_explicit_workspace,
    board_issue_rich,
    board_issue_child,
    board_issue_stored_branch,
    board_issue_long_title_branch,
    board_issue_accented_title_branch,
    board_issue_archived,
    board_issue_as_user_b,
    board_issue_unknown_issue,
    board_issue_unknown_team,
    board_issue_deleted_issue,
    board_issue_foreign_identifier,
    board_issue_foreign_workspace_slug,
    board_issue_missing_identifier,
    board_issue_invalid_identifier,
    inbox_list_foreign_workspace_slug,
    labels_list_eng,
    labels_list_lowercase_key,
    labels_list_as_user_b,
    labels_list_team_without_labels,
    labels_list_unknown_team,
    labels_list_foreign_team,
    labels_list_foreign_workspace_slug,
    labels_list_missing_team_key,
    labels_list_team_key_too_long,
    // ---- Task 2.8: mcp-calls-issues-actions.json ----
    issues_start_backlog,
    issues_start_twice,
    issues_start_unstarted_as_member,
    issues_start_triage,
    issues_start_already_started,
    issues_start_completed,
    issues_start_archived,
    issues_start_deleted,
    issues_start_long_title_branch,
    issues_start_stored_branch_kept,
    issues_start_team_without_started_state,
    issues_start_unknown_issue,
    issues_start_unknown_team,
    issues_start_foreign_identifier,
    issues_start_foreign_workspace_slug,
    issues_start_explicit_workspace,
    issues_start_missing_identifier,
    issues_start_invalid_identifier,
    issues_archive_valid,
    issues_archive_lowercase_identifier,
    issues_archive_again,
    issues_unarchive,
    issues_unarchive_string_one,
    issues_archive_unarchive_false,
    issues_archive_unarchive_zero_string,
    issues_archive_unarchive_not_boolean,
    issues_archive_unarchive_null,
    issues_archive_trashed_issue,
    issues_archive_unknown_issue,
    issues_archive_unknown_team,
    issues_archive_foreign_identifier,
    issues_archive_foreign_workspace_slug,
    issues_archive_explicit_workspace,
    issues_archive_validation_errors,
    issues_archive_missing_identifier,
    issues_delete_confirm_true,
    issues_delete_again,
    issues_delete_confirm_one,
    issues_delete_echoes_the_identifier_as_given,
    issues_delete_confirm_string_one,
    issues_delete_confirm_string_true,
    issues_delete_confirm_false,
    issues_delete_confirm_zero,
    issues_delete_confirm_missing,
    issues_delete_confirm_null,
    issues_delete_validation_errors,
    issues_delete_trashed_issue,
    issues_delete_unknown_issue,
    issues_delete_unknown_team,
    issues_delete_foreign_identifier,
    issues_delete_foreign_workspace_slug,
    issues_delete_explicit_workspace,
    issues_delete_missing_identifier,
    issues_comment_valid,
    issues_comment_lowercase_identifier,
    issues_comment_on_archived_issue,
    issues_comment_body_20000,
    issues_comment_body_20001,
    issues_comment_empty_body,
    issues_comment_blank_body,
    issues_comment_missing_body,
    issues_comment_non_string_body,
    issues_comment_validation_errors,
    issues_comment_trashed_issue,
    issues_comment_unknown_issue,
    issues_comment_unknown_team,
    issues_comment_foreign_identifier,
    issues_comment_foreign_workspace_slug,
    issues_comment_explicit_workspace,
    issues_comment_missing_identifier,
    labels_ensure_new,
    labels_ensure_twice,
    labels_ensure_mixed_existing_with_different_case,
    labels_ensure_default_colour,
    labels_ensure_given_colour,
    labels_ensure_short_colour,
    labels_ensure_empty_colour,
    labels_ensure_null_colour,
    labels_ensure_trims_and_skips_blanks,
    labels_ensure_duplicates_in_one_call,
    labels_ensure_only_blanks,
    labels_ensure_unicode_case,
    labels_ensure_accent_variant_is_a_500_in_php,
    labels_ensure_in_the_other_team_is_independent,
    labels_ensure_label_of_the_name_64,
    labels_ensure_label_65,
    labels_ensure_unknown_team,
    labels_ensure_foreign_team,
    labels_ensure_foreign_workspace_slug,
    labels_ensure_explicit_workspace,
    labels_ensure_missing_team_key,
    labels_ensure_missing_labels,
    labels_ensure_empty_labels,
    labels_ensure_labels_not_an_array,
    labels_ensure_non_string_label,
    labels_ensure_bad_colour,
    labels_ensure_colour_too_long,
    labels_ensure_validation_errors,
    read_back_started_issue,
    read_back_stored_branch,
    read_back_completed_is_not_started,
    read_back_comments,
    read_back_archived_by_a_string_zero,
    read_back_labels,
    read_back_labels_of_the_other_team,
    read_back_board,
    // ---- end Task 2.8 ----
    search_issue_title,
    search_case_insensitive,
    search_description,
    search_percent_is_literal,
    search_lone_percent,
    search_underscore_is_literal,
    search_backslash_quirk,
    search_project_and_cycle,
    search_project_description,
    search_everything,
    search_limit_one,
    search_limit_slices_the_mix,
    search_no_results,
    search_as_user_b,
    search_foreign_term,
    search_missing_query,
    search_query_too_long,
    search_limit_zero,
    search_limit_over_max,
    search_validation_errors,
    search_foreign_workspace_slug,
    // ---- Phase 2 task 7: mcp-calls-issues-write.json ----
    issues_update_title,
    issues_update_lowercase_identifier,
    issues_update_description,
    issues_update_description_null,
    issues_update_description_empty,
    issues_update_priority,
    issues_update_priority_string,
    issues_update_priority_blank,
    issues_update_priority_out_of_range,
    issues_update_estimate,
    issues_update_estimate_string,
    issues_update_estimate_null,
    issues_update_estimate_negative,
    issues_update_estimate_blank,
    issues_update_due_date,
    issues_update_due_date_null,
    issues_update_due_date_with_a_time,
    issues_update_due_date_tomorrow,
    issues_update_due_date_not_a_date,
    issues_update_due_date_does_not_exist,
    issues_update_due_date_blank,
    issues_update_title_with_a_blank_title,
    issues_update_title_null,
    issues_update_title_255,
    issues_update_title_256_is_a_500_in_php,
    issues_update_title_501_is_refused,
    issues_update_no_fields,
    issues_update_same_value_again,
    issues_update_state_started,
    issues_update_state_completed,
    issues_update_state_back_to_started_keeps_the_stamp,
    issues_update_state_canceled,
    issues_update_state_unstarted,
    issues_update_state_same_again,
    issues_update_state_triage,
    issues_update_state_null,
    issues_update_state_empty,
    issues_update_state_unknown,
    issues_update_state_too_long,
    issues_update_assignee_me,
    issues_update_assignee_email,
    issues_update_assignee_null,
    issues_update_assignee_blank,
    issues_update_assignee_not_a_member,
    issues_update_assignee_unknown_email,
    issues_update_assignee_zero,
    issues_update_assignee_of_another_workspace,
    issues_update_assignee_as_member,
    issues_update_parent_set,
    issues_update_parent_lowercase,
    issues_update_parent_clear,
    issues_update_parent_clear_blank,
    issues_update_parent_itself,
    issues_update_parent_in_another_workspace,
    issues_update_parent_unknown,
    issues_update_parent_deleted,
    issues_update_parent_malformed,
    issues_update_parent_in_another_team,
    issues_update_project_set,
    issues_update_project_unknown_slug_clears,
    issues_update_project_set_again,
    issues_update_project_of_another_workspace_clears,
    issues_update_project_null,
    issues_update_project_change_drops_the_milestone,
    issues_update_project_and_milestone_in_one_call,
    issues_update_milestone_of_another_project,
    issues_update_milestone_ambiguous,
    issues_update_milestone_unknown,
    issues_update_milestone_without_a_project,
    issues_update_milestone_by_name,
    issues_update_milestone_same_again,
    issues_update_milestone_null,
    issues_update_milestone_blank,
    issues_update_cycle_set,
    issues_update_cycle_unknown_number_clears,
    issues_update_cycle_set_by_string,
    issues_update_cycle_null,
    issues_update_cycle_zero,
    issues_update_labels,
    issues_update_labels_replace,
    issues_update_labels_only_unknown,
    issues_update_labels_empty_clears,
    issues_update_labels_of_another_workspace,
    issues_update_labels_not_a_list,
    issues_update_labels_too_long,
    issues_update_many_fields,
    issues_update_plan_required,
    issues_update_plan_empty_content,
    issues_update_plan_md,
    issues_update_plan_html_with_libs_demotes_the_previous,
    issues_update_plan_with_other_fields,
    issues_update_plan_and_skip_plan_stores_the_plan,
    issues_update_plan_libs_with_md,
    issues_update_plan_libs_without_a_format,
    issues_update_plan_libs_unknown_library,
    issues_update_plan_format_invalid,
    issues_update_plan_libs_empty_list,
    issues_update_plan_failing_title_saves_no_plan,
    issues_update_unknown_issue,
    issues_update_unknown_team,
    issues_update_deleted_issue,
    issues_update_archived_issue,
    issues_update_identifier_of_another_workspace,
    issues_update_foreign_workspace_slug,
    issues_update_explicit_workspace_slug,
    issues_update_as_user_b_in_workspace_b,
    issues_update_missing_identifier,
    issues_update_invalid_identifier,
    issues_update_validation_errors,
    issues_transition_to_started,
    issues_transition_to_completed,
    issues_transition_to_canceled,
    issues_transition_to_unstarted,
    issues_transition_to_backlog,
    issues_transition_to_triage,
    issues_transition_to_the_same_state,
    issues_transition_started_twice_keeps_the_first_stamp,
    issues_transition_lowercase_identifier,
    issues_transition_archived_issue,
    issues_transition_unknown_state,
    issues_transition_unknown_state_and_unknown_issue,
    issues_transition_unknown_issue,
    issues_transition_unknown_team,
    issues_transition_deleted_issue,
    issues_transition_identifier_of_another_workspace,
    issues_transition_foreign_workspace_slug,
    issues_transition_explicit_workspace_slug,
    issues_transition_in_workspace_b,
    issues_transition_as_member,
    issues_transition_missing_to,
    issues_transition_to_too_long,
    issues_transition_validation_errors,
    issues_link_blocks,
    issues_link_blocks_again_is_refused,
    issues_link_blocks_in_the_reverse_direction,
    issues_link_related,
    issues_link_related_in_the_reverse_direction_is_refused,
    issues_link_duplicate,
    issues_link_duplicate_in_the_reverse_direction,
    issues_link_two_types_between_the_same_issues,
    issues_link_lowercase_identifiers,
    issues_link_with_an_issue_that_has_relations,
    issues_link_across_teams,
    issues_link_remove_explicit_false,
    issues_link_remove,
    issues_link_remove_related_from_the_far_end,
    issues_link_remove_a_missing_edge,
    issues_link_remove_blocks_does_not_look_at_the_reverse,
    issues_link_remove_the_wrong_type,
    issues_link_self,
    issues_link_self_lowercase_and_padded,
    issues_link_target_of_another_workspace,
    issues_link_source_of_another_workspace,
    issues_link_unknown_target,
    issues_link_unknown_source,
    issues_link_unknown_team,
    issues_link_deleted_target,
    issues_link_deleted_source,
    issues_link_remove_with_a_deleted_target,
    issues_link_archived_issues,
    issues_link_foreign_workspace_slug,
    issues_link_in_workspace_b,
    issues_link_explicit_workspace_slug,
    issues_link_as_member,
    issues_link_unknown_type,
    issues_link_malformed_identifiers,
    issues_link_missing_fields,
    issues_link_remove_not_a_boolean,
    issues_link_remove_as_a_string_one,
    // ---- end task 7 ----
    // ---- Phase 3 task 9 ----
    projects_list_no_filters,
    projects_list_no_filters_user_b,
    projects_list_team_eng,
    projects_list_team_des_lowercase,
    projects_list_team_unknown_is_no_filter,
    projects_list_team_of_the_other_workspace_is_no_filter,
    projects_list_team_zero_is_no_filter,
    projects_list_team_too_long,
    projects_list_status_paused,
    projects_list_status_started_matches_nothing,
    projects_list_status_invalid,
    projects_list_lead_me,
    projects_list_lead_me_without_projects,
    projects_list_lead_email,
    projects_list_lead_member_without_projects,
    projects_list_lead_not_a_member,
    projects_list_lead_unknown_email,
    projects_list_lead_unknown_id,
    projects_list_lead_zero,
    projects_list_lead_blank_is_no_filter,
    projects_list_lead_too_long,
    projects_list_limit_1,
    projects_list_limit_string,
    projects_list_limit_100,
    projects_list_limit_0,
    projects_list_limit_101,
    projects_list_limit_not_an_integer,
    projects_list_limit_float,
    projects_list_validation_errors,
    projects_list_workspace_slug,
    projects_list_foreign_workspace_slug,
    projects_list_unknown_workspace_slug,
    projects_get_platform,
    projects_get_without_initiative,
    projects_get_user_b,
    projects_get_explicit_workspace,
    projects_get_unknown_slug,
    projects_get_slug_of_the_other_workspace,
    projects_get_trashed_project,
    projects_get_foreign_workspace_slug,
    projects_get_missing_slug,
    projects_get_slug_200,
    projects_get_slug_201,
    projects_get_slug_not_a_string,
    projects_create_minimal,
    projects_create_full,
    projects_create_lead_by_email_and_completed,
    projects_create_canceled,
    projects_create_skip_scrum,
    projects_create_skip_scrum_string_one,
    projects_create_skip_scrum_with_goal_only_renders_it,
    projects_create_skip_plan,
    projects_create_skip_plan_with_a_plan_still_attaches_it,
    projects_create_skip_both,
    projects_create_description_goal_scope,
    projects_create_goal_and_scope_without_description,
    projects_create_blank_description_is_dropped,
    projects_create_scrum_gate_none,
    projects_create_scrum_gate_goal_only,
    projects_create_scrum_gate_scope_only,
    projects_create_scrum_gate_blank_goal,
    projects_create_scrum_gate_before_the_plan_check,
    projects_create_plan_missing,
    projects_create_plan_empty,
    projects_create_plan_blank_is_kept,
    projects_create_plan_format_defaults_to_md,
    projects_create_plan_format_invalid,
    projects_create_plan_libs_with_md,
    projects_create_plan_libs_without_format,
    projects_create_plan_libs_unknown,
    projects_create_plan_libs_empty_html,
    projects_create_team_keys_empty,
    projects_create_team_keys_missing,
    projects_create_team_keys_not_an_array,
    projects_create_team_key_too_long,
    projects_create_team_key_not_a_string,
    projects_create_unknown_team_keys,
    projects_create_team_key_of_the_other_workspace,
    projects_create_some_unknown_team_keys_are_ignored,
    projects_create_lead_not_a_member,
    projects_create_lead_unknown_email,
    projects_create_lead_unknown_id,
    projects_create_lead_blank,
    projects_create_state_invalid,
    projects_create_state_blank_is_a_failure_in_php,
    projects_create_color_9,
    projects_create_color_10_is_a_failure_in_php,
    projects_create_color_33,
    projects_create_icon_64,
    projects_create_icon_65,
    projects_create_start_date_invalid,
    projects_create_dates_out_of_order_are_kept,
    projects_create_blank_start_date_is_a_failure_in_php,
    projects_create_name_missing,
    projects_create_name_200,
    projects_create_name_201,
    projects_create_name_not_a_string,
    projects_create_name_with_symbols_only,
    projects_create_name_with_accents,
    projects_create_same_slug_stem_twice,
    projects_create_validation_errors,
    projects_create_as_member,
    projects_create_as_guest,
    projects_create_explicit_workspace,
    projects_create_foreign_workspace_slug,
    projects_create_unknown_workspace_slug,
    projects_create_description_4001_characters,
    projects_get_created_minimal,
    projects_get_created_full,
    projects_get_created_without_a_plan,
    projects_get_description_over_4000_is_cut,
    projects_get_created_in_the_other_workspace,
    projects_list_after_creates,
    projects_list_after_creates_status_completed,
    projects_list_after_creates_team_des,
    projects_list_after_creates_user_b,
    projects_update_rename_with_a_plan,
    projects_update_second_plan_version,
    projects_get_after_two_plans,
    projects_update_every_plain_field,
    projects_update_clear_nullable_fields,
    projects_update_fields_are_listed_even_when_unchanged,
    projects_update_nothing_with_skip_plan,
    projects_update_state_completed,
    projects_update_state_completed_again_stamps_again,
    projects_update_state_started_clears_the_stamp,
    projects_update_state_started_with_no_stamp,
    projects_update_state_completed_then_canceled,
    projects_update_state_canceled_clears_the_stamp,
    projects_update_state_canceled_without_a_stamp_stays_null,
    projects_update_state_invalid,
    projects_update_state_null_is_a_failure_in_php,
    projects_update_state_blank_is_a_failure_in_php,
    projects_update_color_null_is_a_failure_in_php,
    projects_update_color_blank_is_kept,
    projects_update_color_9,
    projects_update_color_10_is_a_failure_in_php,
    projects_update_color_33,
    projects_update_name_null,
    projects_update_name_blank,
    projects_update_name_201,
    projects_update_lead_me,
    projects_update_lead_email,
    projects_update_lead_null_clears_it,
    projects_update_lead_other_member,
    projects_update_lead_blank,
    projects_update_lead_not_a_member,
    projects_update_lead_unknown,
    projects_update_start_date_invalid,
    projects_update_blank_target_date_is_a_failure_in_php,
    projects_update_plan_missing,
    projects_update_plan_empty,
    projects_update_plan_null,
    projects_update_plan_libs_with_md,
    projects_update_plan_libs_unknown,
    projects_update_plan_format_invalid,
    projects_update_skip_plan_is_not_a_boolean,
    projects_update_unknown_slug_with_a_plan,
    projects_update_unknown_slug_without_a_plan,
    projects_update_unknown_slug_with_skip_plan,
    projects_update_trashed_project,
    projects_update_slug_of_the_other_workspace,
    projects_update_foreign_workspace_slug,
    projects_update_explicit_workspace,
    projects_update_missing_slug,
    projects_update_validation_errors,
    projects_update_as_member,
    projects_update_as_guest,
    projects_update_a_created_project,
    projects_update_slug_is_never_changed,
    projects_add_milestone_minimal,
    projects_add_milestone_full,
    projects_add_milestone_sort_order_zero,
    projects_add_milestone_sort_order_string,
    projects_add_milestone_sort_order_max,
    projects_add_milestone_sort_order_over_the_column_is_a_failure_in_php,
    projects_add_milestone_sort_order_negative,
    projects_add_milestone_sort_order_not_an_integer,
    projects_add_milestone_the_same_name_twice,
    projects_add_milestone_bad_date,
    projects_add_milestone_blank_date_is_a_failure_in_php,
    projects_add_milestone_name_200,
    projects_add_milestone_name_201,
    projects_add_milestone_name_missing,
    projects_add_milestone_project_missing,
    projects_add_milestone_validation_errors,
    projects_add_milestone_unknown_project,
    projects_add_milestone_project_of_the_other_workspace,
    projects_add_milestone_trashed_project,
    projects_add_milestone_foreign_workspace_slug,
    projects_add_milestone_explicit_workspace,
    projects_add_milestone_as_member,
    projects_add_milestone_as_guest,
    projects_add_milestone_to_a_created_project,
    projects_get_after_milestones,
    projects_get_created_after_milestone,
    projects_list_at_the_end,
    projects_update_plan_204800_bytes,
    projects_get_plan_204800_bytes_is_inlined,
    projects_update_plan_204801_bytes,
    projects_get_plan_204801_bytes_is_not_inlined,
    // ---- Phase 3 task 10 ----
    cycles_list_default,
    cycles_list_view_all,
    cycles_list_view_current,
    cycles_list_view_upcoming,
    cycles_list_view_completed,
    cycles_list_view_null,
    cycles_list_view_invalid,
    cycles_list_view_not_a_string,
    cycles_list_team_lowercase,
    cycles_list_team_design,
    cycles_list_team_without_cycles,
    cycles_list_user_b,
    cycles_list_team_unknown_as_typed,
    cycles_list_team_of_the_other_workspace,
    cycles_list_team_16,
    cycles_list_team_17,
    cycles_list_team_missing,
    cycles_list_team_null,
    cycles_list_team_empty,
    cycles_list_team_not_a_string,
    cycles_list_validation_errors,
    cycles_list_as_guest,
    cycles_list_workspace_slug,
    cycles_list_workspace_slug_hides_the_other_workspaces_team,
    cycles_list_first_membership_without_a_slug,
    cycles_list_foreign_workspace_slug,
    cycles_list_unknown_workspace_slug,
    cycles_get_overlap,
    cycles_get_number_as_string,
    cycles_get_team_lowercase,
    cycles_get_dataset_cycle,
    cycles_get_past_with_a_leaver_assignee,
    cycles_get_completed,
    cycles_get_upcoming_without_issues,
    cycles_get_closed_early_is_still_current,
    cycles_get_design_cycle,
    cycles_get_same_number_other_team,
    cycles_get_user_b,
    cycles_get_number_not_found,
    cycles_get_number_beyond_the_column,
    cycles_get_number_of_the_other_workspace,
    cycles_get_team_unknown,
    cycles_get_number_zero,
    cycles_get_number_negative,
    cycles_get_number_not_an_integer,
    cycles_get_number_float,
    cycles_get_number_missing,
    cycles_get_team_missing,
    cycles_get_validation_errors,
    cycles_get_workspace_slug,
    cycles_get_other_workspace_cycle_through_the_slug,
    cycles_get_foreign_workspace_slug,
    cycles_get_unknown_workspace_slug,
    cycles_create_minimal,
    cycles_create_next_number_again,
    cycles_create_full,
    cycles_create_next_number_after_a_gap,
    cycles_create_number_as_string,
    cycles_create_same_day,
    cycles_create_with_times,
    cycles_create_name_200,
    cycles_create_name_201,
    cycles_create_name_null_is_the_default,
    cycles_create_name_empty_is_kept,
    cycles_create_number_taken,
    cycles_create_number_taken_in_another_team_is_free,
    cycles_create_number_beyond_the_column,
    cycles_create_number_zero,
    cycles_create_number_negative,
    cycles_create_number_not_an_integer,
    cycles_create_ends_before_starts,
    cycles_create_dates_missing,
    cycles_create_ends_missing,
    cycles_create_starts_missing,
    cycles_create_dates_not_dates,
    cycles_create_dates_not_strings,
    cycles_create_description_not_a_string,
    cycles_create_team_unknown,
    cycles_create_team_of_the_other_workspace,
    cycles_create_team_missing,
    cycles_create_team_17,
    cycles_create_validation_errors,
    cycles_create_as_member,
    cycles_create_as_guest,
    cycles_create_user_b,
    cycles_create_workspace_slug,
    cycles_create_other_workspace_team_through_the_slug,
    cycles_create_foreign_workspace_slug,
    cycles_create_unknown_workspace_slug,
    cycles_list_after_the_creates,
    cycles_get_the_created_cycle,
    initiatives_list_default,
    initiatives_list_state_active,
    initiatives_list_state_planned,
    initiatives_list_state_completed,
    initiatives_list_state_canceled_matches_nothing,
    initiatives_list_state_empty_is_no_filter,
    initiatives_list_state_null_is_no_filter,
    initiatives_list_state_invalid,
    initiatives_list_state_not_a_string,
    initiatives_list_limit_1,
    initiatives_list_limit_2,
    initiatives_list_limit_string,
    initiatives_list_limit_100,
    initiatives_list_limit_0,
    initiatives_list_limit_101,
    initiatives_list_limit_not_an_integer,
    initiatives_list_limit_float,
    initiatives_list_validation_errors,
    initiatives_list_user_b,
    initiatives_list_as_guest,
    initiatives_list_workspace_slug,
    initiatives_list_first_membership_without_a_slug,
    initiatives_list_foreign_workspace_slug,
    initiatives_list_unknown_workspace_slug,
    initiatives_create_minimal,
    initiatives_create_full,
    initiatives_create_completed_is_never_stamped,
    initiatives_create_canceled_is_never_stamped,
    initiatives_create_owner_by_email,
    initiatives_create_owner_by_id,
    initiatives_create_owner_blank_is_none,
    initiatives_create_owner_not_a_member,
    initiatives_create_owner_who_left,
    initiatives_create_owner_unknown_email,
    initiatives_create_owner_unknown_id,
    initiatives_create_owner_zero,
    initiatives_create_owner_too_long,
    initiatives_create_name_with_accents_and_symbols,
    initiatives_create_name_only_symbols,
    initiatives_create_name_200,
    initiatives_create_name_201,
    initiatives_create_name_missing,
    initiatives_create_name_empty,
    initiatives_create_name_not_a_string,
    initiatives_create_state_invalid,
    initiatives_create_state_null_is_planned,
    initiatives_create_color_9,
    initiatives_create_color_10_is_a_failure_in_php,
    initiatives_create_color_33,
    initiatives_create_color_empty_is_kept,
    initiatives_create_icon_64,
    initiatives_create_icon_65,
    initiatives_create_description_empty_is_kept,
    initiatives_create_dates_not_dates,
    initiatives_create_target_before_start_is_allowed,
    initiatives_create_dates_with_times,
    initiatives_create_same_slug_stem_twice,
    initiatives_create_validation_errors,
    initiatives_create_as_member,
    initiatives_create_as_guest,
    initiatives_create_user_b,
    initiatives_create_workspace_slug,
    initiatives_create_owner_of_the_other_workspace_through_the_slug,
    initiatives_create_foreign_workspace_slug,
    initiatives_create_unknown_workspace_slug,
    initiatives_list_after_the_creates,
    views_list_user_a,
    views_list_user_c,
    views_list_guest,
    views_list_user_b,
    views_list_user_e_first_membership,
    views_list_user_e_workspace_slug,
    views_list_foreign_workspace_slug,
    views_list_unknown_workspace_slug,
    views_list_workspace_slug_not_a_string,
    board_overview_user_a,
    board_overview_user_c,
    board_overview_guest,
    board_overview_user_b,
    board_overview_user_e_first_membership,
    board_overview_user_e_workspace_slug,
    board_overview_user_e_own_slug,
    board_overview_foreign_workspace_slug,
    board_overview_unknown_workspace_slug,
    board_overview_blank_workspace_slug_is_the_first_membership,
    cycles_create_date_plain,
    cycles_create_date_t_and_z,
    cycles_create_date_offset_plus,
    cycles_create_date_offset_minus,
    cycles_create_date_offset_no_colon,
    cycles_create_date_fraction,
    cycles_create_date_space_no_seconds,
    cycles_create_date_lowercase_t,
    cycles_create_date_garbage,
    cycles_create_date_word_tomorrow,
    cycles_create_date_impossible_day,
    cycles_create_date_mixed_forms_in_order,
    cycles_create_date_mixed_forms_out_of_order,
    cycles_create_date_end_one_second_before,
    initiatives_create_date_plain,
    initiatives_create_date_t_and_z,
    initiatives_create_date_offset_plus,
    initiatives_create_date_offset_minus,
    initiatives_create_date_offset_no_colon,
    initiatives_create_date_fraction,
    initiatives_create_date_space_no_seconds,
    initiatives_create_date_lowercase_t,
    initiatives_create_date_garbage,
    initiatives_create_date_word_tomorrow,
    initiatives_create_date_impossible_day,
    issues_update_date_form_plain,
    issues_update_date_form_t_and_z,
    issues_update_date_form_offset_plus,
    issues_update_date_form_offset_minus,
    issues_update_date_form_space_time,
    issues_update_date_form_garbage,
    issues_update_date_form_null,
    cycles_create_date_bare_number,
    cycles_create_date_numeric_string,
    cycles_create_date_us_slashes,
    cycles_create_date_bare_number_with_a_date,
    initiatives_create_date_bare_number,
    initiatives_create_date_numeric_string,
    initiatives_create_date_us_slashes,
    issues_update_date_form_bare_number,
    // ---- end Phase 3 task 10 ----
    // ---- Phase 4 task 3: mcp-calls-graphs-ingest.json ----
    graphs_schema_all,
    graphs_schema_topic_all,
    graphs_schema_topic_graph,
    graphs_schema_topic_reference,
    graphs_schema_topic_function,
    graphs_schema_topic_resource,
    graphs_schema_topic_edge,
    graphs_schema_topic_keys,
    graphs_schema_topic_vocabulary,
    graphs_schema_topic_relations,
    graphs_schema_topic_example,
    graphs_schema_topic_unknown,
    graphs_schema_topic_upper_case,
    graphs_schema_topic_null,
    graphs_schema_topic_empty,
    graphs_schema_topic_number,
    graphs_schema_as_a_guest,
    graphs_attach_issue,
    graphs_attach_issue_again_lower_case_key_replaces,
    graphs_attach_issue_trailing_newline,
    graphs_attach_issue_surrounding_spaces,
    graphs_attach_issue_leading_zeros,
    graphs_attach_issue_past_php_int_max,
    graphs_attach_issue_number_zero,
    graphs_attach_issue_unknown_number,
    graphs_attach_issue_unknown_team,
    graphs_attach_issue_invalid_identifier,
    graphs_attach_issue_identifier_with_digits_in_the_key,
    graphs_attach_issue_identifier_with_an_accent,
    graphs_attach_issue_trashed,
    graphs_attach_issue_archived,
    graphs_attach_issue_of_another_workspace,
    graphs_attach_project_by_slug,
    graphs_attach_project_slug_in_upper_case,
    graphs_attach_project_trashed,
    graphs_attach_project_of_another_workspace,
    graphs_attach_project_unknown,
    graphs_attach_milestone_by_id,
    graphs_attach_milestone_by_id_with_a_leading_zero,
    graphs_attach_milestone_by_id_zero,
    graphs_attach_milestone_by_id_in_its_project,
    graphs_attach_milestone_by_id_in_another_project,
    graphs_attach_milestone_by_id_of_another_workspace,
    graphs_attach_milestone_by_id_of_a_trashed_project,
    graphs_attach_milestone_by_name,
    graphs_attach_milestone_by_name_without_project,
    graphs_attach_milestone_by_name_blank_project,
    graphs_attach_milestone_by_name_null_project,
    graphs_attach_milestone_by_name_ambiguous,
    graphs_attach_milestone_by_name_missing,
    graphs_attach_milestone_by_name_project_slug_spaced,
    graphs_attach_milestone_unknown_project,
    graphs_attach_milestone_project_of_another_workspace,
    graphs_attach_milestone_of_a_trashed_project_by_name,
    graphs_attach_owner_type_invalid,
    graphs_attach_owner_missing,
    graphs_attach_owner_not_a_string,
    graphs_attach_owner_too_long,
    graphs_attach_project_slug_too_long,
    graphs_attach_owner_validation_errors,
    graphs_attach_unknown_workspace,
    graphs_attach_workspace_of_another_member,
    graphs_attach_as_a_member_keeps_the_creator,
    graphs_attach_as_a_guest,
    graphs_attach_title_in_another_letter_case_replaces,
    graphs_attach_same_title_on_another_owner_is_another_graph,
    graphs_attach_in_workspace_b,
    graphs_attach_empty_payload,
    graphs_attach_graph_fields_invalid,
    graphs_attach_graph_fields_wrong_types,
    graphs_attach_graph_fields_blank,
    graphs_attach_summary_2000_multibyte,
    graphs_attach_repo_too_long,
    graphs_attach_repo_leading_dot,
    graphs_attach_repo_trailing_newline,
    graphs_attach_references_not_an_array_is_a_500_in_php,
    graphs_attach_references_a_number_is_a_500_in_php,
    graphs_attach_references_empty,
    graphs_attach_references_301,
    graphs_attach_resources_not_an_array_is_a_500_in_php,
    graphs_attach_resources_301,
    graphs_attach_edges_not_an_array,
    graphs_attach_edges_2001,
    graphs_attach_resources_and_edges_null,
    graphs_attach_resources_and_edges_missing,
    graphs_attach_reference_not_an_array,
    graphs_attach_reference_empty_object,
    graphs_attach_reference_missing_everything_but_its_id,
    graphs_attach_reference_ids,
    graphs_attach_reference_ids_distinct,
    graphs_attach_reference_id_distinct_with_a_number,
    graphs_attach_references_as_an_object,
    graphs_attach_references_as_an_object_valid,
    graphs_attach_reference_files_unsafe,
    graphs_attach_reference_vocabularies,
    graphs_attach_reference_texts,
    graphs_attach_reference_class_fields,
    graphs_attach_reference_functions_missing_or_wrong,
    graphs_attach_function_fields,
    graphs_attach_resource_fields,
    graphs_attach_resource_id_matches_a_non_string_reference_id,
    graphs_attach_resource_without_id_matches_a_null_reference_id_is_a_500_in_php,
    graphs_attach_reference_lists,
    graphs_attach_function_texts,
    graphs_attach_resource_id_array_matches_a_reference_id_array_is_a_500_in_php,
    graphs_attach_edge_fields,
    graphs_attach_edge_endpoint_unknown,
    graphs_attach_edge_endpoints_cut_at_25,
    graphs_attach_edges_as_an_object,
    graphs_attach_edges_as_an_object_endpoints,
    graphs_attach_edge_to_the_file_of_a_class_reference_in_the_same_payload,
    graphs_attach_edge_to_a_key_of_the_same_payload,
    graphs_attach_edge_to_an_existing_canonical_key,
    graphs_attach_edge_to_a_key_only_in_another_workspace,
    graphs_attach_edges_deduplicated_first_label_wins,
    graphs_attach_problems_cut_at_25,
    graphs_attach_schema_problems_hide_edge_problems,
    graphs_attach_writes_nodes_texts_and_meta,
    graphs_attach_shared_node_latest_values_win,
    graphs_attach_identical_second_attach_keeps_updated_at,
    graphs_attach_class_key_becomes_a_function_without_class,
    graphs_attach_function_key_becomes_a_class_again,
    graphs_attach_empty_class_with_null_namespace_and_type_is_a_class,
    graphs_attach_empty_class_without_namespace_is_a_500_in_php,
    graphs_attach_the_schema_example,
    graphs_attach_the_schema_example_again,
    graphs_attach_function_key_of_1024,
    graphs_attach_function_key_longer_than_1024_is_a_500_in_php,
    graphs_attach_arrays_of_100,
    graphs_attach_arrays_of_101,
    graphs_attach_2000_functions,
    graphs_attach_2001_functions,
    graphs_attach_2001_functions_with_other_problems,
    // ---- end Phase 4 task 3 ----
    // ---- Phase 4 task 4: mcp-calls-graphs-read.json ----
    graphs_read_setup_alpha,
    graphs_read_setup_beta,
    graphs_read_setup_animo,
    graphs_read_setup_zeta,
    graphs_read_setup_milestone,
    graphs_read_setup_b,
    graphs_list_issue_with_three_graphs,
    graphs_list_issue_lower_case_key,
    graphs_list_issue_without_graphs,
    graphs_list_project_with_one_graph,
    graphs_list_milestone_by_name,
    graphs_list_milestone_by_id,
    graphs_list_milestone_name_without_project,
    graphs_list_issue_trashed,
    graphs_list_issue_of_another_workspace,
    graphs_list_project_of_another_workspace,
    graphs_list_milestone_of_another_workspace,
    graphs_list_owner_type_invalid,
    graphs_list_owner_missing,
    graphs_list_as_a_guest,
    graphs_list_in_workspace_b,
    graphs_get_project_graph,
    graphs_get_issue_graph,
    graphs_get_milestone_graph,
    graphs_get_as_a_guest,
    graphs_get_of_another_workspace,
    graphs_get_unknown_id,
    graphs_get_id_zero,
    graphs_get_id_negative,
    graphs_get_id_not_a_number,
    graphs_get_id_numeric_string,
    graphs_get_id_past_php_int_max,
    graphs_get_id_missing,
    graphs_delete_without_confirm,
    graphs_delete_confirm_false,
    graphs_delete_confirm_null,
    graphs_delete_confirm_one,
    graphs_delete_confirm_string_one,
    graphs_delete_confirm_string_true,
    graphs_delete_of_another_workspace,
    graphs_delete_unknown_id,
    graphs_delete_id_zero,
    graphs_delete_id_negative,
    graphs_delete_id_not_a_number,
    graphs_delete_id_past_php_int_max,
    graphs_delete_confirm_true,
    graphs_delete_again,
    graphs_get_after_delete,
    graphs_list_after_delete,
    graphs_get_project_graph_after_delete,
    graphs_delete_as_a_guest,
    graphs_list_after_the_guests_delete,
    graphs_list_b_after_the_deletes,
    // ---- end Phase 4 task 4 ----
    // ---- Phase 4 task 5 ----
    graphs_map_setup_checkout,
    graphs_map_setup_invoices,
    graphs_map_setup_reporting,
    graphs_map_setup_dashboard,
    graphs_map_setup_archived,
    graphs_map_setup_zeta,
    graphs_map_setup_shipped,
    graphs_map_setup_gamma,
    graphs_map_setup_trashed_work,
    graphs_map_setup_many,
    graphs_map_setup_capture,
    graphs_map_setup_read_only,
    graphs_map_setup_b,
    graphs_map_setup_eng2_done,
    graphs_map_setup_zeta_completed,
    graphs_map_setup_trash_eng6,
    graphs_map_node_by_file,
    graphs_map_node_by_class,
    graphs_map_node_by_class_other_case,
    graphs_map_node_by_namespace,
    graphs_map_node_by_file_and_class,
    graphs_map_node_by_function,
    graphs_map_node_by_function_and_file,
    graphs_map_node_by_key,
    graphs_map_node_resource_by_key,
    graphs_map_node_key_wins_over_file,
    graphs_map_node_of_a_trashed_owner,
    graphs_map_node_many_matches,
    graphs_map_node_without_criteria,
    graphs_map_node_key_zero,
    graphs_map_node_empty_criteria,
    graphs_map_node_null_criteria,
    graphs_map_node_class_zero_with_file,
    graphs_map_node_not_found_non_ascii,
    graphs_map_node_missing_key,
    graphs_map_node_key_only_in_b,
    graphs_map_node_file_only_in_b,
    graphs_map_node_as_a_guest,
    graphs_map_node_in_b,
    graphs_map_neighbors_default_depth,
    graphs_map_neighbors_depth_2,
    graphs_map_neighbors_depth_3,
    graphs_map_neighbors_depth_string,
    graphs_map_neighbors_context,
    graphs_map_neighbors_by_file,
    graphs_map_neighbors_isolated,
    graphs_map_neighbors_several_matches,
    graphs_map_neighbors_not_found,
    graphs_map_neighbors_depth_4,
    graphs_map_path_two_steps,
    graphs_map_path_through_data,
    graphs_map_path_same_node,
    graphs_map_path_no_path,
    graphs_map_path_without_to,
    graphs_map_path_to_zero,
    graphs_map_path_to_empty,
    graphs_map_path_to_missing,
    graphs_map_path_to_only_in_b,
    graphs_map_path_from_missing,
    graphs_map_path_from_several,
    graphs_map_hotspots_default_in_b,
    graphs_map_hotspots_limit_1,
    graphs_map_hotspots_limit_100,
    graphs_map_hotspots_context,
    graphs_map_hotspots_kind,
    graphs_map_hotspots_context_and_kind,
    graphs_map_hotspots_limit_0,
    graphs_map_hotspots_limit_101,
    graphs_map_hotspots_kind_invalid,
    graphs_map_hotspots_context_invalid,
    graphs_map_subgraph_project,
    graphs_map_subgraph_milestone,
    graphs_map_subgraph_both,
    graphs_map_subgraph_both_disjoint,
    graphs_map_subgraph_context,
    graphs_map_subgraph_completed_project,
    graphs_map_subgraph_milestone_of_a_trashed_project,
    graphs_map_subgraph_trashed_project,
    graphs_map_subgraph_unknown_project,
    graphs_map_subgraph_project_of_b,
    graphs_map_subgraph_milestone_of_b,
    graphs_map_subgraph_unknown_milestone,
    graphs_map_subgraph_without_scope,
    graphs_map_subgraph_project_zero,
    graphs_map_subgraph_milestone_zero,
    graphs_map_subgraph_in_b,
    graphs_map_mode_missing,
    graphs_map_mode_invalid,
    graphs_map_validation_errors,
    graphs_impact_depth_1,
    graphs_impact_depth_2,
    graphs_impact_depth_3,
    graphs_impact_default_depth,
    graphs_impact_of_checkout,
    graphs_impact_read_only,
    graphs_impact_of_a_trashed_owner,
    graphs_impact_as_a_guest,
    graphs_impact_in_b,
    graphs_impact_graph_of_b,
    graphs_impact_unknown_graph,
    graphs_impact_graph_id_zero,
    graphs_impact_graph_id_string,
    graphs_impact_graph_id_missing,
    graphs_impact_depth_4,
    // ---- end Phase 4 task 5 ----
    // ---- Phase 4 final fix wave (parity I1) ----
    graphs_map_setup_beta_work,
    graphs_impact_milestone_of_a_trashed_project,
    graphs_get_milestone_of_a_trashed_project,
    graphs_map_node_milestone_of_a_trashed_project,
    // ---- end Phase 4 final fix wave ----
];

/// Every fixture case of a tool in the production registry has its test above.
#[laravel::test]
async fn every_case_of_the_ported_tools_has_a_test(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let listed = app
        .post("/mcp")
        .acting_as(&user)
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .body(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .await
        .json();
    let ported: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();

    let cases = call_cases();
    let mut expected: Vec<&str> = cases
        .iter()
        .filter(|case| ported.contains(&case["tool"].as_str().unwrap()))
        // The feed is not PHP's any more (`tests/inbox.rs` covers it); a refused workspace still is.
        .filter(|case| case["tool"] != "inbox-list" || case["response"]["isError"] == true)
        .map(|case| case["name"].as_str().unwrap())
        .collect();
    // Task branches each append to `fixture_cases!` in parallel: compare as sets, not in file order.
    let mut listed = CASES.to_vec();
    listed.sort_unstable();
    expected.sort_unstable();

    assert_eq!(listed, expected);
    Ok(())
}

/// `mcp-calls.json` is read first, then the `mcp-calls-<group>.json` files in name order; anything
/// else in the fixture directory is not a case file.
#[test]
fn case_files_are_ordered_and_filtered() {
    let names = [
        "mcp-calls-zeta.json",
        "mcp-tools-list.json",
        "mcp-calls.json",
        "mcp-calls-alpha.json",
        "mcp-calls-x.txt",
    ]
    .map(str::to_owned)
    .to_vec();

    assert_eq!(
        order_case_files(names),
        ["mcp-calls.json", "mcp-calls-alpha.json", "mcp-calls-zeta.json"]
    );
}

/// The loader finds the files that exist today (only `mcp-calls.json`) and keeps its cases in order.
#[test]
fn the_loader_reads_the_existing_case_files() {
    let files = call_case_files();

    assert_eq!(files[0], "mcp-calls.json");
    let by_file = call_cases_by_file();
    assert_eq!(by_file[0].0, "mcp-calls.json");
    assert_eq!(by_file[0].1[0]["name"], "current_default");
    assert!(by_file[0].1.iter().any(|case| case["name"] == "issues_create_valid"));
}

// ---------------------------------------------------------------------------------------------
// Behaviour the fixture shows only in part.

#[laravel::test]
async fn issues_create_happy_path(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let a = &data.a;
    let valid = call_cases()
        .into_iter()
        .find(|case| case["name"] == "issues_create_valid")
        .unwrap();

    let result = call_tool(&app, &a.user, "issues-create", valid["arguments"].clone()).await;

    assert_eq!(payload(&result)["identifier"], "ENG-4", "{result}");
    let ws = a.door().await?;
    let issue = ws
        .query::<Issue>()
        .filter(Issue::number.eq(4_u64) & Issue::team_id.eq(a.team.id))
        .first()
        .await?
        .expect("the issue is stored");
    assert_eq!(issue.title, "Add audit log export");
    assert_eq!(issue.creator_user_id, a.user.id);
    assert_eq!(issue.assignee_user_id, Some(a.user.id));
    assert_eq!(issue.workflow_state_id, a.state("Todo").id);
    assert_eq!(issue.priority, 2);
    assert_eq!(
        issue.description.as_deref(),
        Some(
            "Export the audit log as CSV.\n\n## Acceptance criteria\n\n- Dado un revisor autenticado, Cuando abre \
             una issue cerrada, Entonces ve el botón de reabrir."
        )
    );
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(a.team.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(team.issue_counter, 4, "the team counter moved with the number");

    let labels = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .get()
        .await?;
    assert_eq!(labels.iter().map(|row| row.label_id).collect::<Vec<_>>(), [a.label.id]);
    // Deviation D57: PHP's `sync()` writes no pivot timestamps; the port links labels through
    // `ws.pivot(..).attach`, which stamps them as every other label writer does.
    assert!(
        labels[0].created_at.is_some() && labels[0].updated_at.is_some(),
        "the join row is stamped (D57)"
    );

    let activity = ws
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(issue.id))
        .get()
        .await?;
    assert_eq!(activity.len(), 1);
    assert_eq!(activity[0].kind, "created");
    assert_eq!(activity[0].actor_user_id, Some(a.user.id));
    assert!(activity[0].payload.is_none());

    let plans = ws.query::<Plan>().filter(Plan::planable_id.eq(issue.id)).get().await?;
    assert_eq!(plans.len(), 1);
    let plan = &plans[0];
    assert_eq!(
        (
            plan.planable_type.as_str(),
            plan.format.as_str(),
            plan.version,
            plan.is_current
        ),
        (ISSUE_PLANABLE, "md", 1, true)
    );
    assert_eq!(plan.content, "# Plan\n\nSteps to deliver the work.");
    assert_eq!(plan.created_by_user_id, Some(a.user.id));
    assert!(plan.libs.is_none());
    Ok(())
}

#[laravel::test]
async fn issues_create_requires_plan_unless_skipped(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let arguments = |extra: Value| {
        let mut arguments = json!({ "team_key": "ENG", "title": "Planless", "skip_scrum": true });
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        arguments
    };

    let refused = call_tool(&app, &data.a.user, "issues-create", arguments(json!({}))).await;
    assert_eq!(
        error_text(&refused),
        "Plan is required. Pass plan_content (markdown or HTML), acceptance_criteria, or skip_plan=true."
    );
    let blank = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        arguments(json!({ "plan_content": "" })),
    )
    .await;
    assert!(result_is_error(&blank), "a blank plan is no plan: {blank}");

    let created = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        arguments(json!({ "skip_plan": true })),
    )
    .await;
    let created = payload(&created);
    assert_eq!(created["identifier"], "ENG-4");
    assert_eq!(created["plan"], Value::Null);
    assert_eq!(created["acceptance_criteria"], json!([]));
    Ok(())
}

#[laravel::test]
async fn issues_create_requires_gherkin_criteria(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let create = |criterion: &str| {
        json!({
            "team_key": "eng",
            "title": "Gherkin",
            "skip_plan": true,
            "acceptance_criteria": ["   ", criterion],
        })
    };

    for accepted in [
        "Given a reviewer, When they open an issue, Then they see it.",
        "dado un revisor, cuando abre una issue, entonces la ve.",
    ] {
        let result = call_tool(&app, &data.a.user, "issues-create", create(accepted)).await;
        assert_eq!(payload(&result)["acceptance_criteria"], json!([accepted]), "{result}");
    }

    let refused = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        create("Dada una revisora, Cuando abre una issue, Entonces la ve."),
    )
    .await;
    assert!(
        error_text(&refused).contains(r#"Offending line: "Dada una revisora, Cuando abre una issue, Entonces la ve.""#),
        "{refused}"
    );
    Ok(())
}

#[laravel::test]
async fn issues_create_reports_unknown_labels(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;

    let result = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        json!({
            "team_key": "ENG",
            "title": "Labels",
            "skip_plan": true,
            "skip_scrum": true,
            "labels": ["BACKEND", " backend ", "nope", "nope", "", "infra"],
        }),
    )
    .await;

    let created = payload(&result);
    assert_eq!(created["labels_applied"], json!(["backend"]));
    assert_eq!(
        created["labels_unknown"],
        json!(["nope", "infra"]),
        "B's label is unknown in A"
    );
    Ok(())
}

#[laravel::test]
async fn explicit_foreign_slug_is_an_error_not_a_fallback(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let before = issue_count(&data).await?;

    for slug in ["beta-works", "nowhere"] {
        let result = call_tool(
            &app,
            &data.a.user,
            "issues-create",
            json!({
                "workspace_slug": slug,
                "team_key": "ENG",
                "title": "Sneaky",
                "skip_plan": true,
                "skip_scrum": true,
            }),
        )
        .await;
        assert_eq!(
            error_text(&result),
            format!("Workspace '{slug}' not found or you are not a member. Available: alpha-lab.")
        );
    }

    assert_eq!(issue_count(&data).await?, before, "nothing was created in A or B");
    Ok(())
}

/// PHP's "surfaces the same slug-listing error from other workspace-scoped tools".
#[laravel::test]
async fn another_tool_lists_the_slugs_too_for_a_foreign_one(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;

    let answer = call_tool(
        &app,
        &data.a.user,
        "teams-list",
        json!({ "workspace_slug": "beta-works" }),
    )
    .await;

    assert_eq!(
        error_text(&answer),
        "Workspace 'beta-works' not found or you are not a member. Available: alpha-lab."
    );
    Ok(())
}

#[laravel::test]
async fn no_slug_uses_first_membership_by_id(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let zeta = create!(Workspace::factory() { name: "Zeta", slug: "zeta", owner: &data.b.user }).await?;
    join(&zeta, &data.a.user, "member").await?;
    join(&data.b.workspace, &data.a.user, "member").await?;

    let current = payload(&call_tool(&app, &data.a.user, "current", json!({})).await);
    assert_eq!(current["slug"], "alpha-lab", "the first membership by id");
    assert_eq!(
        current["available_workspaces"],
        json!([
            { "slug": "alpha-lab", "name": "Alpha Lab", "is_active": true },
            { "slug": "beta-works", "name": "Beta Works", "is_active": false },
            { "slug": "zeta", "name": "Zeta", "is_active": false },
        ])
    );

    let explicit = call_tool(&app, &data.a.user, "current", json!({ "workspace_slug": "beta-works" })).await;
    assert_eq!(payload(&explicit)["slug"], "beta-works");

    let loner = User::factory().create().await?;
    let none = call_tool(&app, &loner, "current", json!({})).await;
    assert_eq!(error_text(&none), "You do not belong to any workspace.");
    let none = call_tool(&app, &loner, "current", json!({ "workspace_slug": "alpha-lab" })).await;
    assert_eq!(
        error_text(&none),
        "Workspace 'alpha-lab' not found or you are not a member. Available: (none)."
    );
    Ok(())
}

/// PHP numbers within the team from `teams.issue_counter`, not from the highest number: a number
/// once handed out (to an issue since deleted, say) is never handed out again.
#[laravel::test]
async fn issues_create_numbers_from_the_team_counter(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let team_id = data.a.team.id;
    laravel::db::query!("UPDATE teams SET issue_counter = 41 WHERE id = {team_id}")
        .update()
        .await?;

    let result = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        json!({ "team_key": "ENG", "title": "Numbered", "skip_plan": true, "skip_scrum": true }),
    )
    .await;

    assert_eq!(payload(&result)["identifier"], "ENG-42");
    assert_eq!(payload(&result)["url"], "/issues/ENG-42");
    Ok(())
}

/// Decision D4: a title over the column's 255 characters is a validation error (PHP's rule said
/// 500, so 256..=500 reached the `varchar(255)` insert and answered a 500). Nothing is written and
/// the team's counter is not consumed.
#[laravel::test]
async fn issues_create_refuses_a_title_longer_than_the_column(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let ws = data.a.door().await?;
    let before = written_rows(&ws).await?;

    let reply = call(
        &app,
        &data.a.user,
        "issues-create",
        json!({
            "team_key": "ENG",
            "title": "x".repeat(256),
            "labels": ["backend"],
            "acceptance_criteria": ["Given a long title, When it is stored, Then it fails."],
            "plan_content": "# Plan",
        }),
    )
    .await;

    assert_eq!(reply["result"]["isError"], true, "{reply}");
    assert_eq!(
        text(&reply["result"]),
        "The title field must not be greater than 255 characters.",
        "PHP's message above 500, with the column's limit"
    );
    assert_eq!(
        written_rows(&ws).await?,
        before,
        "no issue, label, activity or plan row"
    );
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(data.a.team.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(team.issue_counter, 3, "the counter is not consumed");

    let next = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        json!({ "team_key": "ENG", "title": "Next", "skip_plan": true, "skip_scrum": true }),
    )
    .await;
    assert_eq!(payload(&next)["identifier"], "ENG-4", "the number was not skipped");
    Ok(())
}

/// A failure inside the write leaves nothing behind, the team's counter included. The failure is
/// injected with a counter behind the team's issues (ENG has 1 to 3, the counter is set to 2), so
/// the insert meets `(team_id, number)` after the increment, with labels, activity and a plan still
/// to write.
#[laravel::test]
async fn issues_create_is_atomic(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let ws = data.a.door().await?;
    let mut team = data.a.team.clone();
    laravel::model::update!(team { issue_counter: 2_u64 }).await?;
    let before = written_rows(&ws).await?;

    let reply = call(
        &app,
        &data.a.user,
        "issues-create",
        json!({
            "team_key": "ENG",
            "title": "Collides with ENG-3",
            "labels": ["backend"],
            "acceptance_criteria": ["Given a taken number, When it is stored, Then it fails."],
            "plan_content": "# Plan",
        }),
    )
    .await;

    assert_eq!(
        reply["error"],
        json!({ "code": -32603, "message": "Something went wrong while processing the request." }),
        "PHP's answer to an exception, with nothing of the cause: {reply}"
    );
    assert_eq!(
        written_rows(&ws).await?,
        before,
        "no issue, label, activity or plan row"
    );
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(data.a.team.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(team.issue_counter, 2, "the counter is not consumed");
    Ok(())
}

/// Two creates in one team never share a number: `ws.increment` holds the team row's lock until the
/// transaction ends. The test harness pins every query of a test to one connection inside the
/// test's own transaction, so the two requests below interleave on that connection but cannot
/// block each other on the row lock; what this proves is that interleaved calls each read the
/// counter they incremented. The cross-connection lock is InnoDB's `UPDATE` semantics (see
/// `CurrentWorkspace::increment`).
#[laravel::test]
async fn concurrent_issue_creates_get_distinct_numbers(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let arguments = |title: &str| json!({ "team_key": "ENG", "title": title, "skip_plan": true, "skip_scrum": true });

    let (first, second) = tokio::join!(
        call_tool(&app, &data.a.user, "issues-create", arguments("First")),
        call_tool(&app, &data.a.user, "issues-create", arguments("Second")),
    );

    let mut numbers = vec![
        payload(&first)["identifier"].as_str().unwrap().to_owned(),
        payload(&second)["identifier"].as_str().unwrap().to_owned(),
    ];
    numbers.sort();
    assert_eq!(numbers, ["ENG-4", "ENG-5"]);
    let ws = data.a.door().await?;
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(data.a.team.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(team.issue_counter, 5);
    Ok(())
}

/// A blank estimate passes validation (blank values skip the rules) and then fails where PHP's
/// `double` column refuses it, like the blank priority of the fixture case `issues_create_blank_priority`.
#[laravel::test]
async fn issues_create_blank_estimate_is_a_failure(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let ws = data.a.door().await?;
    let before = written_rows(&ws).await?;

    let reply = call(
        &app,
        &data.a.user,
        "issues-create",
        json!({ "team_key": "ENG", "title": "Blank", "estimate": "  ", "skip_plan": true, "skip_scrum": true }),
    )
    .await;

    assert_eq!(reply["error"]["code"], -32603, "{reply}");
    assert_eq!(written_rows(&ws).await?, before);
    Ok(())
}

/// Rows of the tables `issues-create` writes, in one workspace.
async fn written_rows(ws: &app::core::workspace::CurrentWorkspace) -> laravel::Result<[usize; 4]> {
    Ok([
        ws.query_with_trashed::<Issue>().get().await?.len(),
        ws.query::<IssueLabel>().get().await?.len(),
        ws.query::<IssueActivity>().get().await?.len(),
        ws.query::<Plan>().get().await?.len(),
    ])
}

// ---------------------------------------------------------------------------------------------
// Ported from the PHP suite (tests/Feature/Mcp/{Issues,PlanAttachmentTest}.php), create paths only.

fn quick(extra: Value) -> Value {
    let mut arguments = json!({ "team_key": "ENG", "title": "Ported", "skip_plan": true, "skip_scrum": true });
    arguments
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    arguments
}

/// IssuesScrumFieldsTest: "creates an issue with an estimate and a parent in one call", "renders
/// acceptance criteria even with no description supplied"; PlanAttachmentTest: "creates an issue
/// with an HTML plan and stores libs".
#[laravel::test]
async fn issues_create_with_estimate_parent_criteria_and_html_plan(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let result = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        json!({
            "team_key": "ENG",
            "title": "Story",
            "estimate": 3,
            "parent": "eng-1",
            "acceptance_criteria": ["Given a story, When it is created, Then it has a parent."],
            "plan_content": "<pre class=\"mermaid\">graph TD; A-->B</pre>",
            "plan_format": "html",
            "plan_libs": ["mermaid", "mermaid"],
        }),
    )
    .await;

    let created = payload(&result);
    // PHP writes `3` (p3-1-core-create-numbers.json; review 3.1 M6).
    assert_eq!(created["estimate"], json!(3));
    assert_eq!(created["parent"], "ENG-1");
    assert_eq!(created["plan"]["format"], "html");
    assert_eq!(created["plan"]["libs"], json!(["mermaid"]));
    let ws = data.a.door().await?;
    let issue = ws
        .query::<Issue>()
        .filter(Issue::title.eq("Story"))
        .first()
        .await?
        .unwrap();
    assert_eq!(issue.parent_issue_id, Some(data.a.issues[0].id));
    assert_eq!(issue.estimate, Some(3.0));
    assert_eq!(
        issue.description.as_deref(),
        Some("## Acceptance criteria\n\n- Given a story, When it is created, Then it has a parent.")
    );
    Ok(())
}

/// IssuesScrumFieldsTest: "rejects a parent that does not exist in the workspace".
#[laravel::test]
async fn issues_create_rejects_an_unknown_parent(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;

    let missing = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        quick(json!({ "parent": "ENG-999" })),
    )
    .await;
    assert_eq!(error_text(&missing), "Parent issue: ENG-999 not found.");
    let team = call_tool(&app, &data.a.user, "issues-create", quick(json!({ "parent": "XYZ-1" }))).await;
    assert_eq!(
        error_text(&team),
        "Parent issue: Team 'XYZ' not found in workspace 'alpha-lab'."
    );
    Ok(())
}

/// IssueMilestonesTest: "creates an issue already linked to a milestone", by name and by id, and
/// the refusals (another project's milestone, no project, an ambiguous name).
#[laravel::test]
async fn issues_create_milestone_rules(app: Application) -> laravel::Result<()> {
    use app::modules::projects::models::{Project, ProjectMilestone};

    let data = php_dataset(&app).await?;
    let a = &data.a;
    let other = create!(Project::factory() { workspace: &a.workspace, name: "Other", slug: "other" }).await?;
    create!(ProjectMilestone::factory() { project: &other, name: "Gamma" }).await?;
    let ws = a.door().await?;

    for reference in ["alpha", &a.milestone.id.to_string()] {
        let result = call_tool(
            &app,
            &a.user,
            "issues-create",
            quick(json!({ "title": format!("In {reference}"), "project_slug": "platform", "milestone": reference })),
        )
        .await;
        assert_eq!(result["isError"], false, "{result}");
        let issue = ws
            .query::<Issue>()
            .filter(Issue::title.eq(format!("In {reference}")))
            .first()
            .await?
            .unwrap();
        assert_eq!(issue.project_milestone_id, Some(a.milestone.id));
    }

    let elsewhere = call_tool(
        &app,
        &a.user,
        "issues-create",
        quick(json!({ "project_slug": "platform", "milestone": "Gamma" })),
    )
    .await;
    assert_eq!(
        error_text(&elsewhere),
        format!(
            "Milestone 'Gamma' not found in project 'Platform'. Available: Alpha (id {}).",
            a.milestone.id
        )
    );

    let no_project = call_tool(&app, &a.user, "issues-create", quick(json!({ "milestone": "Alpha" }))).await;
    assert!(error_text(&no_project).contains("has no project"), "{no_project}");

    let twin = create!(ProjectMilestone::factory() { project: &a.project, name: "ALPHA", sort_order: 1_u32 }).await?;
    let ambiguous = call_tool(
        &app,
        &a.user,
        "issues-create",
        quick(json!({ "project_slug": "platform", "milestone": "Alpha" })),
    )
    .await;
    assert_eq!(
        error_text(&ambiguous),
        format!(
            "Milestone name 'Alpha' is ambiguous in project 'Platform'. Pass its id instead: Alpha (id {}), ALPHA (id {}).",
            a.milestone.id, twin.id
        )
    );
    Ok(())
}

/// PlanAttachmentTest: "rejects an invalid plan_libs value", "rejects plan_libs when plan_format is md".
#[laravel::test]
async fn issues_create_plan_libs_validation(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let plan = |format: &str, libs: Value| {
        quick(json!({ "plan_content": "<p>x</p>", "plan_format": format, "plan_libs": libs }))
    };

    let unknown = call_tool(&app, &data.a.user, "issues-create", plan("html", json!(["d3"]))).await;
    assert_eq!(error_text(&unknown), "The selected plan_libs.0 is invalid.");
    let markdown = call_tool(&app, &data.a.user, "issues-create", plan("md", json!(["mermaid"]))).await;
    assert_eq!(
        error_text(&markdown),
        "The plan libs field is prohibited unless plan format is in html."
    );
    Ok(())
}

/// IssuesLabelsTest: "rejects an assignee who is not a member of the workspace on create",
/// "accepts \"me\" as the assignee".
#[laravel::test]
async fn issues_create_assignee_must_be_a_member(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let outsider = User::factory().create().await?;

    let refused = call_tool(
        &app,
        &data.a.user,
        "issues-create",
        quick(json!({ "assignee": outsider.email })),
    )
    .await;
    assert_eq!(
        error_text(&refused),
        format!(
            "Assignee '{}' is not a member of workspace 'alpha-lab'. Only workspace members can be assigned.",
            outsider.email
        )
    );

    for reference in ["me", &data.a.user.id.to_string(), &data.a.user.email.to_uppercase()] {
        let result = call_tool(
            &app,
            &data.a.user,
            "issues-create",
            quick(json!({ "assignee": reference })),
        )
        .await;
        assert_eq!(result["isError"], false, "{reference}: {result}");
    }
    Ok(())
}

/// An issue's labels come in label id order, whatever the order they were attached in or their
/// names. PHP's eager load has no `ORDER BY`; `issue_labels` has the unique index
/// `(issue_id, label_id)`, so MySQL reading through it (or through `labels`' primary key) also
/// returns label id order.
#[laravel::test]
async fn issues_list_orders_labels_by_label_id(app: Application) -> laravel::Result<()> {
    use app::modules::teams::models::Label;

    let data = php_dataset(&app).await?;
    let a = &data.a;
    let zulu = create!(Label::factory() { team: &a.team, name: "zulu" }).await?;
    let alpha = create!(Label::factory() { team: &a.team, name: "alpha" }).await?;
    assert!(zulu.id < alpha.id);
    let issue = &a.issues[1];
    for label in [&alpha, &zulu] {
        create!(IssueLabel::factory() { issue_id: issue.id, label_id: label.id }).await?;
    }

    let listed = payload(&call_tool(&app, &a.user, "issues-list", json!({ "team": "ENG" })).await);

    let row = listed["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["identifier"] == "ENG-2")
        .unwrap();
    assert_eq!(row["labels"], json!(["zulu", "alpha"]));
    Ok(())
}

#[derive(laravel::model::Fill)]
#[fills(Issue)]
struct Archive {
    archived_at: Option<laravel::time::Timestamp>,
}

/// PHP's `withCount('issues')` applies `Issue`'s global scopes, `SoftDeletes` among them, and no
/// archive scope exists: a soft-deleted issue does not count, an archived one does.
#[laravel::test]
async fn teams_list_counts_archived_issues_but_not_trashed_ones(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let ws = data.a.door().await?;
    ws.trash(&data.a.issues[2]).await?;
    ws.update(
        &data.a.issues[1],
        Archive {
            archived_at: Some(laravel::now().into()),
        },
    )
    .await?;

    let listed = payload(&call_tool(&app, &data.a.user, "teams-list", json!({})).await);

    assert_eq!(listed["data"][0]["key"], "ENG");
    assert_eq!(
        listed["data"][0]["issue_count"], 2,
        "3 issues, one trashed, one archived"
    );
    Ok(())
}

fn result_is_error(result: &Value) -> bool {
    result["isError"] == true
}

async fn issue_count(data: &PhpDataset) -> laravel::Result<(usize, usize)> {
    Ok((
        data.a.door().await?.query::<Issue>().get().await?.len(),
        data.b.door().await?.query::<Issue>().get().await?.len(),
    ))
}
