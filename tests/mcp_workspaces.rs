//! `workspaces-create` and `workspaces-list`. Ports `WorkspacesCreateTest.php`; the calls that leave
//! no row are in `tests/mcp_tools.rs`.

mod support;

use app::models::User;
use app::modules::workspaces::models::Workspace;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::{call_tool, error_text, fixture, payload};
use support::{give_workspace, join};

#[laravel::test]
async fn created_workspaces_answer_as_in_php_and_are_usable(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for case in fixture("mcp-workspaces-create.json").as_array().unwrap() {
        let result = call_tool(&app, &user, "workspaces-create", case["arguments"].clone()).await;
        let mut answer = payload(&result);
        let slug = answer["slug"].as_str().unwrap().to_owned();
        let id = answer["id"].as_u64().unwrap();

        let workspace = Workspace::find_or_fail(id).await?;
        assert_eq!(
            (workspace.owner_user_id, workspace.slug.as_str()),
            (user.id, slug.as_str())
        );
        let owners: Option<i64> = db::query!(
            "SELECT COUNT(*) FROM workspace_members WHERE workspace_id = {id} AND user_id = {user.id} AND role = 'owner'"
        )
        .scalar()
        .await?;
        assert_eq!(owners, Some(1));
        let states: Option<i64> = db::query!(
            "SELECT COUNT(*) FROM workflow_states s JOIN teams t ON t.id = s.team_id WHERE t.workspace_id = {id}"
        )
        .scalar()
        .await?;
        assert_eq!(states, Some(6));
        // The slug it hands back scopes the next call...
        let teams = call_tool(&app, &user, "teams-list", json!({ "workspace_slug": slug })).await;
        assert!(teams.to_string().contains(answer["team"]["key"].as_str().unwrap()));

        answer["next"] = json!(answer["next"].as_str().unwrap().replace(&slug, "<slug>"));
        let (stem, suffix) = slug.rsplit_once('-').unwrap();
        assert_eq!(suffix.len(), 6);
        answer["slug"] = json!(format!("{stem}-<suffix>"));
        answer["id"] = json!("<id>");
        assert_eq!(answer.to_string(), case["payload"].to_string());
    }

    Ok(())
}

#[laravel::test]
async fn the_eleventh_owned_workspace_is_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    for _ in 0..10 {
        give_workspace(&user).await?;
    }

    let refused = call_tool(&app, &user, "workspaces-create", json!({ "name": "One Too Many" })).await;
    assert!(error_text(&refused).starts_with("You already own the maximum of 10 workspaces."));
    assert_eq!(Workspace::query().count().await?, 10);

    Ok(())
}

#[laravel::test]
async fn the_list_has_the_callers_workspaces_by_name_with_role_and_members(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let empty = call_tool(&app, &user, "workspaces-list", json!({})).await;
    assert_eq!(payload(&empty), json!({ "data": [] }));

    // "Ámbar" sorts among the a's, as MySQL's collation (and PHP's `orderBy`) puts it.
    for (name, role, shared) in [
        ("Zeta", "owner", false),
        ("Ámbar", "member", true),
        ("Beta", "admin", true),
    ] {
        let workspace = create!(Workspace::factory() { owner: &other, name: name }).await?;
        join(&workspace, &user, role).await?;
        if shared {
            join(&workspace, &other, "owner").await?;
        }
    }
    give_workspace(&other).await?;

    let listed = payload(&call_tool(&app, &user, "workspaces-list", json!({})).await);
    let rows: Vec<_> = listed["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap(),
                row["role"].as_str().unwrap(),
                row["member_count"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [("Ámbar", "member", 2), ("Beta", "admin", 2), ("Zeta", "owner", 1)]
    );

    Ok(())
}
