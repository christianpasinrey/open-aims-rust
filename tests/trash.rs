//! `GET /trash`, against the PHP page and against another workspace's trash.

mod support;

use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::mcp::fixture;
use support::normalize::normalize;
use support::two_workspaces;

async fn trash(app: &Application, user: &User) -> Value {
    let response = app.get("/trash").acting_as(user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    page.component("trash/Index");
    page.page().props["projects"].clone()
}

/// The world of `tools/reference/sections/p6-1-settings-mcp.php`.
#[laravel::test]
async fn the_trash_matches_the_php_page_and_shows_only_its_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let at = |time: &str| -> Timestamp { format!("2026-01-15T{time}Z").parse().unwrap() };
    create!(Project::factory() {
        workspace_id: a.workspace.id,
        name: "Platform",
        slug: "platform-live",
    })
    .await?;
    let old = create!(Project::factory() {
        workspace_id: a.workspace.id,
        name: "Old site",
        slug: "old-site",
        color: "#22c55e",
        icon: ":ship:".to_owned(),
        state: "started",
        lead_user_id: a.user.id,
        deleted_at: at("10:30:00"),
    })
    .await?;
    create!(Project::factory() {
        workspace_id: a.workspace.id,
        name: "Scrapped",
        slug: "scrapped",
        color: "#6366f1",
        icon: None,
        state: "started",
        lead_user_id: None,
        deleted_at: at("11:15:00"),
    })
    .await?;
    for (number, trashed) in [(901_u64, true), (902, true), (903, false)] {
        create!(Issue::factory() {
            workspace_id: a.workspace.id,
            team_id: a.issues[0].team_id,
            workflow_state_id: a.issues[0].workflow_state_id,
            project_id: old.id,
            creator_user_id: a.user.id,
            number: number,
            deleted_at: trashed.then(|| at("10:30:00")),
        })
        .await?;
    }

    let mut expected = fixture("inertia-trash.json")["props"]["projects"].clone();
    expected[1]["lead"]["name"] = json!(a.user.name);
    expected[1]["lead"]["email"] = json!(a.user.email);
    let actual = normalize(&json!({ "projects": trash(&app, &a.user).await }));
    assert_eq!(
        serde_json::to_string_pretty(&actual["projects"])?,
        serde_json::to_string_pretty(&expected)?
    );

    assert_eq!(
        trash(&app, &b.user).await,
        fixture("inertia-trash-empty.json")["props"]["projects"]
    );

    Ok(())
}

#[laravel::test]
async fn guests_are_sent_to_the_login_page(app: Application) {
    app.get("/trash").await.assert_redirect_to("/login");
}
