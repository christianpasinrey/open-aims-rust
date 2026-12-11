//! The MCP read tools beyond what the PHP fixture pins (`mcp-calls-issues-read.json`, replayed in
//! `tests/mcp_tools.rs`): limits at their edges and text that must stay data.

mod support;

use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::{call_tool, payload};
use support::two_workspaces;

#[laravel::test]
async fn issues_get_cuts_a_description_after_4000_characters_only(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for (index, length) in [(0, 4000), (1, 4001)] {
        let mut issue = a.issues[index].clone();
        update!(issue {
            description: "é".repeat(length)
        })
        .await?;
    }

    let exact = payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-1" })).await);
    assert_eq!(exact["description_truncated"], false);
    assert_eq!(exact["description"].as_str().unwrap().chars().count(), 4000);

    let over = payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-2" })).await);
    assert_eq!(over["description_truncated"], true);
    assert_eq!(
        over["description"].as_str().unwrap(),
        format!("{}\n\n…(truncated)", "é".repeat(4000))
    );
    Ok(())
}

#[laravel::test]
async fn issues_get_inlines_a_plan_up_to_200_kib_only(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = &a.issues[0];
    create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE,
        planable_id: issue.id,
        format: "md",
        content: "x".repeat(200 * 1024),
        is_current: true,
    })
    .await?;

    let fits = payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-1" })).await);
    assert_eq!(fits["plan_full_content"].as_str().map(str::len), Some(200 * 1024));
    assert_eq!(fits["plan"]["content_preview"].as_str().unwrap().len(), 500);

    // A newer current plan, one byte over: the summary stays, the body is not inlined.
    create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE,
        planable_id: issue.id,
        format: "md",
        content: "y".repeat(200 * 1024 + 1),
        is_current: true,
        version: 2_u32,
    })
    .await?;
    let over = payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-1" })).await);
    assert_eq!(over["plan"]["version"], 2);
    assert!(over["plan_full_content"].is_null());
    Ok(())
}

#[laravel::test]
async fn search_and_board_issues_treat_the_text_as_data(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for query in [
        "' OR 1=1 --",
        "\"; DROP TABLE issues; --",
        "%' OR '%'='",
        "\\' OR 1=1 -- ",
    ] {
        let found = payload(&call_tool(&app, &a.user, "search", json!({ "query": query })).await);
        assert_eq!(found["results"], json!([]), "{query}");
        let listed = payload(&call_tool(&app, &a.user, "board-issues", json!({ "query": query })).await);
        assert_eq!(listed["count"], 0, "{query}");
    }
    // The table is still there and a wildcard-free term still finds the issue.
    let found = payload(&call_tool(&app, &a.user, "search", json!({ "query": "AAA-1" })).await);
    assert_eq!(found["results"][0]["identifier"], "AAA-1");
    Ok(())
}

#[laravel::test]
async fn search_matches_the_description_and_ignores_archived_issues(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let (mut described, mut archived) = (a.issues[0].clone(), a.issues[1].clone());
    update!(described {
        description: "needle in the description"
    })
    .await?;
    update!(archived {
        description: "needle",
        archived_at: laravel::now()
    })
    .await?;

    let found = payload(&call_tool(&app, &a.user, "search", json!({ "query": "needle" })).await);
    assert_eq!(found["results"].as_array().unwrap().len(), 1);
    assert_eq!(found["results"][0]["identifier"], "AAA-1");
    Ok(())
}
