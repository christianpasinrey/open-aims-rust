//! Onboarding, workspace creation, switching, editing, the settings and members pages, and the
//! `RequireWorkspace` gate: PHP's `WorkspaceWriteController`, `OnboardingController`,
//! `WorkspaceSettingsController`, `WorkspaceMembersPageController` and `RequireWorkspace`.

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::teams::provisioner::{DefaultState, NewTeam};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use app::modules::workspaces::provisioner::create_with_first_team;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Map, Value};
use support::php_dump::php_dump_dataset;
use support::{join, two_workspaces};

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

/// `user_c` of the dump: verified, belongs to no workspace.
async fn loner() -> laravel::Result<User> {
    create!(User::factory() {
        name: "Cy Example",
        email: "cy@example.test",
        email_verified_at: laravel::now(),
    })
    .await
}

// ---------------------------------------------------------------------------
// Pages, against the fixtures dumped from PHP
// ---------------------------------------------------------------------------

#[laravel::test(app = app_named_like_php)]
async fn onboarding_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let (_a, _b) = php_dump_dataset(&app).await?;
    let cy = loner().await?;

    let response = app.get("/onboarding").acting_as(&cy).await;

    response.assert_ok();
    assert_page_equals(&response, "inertia-onboarding.json");

    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn onboarding_renders_for_a_user_with_a_workspace_too(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;

    app.get("/onboarding")
        .acting_as(&a.user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("workspace/Onboarding");

    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn settings_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;

    let response = app.get("/workspace/settings").acting_as(&a.user).await;

    response.assert_ok();
    assert_page_equals(&response, "inertia-workspace-settings.json");

    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn settings_shows_telegram_and_the_color_as_php_reads_them(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let ws = a.door().await?;
    ws.update_workspace_with(|locked| {
        // `enabled` is whatever PHP's `(bool)` makes of it; `chat_id` is passed through untouched.
        let mut edit = settings_edit(locked);
        edit.settings = Some(json!({ "color": "#ff0000", "telegram": { "enabled": "yes", "chat_id": "-100" } }));
        edit
    })
    .await?;

    app.get("/workspace/settings")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .equals("ws.color", "#ff0000")
        .equals("ws.telegram", json!({ "enabled": true, "chat_id": "-100" }));

    Ok(())
}

#[derive(laravel::model::Fill)]
#[fills(Workspace)]
struct SettingsEdit {
    name: String,
    settings: Option<Value>,
}

fn settings_edit(locked: &Workspace) -> SettingsEdit {
    SettingsEdit {
        name: locked.name.clone(),
        settings: locked.settings.clone(),
    }
}

#[laravel::test(app = app_named_like_php)]
async fn members_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let cy = loner().await?;
    join(&a.workspace, &cy, "member").await?;

    let response = app.get("/workspace/members").acting_as(&a.user).await;

    response.assert_ok();
    assert_page_equals(&response, "inertia-workspace-members.json");

    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn members_json_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let cy = loner().await?;
    join(&a.workspace, &cy, "member").await?;
    let expected = fixture("workspace-members-json.json");

    let by_query = app.get("/workspace/members?json=1").acting_as(&a.user).await;
    by_query.assert_ok();
    assert_eq!(normalize(&by_query.json()), expected["query_json"]);

    let by_accept = app
        .get("/workspace/members")
        .header("accept", "application/json")
        .acting_as(&a.user)
        .await;
    by_accept.assert_ok();
    assert_eq!(normalize(&by_accept.json()), expected["accept_json"]);

    Ok(())
}

/// The Inertia visit that asks for JSON is still the page (`! $request->header('X-Inertia')`).
#[laravel::test(app = app_named_like_php)]
async fn members_inertia_request_that_accepts_json_gets_the_page(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;

    let version = app
        .get("/workspace/members")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .page()
        .version
        .clone();

    app.get("/workspace/members")
        .header("accept", "application/json")
        .header("x-inertia", "true")
        .header("x-inertia-version", &version)
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .component("workspace/Members");

    Ok(())
}

// ---------------------------------------------------------------------------
// RequireWorkspace
// ---------------------------------------------------------------------------

#[laravel::test]
async fn a_user_without_a_workspace_is_sent_to_onboarding(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    for uri in [
        "/issues",
        "/workspace/settings",
        "/workspace/members",
        "/workspace/members?json=1",
        "/oauth/authorize",
    ] {
        app.get(uri).acting_as(&cy).await.assert_redirect_to("/onboarding");
    }

    // An Inertia visit is redirected too: only a request that expects JSON passes.
    app.get("/issues")
        .header("x-inertia", "true")
        .header("x-requested-with", "XMLHttpRequest")
        .header("accept", "text/html, application/xhtml+xml")
        .acting_as(&cy)
        .await
        .assert_redirect_to("/onboarding");

    Ok(())
}

#[laravel::test]
async fn the_onboarding_gate_lets_through_what_php_lets_through(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    app.get("/onboarding").acting_as(&cy).await.assert_ok();
    app.get("/dashboard").acting_as(&cy).await.assert_redirect_to("/issues");
    app.get("/email/verify")
        .acting_as(&cy)
        .await
        .assert_redirect_to("/dashboard");
    app.get("/user/confirm-password").acting_as(&cy).await.assert_ok();
    // Not PHP's: two-factor authentication can be turned on before onboarding (from the fork).
    let turned_on = app.post("/user/two-factor-authentication").acting_as(&cy).await;
    let location = turned_on.header("location").unwrap_or_default();
    assert!(!location.contains("/onboarding"), "{location}");
    assert!(!turned_on.status().is_server_error(), "{}", turned_on.text());
    app.get("/no-such-page").acting_as(&cy).await.assert_status(404);
    app.get("/workspace/members")
        .header("accept", "application/json")
        .acting_as(&cy)
        .await
        .assert_ok()
        .assert_json(json!({ "data": [] }));
    app.post("/workspace/switch?workspace=x")
        .acting_as(&cy)
        .await
        .assert_status(404);
    app.post("/logout")
        .acting_as(&cy)
        .await
        .assert_redirect_to("/")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_user_with_a_workspace_is_not_redirected(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    app.get("/issues").acting_as(&a.user).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_gate_leaves_guests_to_the_auth_middleware(app: Application) {
    app.get("/issues").await.assert_redirect_to("/login");
    app.get("/onboarding").await.assert_redirect_to("/login");
}

// ---------------------------------------------------------------------------
// Replay of every case the dump records in `workspaces-http.json`
// ---------------------------------------------------------------------------

/// Where this app answers differently from PHP, with the answer it gives (`docs/framework-notes.md`).
fn deviation(case: &str) -> Option<u16> {
    match case {
        // Another workspace's slug is answered like an unknown one: PHP's 403 tells a member of A
        // that B's slug exists.
        "loner_switch_unknown"
        | "loner_patch_alpha"
        | "switch_foreign"
        | "switch_foreign_body"
        | "update_foreign_slug"
        | "update_foreign_slug_invalid_body" => Some(404),
        // The issues page is Task 1.x's: here a user with no workspace that asks for JSON gets
        // the extractor's 403, where PHP renders the page with no teams.
        "loner_issues_json" => Some(403),
        _ => None,
    }
}

#[laravel::test(app = app_named_like_php)]
async fn every_workspace_case_of_the_php_dump_answers_alike(app: Application) -> laravel::Result<()> {
    let (a, b) = php_dump_dataset(&app).await?;
    let cy = loner().await?;
    let users: HashMap<&str, &User> = HashMap::from([("user_a", &a.user), ("user_b", &b.user), ("user_c", &cy)]);
    let cases = fixture("workspaces-http.json");
    let mut seen: Vec<Value> = Vec::new();
    let mut alpha_member_added = false;

    for case in cases.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        // PHP rejects a null team name, so also the onboarding form's own payload (empty team name and key); this app creates
        // the workspace, see `the_onboarding_forms_own_payload_creates_a_workspace`.
        if matches!(name, "store_ui_payload_empty_optionals" | "store_null_team_name") {
            continue;
        }
        if name == "update_as_member" && !alpha_member_added {
            join(&a.workspace, &cy, "member").await?;
            alpha_member_added = true;
        }

        let response = send(&app, users[case["as"].as_str().unwrap()], &case["request"]).await;

        let expected_status = deviation(name).unwrap_or_else(|| case["status"].as_u64().unwrap() as u16);
        assert_eq!(response.status().as_u16(), expected_status, "{name}: status");
        if deviation(name).is_none() {
            if let Some(location) = case["location"].as_str() {
                response.assert_redirect_to(location.trim_start_matches("http://<host>"));
            }
            if let Some(errors) = case["json"].get("errors") {
                assert_eq!(&response.json()["errors"], errors, "{name}: errors");
            }
        }

        // A wrong method is a 405 from the router, before any session starts.
        // PHP's route constraint `[A-Za-z0-9-]+` makes `bad_slug` no route at all, so no session.
        if deviation(name).is_none() && expected_status != 405 && name != "update_bad_slug_chars" {
            match case["session_workspace"].as_str() {
                Some(slug) => {
                    // PHP's random slug suffixes differ from this run's: match without them. Of
                    // several workspaces with the same name the one just created (a store that
                    // redirected) is the newest, the user's default the oldest.
                    let mut ids = Vec::new();
                    for workspace in Workspace::query().order_by(Workspace::id).get().await? {
                        if normalize_slug(&workspace.slug) == normalize_slug(slug) {
                            ids.push(workspace.id);
                        }
                    }
                    let created = name.starts_with("store_") && response.status().as_u16() == 302;
                    let id = if created { ids.last() } else { ids.first() }.expect("a workspace with that slug");
                    response.assert_session_has("current_workspace_id", *id);
                }
                None => {
                    response.assert_session_missing("current_workspace_id");
                }
            }
        }

        let snapshot = snapshot().await?;
        let changed: Vec<Value> = snapshot
            .iter()
            .enumerate()
            .filter(|(index, row)| seen.get(*index) != Some(row))
            .map(|(_, row)| row.clone())
            .collect();
        seen = snapshot;
        let expected: Vec<Value> = case["changed"]
            .as_array()
            .unwrap()
            .iter()
            .map(settings_decoded)
            .collect();
        assert_eq!(changed, expected, "{name}: workspaces written");
    }

    Ok(())
}

async fn send(app: &Application, user: &User, request: &Value) -> TestResponse {
    let method = request["method"].as_str().unwrap();
    let uri = request["uri"].as_str().unwrap();
    let headers = request["headers"].as_object().cloned().unwrap_or_default();
    let accept_json = headers.get("HTTP_ACCEPT").and_then(Value::as_str) == Some("application/json");

    let mut pending = match method {
        "GET" => app.get(uri),
        "POST" => app.post(uri),
        "PATCH" => app.patch(uri),
        other => panic!("unexpected method {other}"),
    };
    if accept_json && request["body"].is_null() {
        pending = pending.header("accept", "application/json");
    }
    if !request["body"].is_null() {
        pending = if accept_json {
            pending.json(&request["body"])
        } else {
            pending
                .header("content-type", "application/json")
                .body(serde_json::to_vec(&request["body"]).unwrap())
        };
    }
    for (name, value) in &headers {
        let value = value.as_str().unwrap();
        match name.as_str() {
            "HTTP_ACCEPT" if !accept_json => pending = pending.header("accept", value),
            "HTTP_ACCEPT" => {}
            "HTTP_REFERER" => pending = pending.from(&value.replace("http://localhost", "http://localhost:8000")),
            "HTTP_X_INERTIA" if value == "true" => pending = pending.header("x-inertia", value),
            "HTTP_X_REQUESTED_WITH" => pending = pending.header("x-requested-with", value),
            _ => {}
        }
    }

    pending.acting_as(user).await
}

/// Every workspace in id order, shaped like the dump's `changed` rows (without the teams, which
/// Task 1.6 provisions).
async fn snapshot() -> laravel::Result<Vec<Value>> {
    let mut rows = Vec::new();
    for workspace in Workspace::query().order_by(Workspace::id).get().await? {
        let owner = User::find(workspace.owner_user_id).await?.unwrap().email;
        let mut members = Vec::new();
        for member in WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.eq(workspace.id))
            .order_by(WorkspaceMember::id)
            .get()
            .await?
        {
            let email = User::find(member.user_id).await?.unwrap().email;
            members.push(format!("{email}:{}", member.role));
        }
        let mut teams = Vec::new();
        for team in Team::query()
            .filter(Team::workspace_id.eq(workspace.id))
            .order_by(Team::id)
            .get()
            .await?
        {
            let states = WorkflowState::query()
                .filter(WorkflowState::team_id.eq(team.id))
                .count()
                .await?;
            teams.push(format!("{}/{}/{states}", team.name, team.key));
        }
        rows.push(json!({
            "name": workspace.name,
            "slug": normalize_slug(&workspace.slug),
            "join_policy": workspace.join_policy,
            "owner": owner,
            "settings": workspace.settings,
            "members": members,
            "teams": teams,
        }));
    }
    Ok(rows)
}

/// The dump replaces a random six-character suffix (`/-[a-z0-9]{6}$/`) with `-<suffix>`.
fn normalize_slug(slug: &str) -> String {
    let bytes = slug.as_bytes();
    let suffixed = bytes.len() >= 7
        && bytes[bytes.len() - 7] == b'-'
        && bytes[bytes.len() - 6..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    if suffixed {
        format!("{}-<suffix>", &slug[..slug.len() - 7])
    } else {
        slug.to_owned()
    }
}

/// A fixture row with `settings` (stored as JSON text by PHP) decoded.
fn settings_decoded(row: &Value) -> Value {
    let mut row = row.as_object().unwrap().clone();
    if let Some(Value::String(text)) = row.get("settings").cloned() {
        row.insert("settings".to_owned(), serde_json::from_str(&text).unwrap());
    }
    Value::Object(row)
}

// ---------------------------------------------------------------------------
// Beyond PHP's tests
// ---------------------------------------------------------------------------

#[laravel::test]
async fn creating_a_workspace_makes_the_creator_its_owner(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    app.post("/workspaces")
        .json(json!({ "name": "My Space" }))
        .acting_as(&cy)
        .await
        .assert_status(302);

    let workspace = Workspace::first_where(Workspace::name.eq("My Space")).await?.unwrap();
    assert_eq!(workspace.owner_user_id, cy.id);
    assert_eq!(workspace.join_policy, "request");
    assert!(workspace.slug.starts_with("my-space-"));
    let membership = WorkspaceMember::first_where(
        WorkspaceMember::workspace_id.eq(workspace.id) & WorkspaceMember::user_id.eq(cy.id),
    )
    .await?
    .unwrap();
    assert_eq!(membership.role, "owner");

    Ok(())
}

#[laravel::test]
async fn a_new_workspace_gets_its_first_team_with_the_six_default_states(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    app.post("/workspaces")
        .json(json!({ "name": "Team Space", "team_name": "Core", "team_key": "c-o re!" }))
        .acting_as(&cy)
        .await
        .assert_redirect_to("/issues");

    let workspace = Workspace::first_where(Workspace::name.eq("Team Space")).await?.unwrap();
    let teams = Team::query().filter(Team::workspace_id.eq(workspace.id)).get().await?;
    assert_eq!(teams.len(), 1);
    assert_eq!((teams[0].name.as_str(), teams[0].key.as_str()), ("Core", "CORE"));
    let states = WorkflowState::query()
        .filter(WorkflowState::team_id.eq(teams[0].id))
        .order_by(WorkflowState::position)
        .get()
        .await?;
    let names: Vec<&str> = states.iter().map(|state| state.name.as_str()).collect();
    assert_eq!(names, ["Triage", "Backlog", "Todo", "In Progress", "Done", "Canceled"]);

    Ok(())
}

#[laravel::test]
async fn the_team_name_and_key_default_as_in_php(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    app.post("/workspaces")
        .json(json!({ "name": "Solo Space" }))
        .acting_as(&cy)
        .await
        .assert_redirect_to("/issues");

    let workspace = Workspace::first_where(Workspace::name.eq("Solo Space")).await?.unwrap();
    let team = Team::first_where(Team::workspace_id.eq(workspace.id)).await?.unwrap();
    assert_eq!((team.name.as_str(), team.key.as_str()), ("Solo Space", "SS"));

    Ok(())
}

#[laravel::test]
async fn a_failure_creating_the_team_leaves_no_workspace_and_no_membership(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;
    let bad = [DefaultState {
        name: "Broken",
        kind: "not-a-state-type",
        color: "#000000",
    }];
    let team = NewTeam {
        name: "Doomed".into(),
        key: None,
        color: None,
        icon: None,
    };

    let result = create_with_first_team(cy.id, "Doomed Space", "request", team, &bad).await;

    assert!(result.is_err());
    assert!(
        Workspace::first_where(Workspace::name.eq("Doomed Space"))
            .await?
            .is_none()
    );
    app.assert_database_missing("workspace_members", json!({ "user_id": cy.id }))
        .await;
    app.assert_database_missing("teams", json!({ "name": "Doomed" })).await;

    Ok(())
}

/// PHP's `sometimes|string` turns the form's `team_name: ''` (null after the middleware) into a 422
/// (`WorkspaceWriteController.php`, `store`); here null or empty means "not sent".
#[laravel::test]
async fn the_onboarding_forms_own_payload_creates_a_workspace(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    app.post("/workspaces")
        .json(json!({ "name": "Form Space", "join_policy": "request", "team_name": "", "team_key": "" }))
        .acting_as(&cy)
        .await
        .assert_redirect_to("/issues");

    assert!(
        Workspace::first_where(Workspace::name.eq("Form Space"))
            .await?
            .is_some()
    );

    Ok(())
}

#[laravel::test]
async fn switching_uses_the_body_when_the_query_slug_is_blank(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    let response = app
        .post("/workspace/switch?workspace=")
        .json(json!({ "workspace": a.workspace.slug }))
        .acting_as(&a.user)
        .await;

    response.assert_redirect_to("/issues");
    response.assert_session_has("current_workspace_id", a.workspace.id);

    Ok(())
}

#[laravel::test]
async fn two_workspaces_with_the_same_name_get_different_slugs(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;

    for _ in 0..2 {
        app.post("/workspaces")
            .json(json!({ "name": "Twin" }))
            .acting_as(&cy)
            .await
            .assert_status(302);
    }

    let twins = Workspace::query().filter(Workspace::name.eq("Twin")).get().await?;
    assert_eq!(twins.len(), 2);
    assert_ne!(twins[0].slug, twins[1].slug);

    Ok(())
}

#[laravel::test]
async fn a_workspace_is_created_for_the_signed_in_user_only(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    app.post("/workspaces")
        .json(json!({ "name": "Mine", "owner_user_id": b.user.id, "user_id": b.user.id }))
        .acting_as(&a.user)
        .await
        .assert_status(302);

    let workspace = Workspace::first_where(Workspace::name.eq("Mine")).await?.unwrap();
    assert_eq!(workspace.owner_user_id, a.user.id);
    assert!(
        WorkspaceMember::first_where(
            WorkspaceMember::workspace_id.eq(workspace.id) & WorkspaceMember::user_id.eq(b.user.id)
        )
        .await?
        .is_none()
    );

    Ok(())
}

#[laravel::test]
async fn a_guest_cannot_create_a_workspace(app: Application) {
    app.post("/workspaces")
        .json(json!({ "name": "Nope" }))
        .await
        .assert_status(401);
}

async fn edit_as(app: &Application, user: &User, slug: &str, body: Value) -> TestResponse {
    app.patch(format!("/workspace/{slug}")).json(body).acting_as(user).await
}

async fn stored(workspace: &Workspace) -> laravel::Result<Workspace> {
    Ok(Workspace::find(workspace.id).await?.unwrap())
}

#[laravel::test]
async fn editing_is_for_owners_and_admins(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let admin = User::factory().create().await?;
    let member = User::factory().create().await?;
    let guest = User::factory().create().await?;
    join(&a.workspace, &admin, "admin").await?;
    join(&a.workspace, &member, "member").await?;
    join(&a.workspace, &guest, "guest").await?;

    for user in [&member, &guest] {
        edit_as(&app, user, &a.workspace.slug, json!({ "name": "Hijack" }))
            .await
            .assert_status(403);
    }
    assert_eq!(stored(&a.workspace).await?.name, a.workspace.name);

    edit_as(&app, &admin, &a.workspace.slug, json!({ "name": "By Admin" }))
        .await
        .assert_status(302);
    assert_eq!(stored(&a.workspace).await?.name, "By Admin");
    edit_as(&app, &a.user, &a.workspace.slug, json!({ "name": "By Owner" }))
        .await
        .assert_status(302);
    assert_eq!(stored(&a.workspace).await?.name, "By Owner");

    Ok(())
}

#[laravel::test]
async fn a_member_is_refused_before_the_input_is_validated(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let member = User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;

    edit_as(&app, &member, &a.workspace.slug, json!({ "name": "" }))
        .await
        .assert_status(403);

    Ok(())
}

#[laravel::test]
async fn editing_a_workspace_of_another_tenant_is_like_editing_none(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    let foreign = edit_as(
        &app,
        &a.user,
        &b.workspace.slug,
        json!({ "name": "Hijack", "color": "#ff0000" }),
    )
    .await;
    let unknown = edit_as(
        &app,
        &a.user,
        "no-such-workspace",
        json!({ "name": "Hijack", "color": "#ff0000" }),
    )
    .await;

    assert_eq!(foreign.status(), unknown.status());
    foreign.assert_status(404);
    let untouched = stored(&b.workspace).await?;
    assert_eq!(untouched.name, b.workspace.name);
    assert_eq!(untouched.settings, b.workspace.settings);
    assert_eq!(untouched.updated_at, b.workspace.updated_at);

    Ok(())
}

#[laravel::test]
async fn editing_cannot_change_the_slug_the_owner_or_the_policy(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;

    edit_as(
        &app,
        &a.user,
        &a.workspace.slug,
        json!({
            "name": "Still Mine", "slug": "taken-over", "owner_user_id": b.user.id, "id": b.workspace.id,
            "join_policy": "open", "logo_url": "http://example.test/logo.png", "deleted_at": "2020-01-01 00:00:00",
        }),
    )
    .await
    .assert_status(302);

    let workspace = stored(&a.workspace).await?;
    assert_eq!(workspace.name, "Still Mine");
    assert_eq!(workspace.slug, a.workspace.slug);
    assert_eq!(workspace.owner_user_id, a.user.id);
    assert_eq!(workspace.id, a.workspace.id);
    assert_eq!(workspace.join_policy, a.workspace.join_policy);
    assert_eq!(workspace.logo_url, a.workspace.logo_url);
    assert!(workspace.deleted_at.is_none());
    assert_eq!(stored(&b.workspace).await?.name, b.workspace.name);

    Ok(())
}

#[laravel::test]
async fn editing_merges_into_settings_and_keeps_the_other_keys(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    ws.update_workspace_with(|locked| SettingsEdit {
        name: locked.name.clone(),
        settings: Some(
            json!({ "color": "#111111", "future": { "kept": true }, "telegram": { "chat_id": "-1", "extra": 1 } }),
        ),
    })
    .await?;

    edit_as(&app, &a.user, &a.workspace.slug, json!({ "telegram_enabled": true }))
        .await
        .assert_status(302);
    assert_eq!(
        stored(&a.workspace).await?.settings,
        Some(
            json!({ "color": "#111111", "future": { "kept": true }, "telegram": { "chat_id": "-1", "extra": 1, "enabled": true } })
        )
    );

    edit_as(&app, &a.user, &a.workspace.slug, json!({ "color": "00ff00" }))
        .await
        .assert_status(302);
    assert_eq!(
        stored(&a.workspace).await?.settings,
        Some(
            json!({ "color": "#00ff00", "future": { "kept": true }, "telegram": { "chat_id": "-1", "extra": 1, "enabled": true } })
        )
    );

    edit_as(&app, &a.user, &a.workspace.slug, json!({ "color": null }))
        .await
        .assert_status(302);
    assert_eq!(
        stored(&a.workspace).await?.settings,
        Some(json!({ "future": { "kept": true }, "telegram": { "chat_id": "-1", "extra": 1, "enabled": true } }))
    );

    Ok(())
}

// PHP's `WorkspaceSettingsTelegramTest`, its three cases by name.

#[laravel::test]
async fn lets_an_owner_enable_telegram_with_a_chat_id(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    edit_as(
        &app,
        &a.user,
        &a.workspace.slug,
        json!({ "telegram_enabled": true, "telegram_chat_id": "-100ABC" }),
    )
    .await
    .assert_redirect();

    let settings = stored(&a.workspace).await?.settings.unwrap_or_default();
    assert_eq!(settings["telegram"]["enabled"], true);
    assert_eq!(settings["telegram"]["chat_id"], "-100ABC");
    Ok(())
}

#[laravel::test]
async fn clears_the_chat_id_when_sent_empty(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    a.door()
        .await?
        .update_workspace_with(|locked| SettingsEdit {
            name: locked.name.clone(),
            settings: Some(json!({ "telegram": { "enabled": true, "chat_id": "-100OLD" } })),
        })
        .await?;

    edit_as(
        &app,
        &a.user,
        &a.workspace.slug,
        json!({ "telegram_enabled": true, "telegram_chat_id": "" }),
    )
    .await;

    let settings = stored(&a.workspace).await?.settings.unwrap_or_default();
    assert_eq!(settings["telegram"]["enabled"], true);
    assert!(settings["telegram"].get("chat_id").is_none_or(Value::is_null));
    Ok(())
}

#[laravel::test]
async fn forbids_a_plain_member_from_changing_telegram_settings(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let member = User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;

    edit_as(&app, &member, &a.workspace.slug, json!({ "telegram_enabled": true }))
        .await
        .assert_forbidden();
    assert_eq!(stored(&a.workspace).await?.settings, a.workspace.settings);
    Ok(())
}

#[laravel::test]
async fn an_edit_that_sends_nothing_leaves_the_row_alone(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    edit_as(&app, &a.user, &a.workspace.slug, json!({}))
        .await
        .assert_status(302);

    let workspace = stored(&a.workspace).await?;
    assert_eq!(workspace.settings, a.workspace.settings);
    assert_eq!(workspace.updated_at, a.workspace.updated_at);

    Ok(())
}

#[laravel::test]
async fn switching_only_reaches_workspaces_the_user_belongs_to(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let other = create!(Workspace::factory() { owner: &a.user }).await?;
    join(&other, &a.user, "member").await?;

    let switched = app
        .post(format!("/workspace/switch?workspace={}", other.slug))
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": a.workspace.id }))
        .await;
    switched.assert_redirect_to("/issues");
    switched.assert_session_has("current_workspace_id", other.id);

    // The next request is in the workspace that was switched to.
    app.get("/workspace/settings")
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": other.id }))
        .await
        .assert_inertia()
        .equals("ws.slug", other.slug.as_str())
        .equals("ws.current_role", "member");

    let refused = app
        .post(format!("/workspace/switch?workspace={}", b.workspace.slug))
        .acting_as(&a.user)
        .with_session(json!({ "current_workspace_id": a.workspace.id }))
        .await;
    refused.assert_status(404);
    refused.assert_session_has("current_workspace_id", a.workspace.id);

    Ok(())
}

#[laravel::test]
async fn switching_returns_to_the_page_the_guest_asked_for(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    app.post(format!("/workspace/switch?workspace={}", a.workspace.slug))
        .acting_as(&a.user)
        .with_session(json!({ "url": { "intended": "http://localhost:8000/workspace/members" } }))
        .await
        .assert_redirect_to("/workspace/members");

    Ok(())
}

#[laravel::test]
async fn the_gate_lets_a_user_with_a_workspace_reach_every_route(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    app.get("/workspace/settings").acting_as(&a.user).await.assert_ok();
    app.get("/workspace/members").acting_as(&a.user).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_user_with_too_many_workspaces_cannot_create_another(app: Application) -> laravel::Result<()> {
    let cy = loner().await?;
    for index in 0..10 {
        let workspace = create!(Workspace::factory() { owner: &cy, name: format!("Owned {index}") }).await?;
        join(&workspace, &cy, "owner").await?;
    }

    app.post("/workspaces")
        .json(json!({ "name": "Eleventh" }))
        .acting_as(&cy)
        .await
        .assert_status(422)
        .assert_json_path("errors.name.0", "You already own the maximum of 10 workspaces.");
    assert!(Workspace::first_where(Workspace::name.eq("Eleventh")).await?.is_none());

    Ok(())
}

// ---------------------------------------------------------------------------

fn assert_page_equals(response: &TestResponse, name: &str) {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    let document = json!({ "component": page.component, "props": props, "url": page.url });
    let actual = normalize(&document);
    let expected = fixture(name);
    assert_eq!(actual, expected, "differs from tests/fixtures/php/{name}");
    assert_eq!(
        serde_json::to_string_pretty(&actual).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap(),
        "same values, but the keys are not in PHP's order"
    );
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// `normalize_document` of `tools/reference/dump-contract.php`: integer `id`/`*_id` values become
/// `<id:{kind}:{n}>` (see `tools/reference/README.md`).
fn normalize(document: &Value) -> Value {
    let mut ids = HashMap::new();
    walk(&support::normalize::with_php_colors(document), None, "root", &mut ids)
}

fn walk(value: &Value, key: Option<&str>, parent_name: &str, ids: &mut HashMap<String, Vec<i64>>) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let name = if v.is_object() || v.is_array() {
                        k.as_str()
                    } else {
                        parent_name
                    };
                    (k.clone(), walk(v, Some(k), name, ids))
                })
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| walk(v, None, parent_name, ids)).collect()),
        Value::Number(number) if number.is_i64() || number.is_u64() => match key {
            Some(key) if key == "id" || key.ends_with("_id") => {
                let kind = singular(if key == "id" {
                    parent_name
                } else {
                    &key[..key.len() - 3]
                });
                let raw = number.as_i64().unwrap();
                let seen = ids.entry(kind.clone()).or_default();
                let ordinal = match seen.iter().position(|id| *id == raw) {
                    Some(index) => index + 1,
                    None => {
                        seen.push(raw);
                        seen.len()
                    }
                };
                Value::String(format!("<id:{kind}:{ordinal}>"))
            }
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies") {
        format!("{stem}y")
    } else if word.ends_with('s') && !word.ends_with("ss") {
        word[..word.len() - 1].to_owned()
    } else {
        word.to_owned()
    }
}
