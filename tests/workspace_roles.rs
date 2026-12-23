//! Who may do what by workspace role: an owner or admin runs the workspace-wide and irreversible
//! actions, everyone but a guest the destructive everyday ones. PHP's fork: `WorkspaceRoleGatesTest`.

mod support;

use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use app::modules::teams::models::{Label, Team};
use laravel::testing::prelude::*;
use serde_json::json;
use support::mcp::{call_tool, error_text, payload};
use support::php_dataset::{PhpDataset, php_dataset};

const GUEST: &str = "Los invitados no pueden hacer esto.";

async fn joined(data: &PhpDataset, role: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    support::join(&data.a.workspace, &user, role).await?;
    Ok(user)
}

async fn a_project(app: &Application, data: &PhpDataset) -> laravel::Result<Project> {
    app.post("/projects")
        .acting_as(&data.a.user)
        .json(json!({ "name": "Web" }))
        .await;
    Project::query().filter(Project::name.eq("Web")).first_or_fail().await
}

async fn trashed(project: &Project) -> laravel::Result<bool> {
    Ok(Project::find_or_fail(project.id).await?.deleted_at.is_some())
}

#[laravel::test]
async fn only_admins_run_the_workspace_wide_actions(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let project = a_project(&app, &data).await?;
    app.delete(format!("/projects/{}", project.slug))
        .acting_as(&data.a.user)
        .await
        .assert_redirect_to("/projects");
    let team = Team::query().filter(Team::key.eq("ENG")).first_or_fail().await?;
    let label = Label::query()
        .filter(Label::team_id.eq(team.id))
        .first_or_fail()
        .await?;

    for role in ["member", "guest"] {
        let user = joined(&data, role).await?;
        app.delete(format!("/projects/{}/force", project.slug))
            .acting_as(&user)
            .await
            .assert_forbidden();
        app.patch(format!("/labels/{}", label.id))
            .acting_as(&user)
            .json(json!({ "name": "renamed" }))
            .await
            .assert_forbidden();
        app.delete(format!("/labels/{}", label.id))
            .acting_as(&user)
            .await
            .assert_forbidden();
        app.patch("/teams/ENG")
            .acting_as(&user)
            .json(json!({ "name": "Taken over" }))
            .await
            .assert_forbidden();
    }
    assert_eq!(Label::find_or_fail(label.id).await?.name, label.name);
    assert_eq!(Team::find_or_fail(team.id).await?.name, team.name);
    assert!(Project::find(project.id).await?.is_some());

    let admin = joined(&data, "admin").await?;
    app.patch(format!("/labels/{}", label.id))
        .acting_as(&admin)
        .json(json!({ "name": "renamed" }))
        .await;
    app.patch("/teams/ENG")
        .acting_as(&admin)
        .json(json!({ "name": "Renamed" }))
        .await;
    app.delete(format!("/projects/{}/force", project.slug))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/trash");

    assert_eq!(Label::find_or_fail(label.id).await?.name, "renamed");
    assert_eq!(Team::find_or_fail(team.id).await?.name, "Renamed");
    assert!(Project::find(project.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn guests_cannot_trash_or_restore(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let project = a_project(&app, &data).await?;
    let (guest, member) = (joined(&data, "guest").await?, joined(&data, "member").await?);
    let page = format!("/projects/{}", project.slug);

    app.delete("/issues/ENG-1").acting_as(&guest).await.assert_forbidden();
    app.delete(&page).acting_as(&guest).await.assert_forbidden();
    assert_eq!(Issue::query().filter(Issue::deleted_at.is_not_null()).count().await?, 0);
    assert!(!trashed(&project).await?);

    app.delete("/issues/ENG-1")
        .acting_as(&member)
        .await
        .assert_redirect_to("/issues?team=ENG");
    app.delete(&page)
        .acting_as(&member)
        .await
        .assert_redirect_to("/projects");
    assert_eq!(Issue::query().filter(Issue::deleted_at.is_not_null()).count().await?, 1);

    app.post(format!("{page}/restore"))
        .acting_as(&guest)
        .await
        .assert_forbidden();
    assert!(trashed(&project).await?);
    app.post(format!("{page}/restore"))
        .acting_as(&member)
        .await
        .assert_redirect_to(&page);
    assert!(!trashed(&project).await?);

    Ok(())
}

#[laravel::test]
async fn guests_cannot_delete_over_mcp_either(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let (guest, member) = (joined(&data, "guest").await?, joined(&data, "member").await?);

    let arguments = json!({ "identifier": "ENG-1", "confirm": true });
    let refused = call_tool(&app, &guest, "issues-delete", arguments.clone()).await;
    assert_eq!(error_text(&refused), GUEST);
    let refused = call_tool(&app, &guest, "graphs-delete", json!({ "id": 1, "confirm": true })).await;
    assert_eq!(error_text(&refused), GUEST, "before saying whether the graph exists");
    assert_eq!(Issue::query().filter(Issue::deleted_at.is_not_null()).count().await?, 0);

    let deleted = call_tool(&app, &member, "issues-delete", arguments).await;
    assert_eq!(payload(&deleted)["deleted"], true);

    Ok(())
}
