//! The tools the fork added for a workspace's settings: teams, labels, views, invitations and join
//! requests (HaTRuM's `TeamsMcpToolsTest`, `ViewsMcpToolsTest`, `WorkspaceMcpToolsTest`).

mod support;

use app::models::User;

use app::modules::teams::models::{IssueLabel, Label, TeamMember};
use app::modules::views::models::IssueView;
use app::modules::workspaces::mails::{WorkspaceInvitationMail, WorkspaceJoinDecisionMail};
use app::modules::workspaces::models::{WorkspaceInvitation, WorkspaceMember};
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, payload};
use support::{WsFixture, join, two_workspaces};

async fn done(app: &Application, user: &User, tool: &str, arguments: Value) -> Value {
    payload(&call_tool(app, user, tool, arguments).await)
}

async fn refused(app: &Application, user: &User, tool: &str, arguments: Value) -> String {
    error_text(&call_tool(app, user, tool, arguments).await).to_owned()
}

async fn member(ws: &WsFixture, role: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    join(&ws.workspace, &user, role).await?;
    Ok(user)
}

#[laravel::test]
async fn settings_are_for_owners_and_admins(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let editor = member(&a, "member").await?;
    let admin = member(&a, "admin").await?;
    for (tool, arguments) in [
        ("teams-update", json!({ "team_key": "AAA", "name": "X" })),
        ("teams-members", json!({ "team_key": "AAA", "action": "list" })),
        ("labels-update", json!({ "label": "x", "name": "y" })),
        ("labels-delete", json!({ "label": "x", "confirm": true })),
        ("workspace-update", json!({ "name": "X" })),
        (
            "workspace-invite",
            json!({ "email": "new@example.test", "confirm": true }),
        ),
        ("workspace-requests", json!({ "action": "list" })),
    ] {
        let text = refused(&app, &editor, tool, arguments).await;
        assert_eq!(text, "Only owners or admins can do this.", "{tool}");
    }
    done(
        &app,
        &admin,
        "teams-members",
        json!({ "team_key": "AAA", "action": "list" }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn a_team_its_people_and_the_workspace(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let changes = json!({ "team_key": "engineering", "name": "Producto", "color": "22c55e", "description": "", "github_repo_full_name": "acme/web", "sprint_length_weeks": 3 });
    let team = &done(&app, &a.user, "teams-update", changes).await["team"];
    assert_eq!(
        (&team["key"], &team["name"], &team["color"]),
        (&json!("AAA"), &json!("Producto"), &json!("#22c55e"))
    );
    assert_eq!(team["sprint_length_weeks"], 3);
    for (wrong, expected) in [
        (
            json!({ "team_key": "AAA", "sprint_length_weeks": 9 }),
            "sprint length weeks",
        ),
        (
            json!({ "team_key": "AAA", "github_repo_full_name": "nope" }),
            "github repo full name",
        ),
        (json!({ "team_key": "BBB", "name": "X" }), "There is no team “BBB”"),
        (json!({ "team_key": "AAA" }), "There is nothing to change"),
    ] {
        let text = refused(&app, &a.user, "teams-update", wrong).await;
        assert!(text.contains(expected), "{text}");
    }

    let person = member(&a, "member").await?;
    let who = |action: &str, user: &str| json!({ "team_key": "AAA", "action": action, "user": user, "role": "lead" });
    let reply = done(&app, &a.user, "teams-members", who("add", &person.email)).await;
    assert_eq!(
        reply["members"],
        json!([{ "name": person.name, "email": person.email, "role": "lead" }])
    );
    let text = refused(&app, &a.user, "teams-members", who("add", &b.user.email)).await;
    assert!(text.contains("workspace-invite"), "{text}");
    done(&app, &a.user, "teams-members", who("remove", &person.email)).await;
    assert!(
        !TeamMember::query()
            .filter(TeamMember::team_id.eq(a.team.id))
            .exists()
            .await?
    );

    let slug = a.workspace.slug.clone();
    let renamed = done(
        &app,
        &a.user,
        "workspace-update",
        json!({ "name": " Estudio ", "color": "6366f1" }),
    )
    .await;
    assert_eq!(
        renamed["workspace"],
        json!({ "slug": slug, "name": "Estudio", "color": "#6366f1" })
    );
    let cleared = done(&app, &a.user, "workspace-update", json!({ "color": "" })).await;
    assert_eq!(
        (&cleared["workspace"]["name"], &cleared["workspace"]["color"]),
        (&json!("Estudio"), &Value::Null)
    );
    Ok(())
}

#[laravel::test]
async fn a_label_is_edited_and_deleted_in_two_steps(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let label = create!(Label::factory() { team: &a.team, name: "Fallo" }).await?;
    create!(Label::factory() { team: &a.team, name: "Mejora" }).await?;
    create!(Label::factory() { team: &b.team, name: "Ajena" }).await?;
    create!(IssueLabel::factory() { issue_id: a.issues[0].id, label_id: label.id }).await?;

    let edited = done(
        &app,
        &a.user,
        "labels-update",
        json!({ "label": "fallo", "name": "Error", "color": "#ff0000" }),
    )
    .await;
    assert_eq!(
        (&edited["label"]["name"], &edited["label"]["color"]),
        (&json!("Error"), &json!("#ff0000"))
    );
    let text = refused(
        &app,
        &a.user,
        "labels-update",
        json!({ "label": "error", "name": "Mejora" }),
    )
    .await;
    assert_eq!(text, "AAA already has a label with that name. Nothing has changed.");
    refused(
        &app,
        &a.user,
        "labels-update",
        json!({ "label": "error", "color": "rojo" }),
    )
    .await;
    let text = refused(
        &app,
        &a.user,
        "labels-delete",
        json!({ "label": "ajena", "confirm": true }),
    )
    .await;
    assert!(text.contains("There is no label"), "{text}");

    let text = refused(&app, &a.user, "labels-delete", json!({ "label": "Error" })).await;
    assert!(
        text.starts_with("Nothing has been deleted.") && text.contains("(1)"),
        "{text}"
    );
    assert!(label.fresh().await?.is_some());
    let reply = done(
        &app,
        &a.user,
        "labels-delete",
        json!({ "label": "Error", "confirm": true }),
    )
    .await;
    assert_eq!(reply["issues_affected"], 1);
    assert!(label.fresh().await?.is_none());
    Ok(())
}

#[laravel::test]
async fn a_view_keeps_its_filters_by_name(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let label = create!(Label::factory() { team: &a.team, name: "Fallo" }).await?;
    let mate = member(&a, "member").await?;

    let filters =
        json!({ "team": "aaa", "assignee": mate.email, "state": "Started", "priority": "high", "labels": ["fallo"] });
    let saved = done(
        &app,
        &a.user,
        "views-save",
        json!({ "name": "Urgente", "scope": "workspace", "filters": filters }),
    )
    .await;
    let id = saved["view"]["id"].as_u64().unwrap();
    assert_eq!(
        saved["view"]["filters"],
        json!({ "team": "AAA", "assignee": mate.email, "state": "started", "priority": 2, "labels": ["Fallo"] })
    );
    let stored = IssueView::find(id).await?.unwrap();
    assert_eq!(stored.filters["assignee"], mate.id.to_string());
    assert_eq!(stored.filters["labels"], json!([label.id]));

    for (wrong, expected) in [
        (json!({ "name": "urgente" }), "You already have a view"),
        (json!({ "name": "X", "scope": "team" }), "needs team_key (AAA)"),
        (
            json!({ "name": "X", "filters": { "colour": "red" } }),
            "The filter `colour` is not valid",
        ),
        (
            json!({ "name": "X", "filters": { "state": "raro" } }),
            "The filter `state` is not valid",
        ),
        (
            json!({ "name": "X", "filters": { "assignee": b.user.email } }),
            "is not a member",
        ),
    ] {
        let text = refused(&app, &a.user, "views-save", wrong).await;
        assert!(text.contains(expected), "{text}");
    }

    // Only what is sent changes, and only its author may.
    let edited = done(
        &app,
        &a.user,
        "views-save",
        json!({ "view": "urgente", "scope": "team", "team_key": "AAA", "filters": {} }),
    )
    .await;
    assert_eq!(
        (&edited["view"]["name"], &edited["view"]["team_key"]),
        (&json!("Urgente"), &json!("AAA"))
    );
    assert_eq!(IssueView::find(id).await?.unwrap().filters, json!([]));
    for (tool, arguments) in [
        ("views-save", json!({ "view": "Urgente", "name": "Mía" })),
        ("views-delete", json!({ "view": "Urgente", "confirm": true })),
    ] {
        let text = refused(&app, &mate, tool, arguments).await;
        assert!(text.contains("Only its author"), "{text}");
    }

    let text = refused(&app, &a.user, "views-delete", json!({ "view": "Urgente" })).await;
    assert!(text.contains("Everyone who uses it"), "{text}");
    assert!(IssueView::find(id).await?.is_some());
    done(
        &app,
        &a.user,
        "views-delete",
        json!({ "view": id.to_string(), "confirm": true }),
    )
    .await;
    assert!(IssueView::find(id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn inviting_and_answering_requests_send_mail_only_when_confirmed(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let (a, _b) = two_workspaces(&app).await?;
    let invite = |email: &str, confirm: bool| json!({ "email": email, "role": "guest", "confirm": confirm });

    let text = refused(&app, &a.user, "workspace-invite", invite("New@Example.test", false)).await;
    assert!(
        text.starts_with("Nothing has been sent. new@example.test would get"),
        "{text}"
    );
    let text = refused(&app, &a.user, "workspace-invite", invite(&a.user.email, true)).await;
    assert!(text.contains("already a member"), "{text}");
    refused(&app, &a.user, "workspace-invite", invite("not an address", true)).await;
    assert!(mail.queued::<WorkspaceInvitationMail>().is_empty());
    assert_eq!(WorkspaceInvitation::query().count().await?, 0);

    let sent = done(&app, &a.user, "workspace-invite", invite("New@Example.test", true)).await;
    assert_eq!(
        (&sent["invitation"]["email"], &sent["invitation"]["role"]),
        (&json!("new@example.test"), &json!("guest"))
    );
    assert!(sent.to_string().find("token").is_none(), "{sent}");
    assert_eq!(mail.queued::<WorkspaceInvitationMail>().len(), 1);

    let mut policy = a.workspace.clone();
    update!(policy { join_policy: "request" }).await?;
    let mut asked = Vec::new();
    for _ in 0..2 {
        let person = User::factory().create().await?;
        app.post(format!("/workspaces/{}/join", a.workspace.slug))
            .acting_as(&person)
            .await
            .assert_redirect();
        asked.push(person);
    }
    let listed = done(&app, &a.user, "workspace-requests", json!({ "action": "list" })).await;
    assert_eq!(listed["requests"].as_array().unwrap().len(), 2);
    let decide =
        |action: &str, email: &str, confirm: bool| json!({ "action": action, "email": email, "confirm": confirm });
    let text = refused(
        &app,
        &a.user,
        "workspace-requests",
        decide("approve", &asked[0].email, false),
    )
    .await;
    assert!(text.contains("would become a member"), "{text}");
    assert_eq!(mail.queued::<WorkspaceJoinDecisionMail>().len(), 0);

    done(
        &app,
        &a.user,
        "workspace-requests",
        decide("approve", &asked[0].email, true),
    )
    .await;
    done(
        &app,
        &a.user,
        "workspace-requests",
        decide("reject", &asked[1].email, true),
    )
    .await;
    assert_eq!(mail.queued::<WorkspaceJoinDecisionMail>().len(), 2);
    let members = WorkspaceMember::query().filter(WorkspaceMember::workspace_id.eq(a.workspace.id));
    assert_eq!(members.pluck(WorkspaceMember::user_id).await?, [a.user.id, asked[0].id]);
    let text = refused(
        &app,
        &a.user,
        "workspace-requests",
        decide("reject", &asked[0].email, true),
    )
    .await;
    assert!(text.contains("There is no pending request"), "{text}");
    Ok(())
}
