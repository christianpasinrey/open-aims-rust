//! Installing the GitHub App and syncing it (Phase 5, Task 5.7): `src/modules/github/install.rs`,
//! PHP's `GithubAppController@install`, `@installCallback`, `@sync` and `@reconcile`. PHP's two
//! install cases of `GithubAppControllerTest` keep their names (adjusted to D84: the state is a
//! session value, not the workspace slug; its four webhook cases are `tests/github_webhook.rs` and
//! `tests/github_link.rs`). GitHub is always faked and stray requests are forbidden.

mod support;

use app::models::User;
use app::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLinkedPullRequest, GithubPullRequest, GithubRepo,
};
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{WsFixture, join, two_workspaces};

const KEY_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/github/test-app-key.pem");
const STATE_KEY: &str = "github_app.install_state";
const STATE: &str = "state-of-this-session-0123456789abcdef";

fn configured() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_APP_ID", "123456"),
            ("GITHUB_APP_NAME", "aims-test-app"),
            ("GITHUB_APP_PRIVATE_KEY_PATH", KEY_PATH),
            ("GITHUB_APP_CLIENT_ID", "Iv1.fakeclientid"),
            ("GITHUB_APP_CLIENT_SECRET", "fake-app-client-secret-value"),
        ])
        .create()
}

fn configured_without_oauth() -> Application {
    app::testing::configure()
        .with_envs([("GITHUB_APP_ID", "123456"), ("GITHUB_APP_PRIVATE_KEY_PATH", KEY_PATH)])
        .create()
}

fn configured_with_oauth() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_APP_ID", "123456"),
            ("GITHUB_APP_PRIVATE_KEY_PATH", KEY_PATH),
            ("GITHUB_APP_CLIENT_ID", "Iv1.fakeclientid"),
            ("GITHUB_APP_CLIENT_SECRET", "fake-app-client-secret-value"),
        ])
        .create()
}

fn error_of(response: &TestResponse) -> Option<String> {
    response
        .session("errors.default.github_app.0")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn location(response: &TestResponse) -> String {
    response.header("location").unwrap_or_default().to_owned()
}

async fn installations(fixture: &WsFixture) -> laravel::Result<Vec<GithubInstallation>> {
    fixture
        .door()
        .await?
        .query::<GithubInstallation>()
        .order_by(GithubInstallation::id)
        .get()
        .await
}

/// GitHub confirming installation `id` of `login`, with no repositories.
fn github_knows(id: u64, login: &str) -> HttpFake {
    // The installing user, whatever `code` they bring, sees the installation.
    client::fake()
        .with(
            "github.com/login/oauth/access_token",
            json!({ "access_token": "ghu_user" }),
        )
        .with(
            "api.github.com/user/installations*",
            json!({ "installations": [{ "id": id }] }),
        )
        // After the longer `/user/...` patterns: a pattern matches anywhere in the URL.
        .with("api.github.com/user", json!({ "login": login }))
        .with(
            format!("api.github.com/app/installations/{id}/access_tokens").as_str(),
            json!({ "token": "ghs_t" }),
        )
        .with(
            format!("api.github.com/app/installations/{id}").as_str(),
            json!({ "account": { "login": login, "type": "User" }, "repository_selection": "selected" }),
        )
        .with(
            "api.github.com/installation/repositories*",
            json!({ "repositories": [] }),
        )
        .prevent_stray_requests()
}

async fn callback(app: &Application, user: &User, query: &str, state: Option<&str>) -> TestResponse {
    let request = app.get(format!("/gh/install/callback?{query}")).acting_as(user);
    match state {
        Some(state) => request.with_session(json!({ STATE_KEY: state })).await,
        None => request.await,
    }
}

// ---------------------------------------------------------------------------------------------
// GET /gh/install (PHP's GithubAppControllerTest, adjusted to D84).
// ---------------------------------------------------------------------------------------------

fn with_install_url() -> Application {
    app::testing::configure()
        .with_envs([(
            "GITHUB_APP_INSTALL_URL",
            "https://github.com/apps/foo/installations/new",
        )])
        .create()
}

/// PHP sends the workspace slug as the state; here it is a value only this session knows.
#[laravel::test(app = with_install_url)]
async fn redirects_to_the_configured_install_url_with_a_state_of_this_session(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let first = app.get("/gh/install").acting_as(&a.user).await;
    let state = first
        .session(STATE_KEY)
        .and_then(Value::as_str)
        .expect("a state")
        .to_owned();
    assert!(state.len() >= 32, "{state}");
    assert_eq!(
        location(&first),
        format!("https://github.com/apps/foo/installations/new?state={state}")
    );
    assert!(
        !location(&first).contains(&a.workspace.slug),
        "the slug is not the state"
    );
    let second = app.get("/gh/install").acting_as(&a.user).await;
    assert_ne!(
        second.session(STATE_KEY),
        first.session(STATE_KEY),
        "a new state each time"
    );
    Ok(())
}

#[laravel::test]
async fn falls_back_to_https_github_com_apps_when_no_install_url_and_no_app_name_are_configured(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let response = app.get("/gh/install").acting_as(&a.user).await;
    assert!(
        location(&response).starts_with("https://github.com/apps?state="),
        "{}",
        location(&response)
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// D86: owners and admins only.
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn only_owners_and_admins_manage_the_app(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let http = client::fake().prevent_stray_requests();
    for role in ["member", "guest"] {
        let user = User::factory().create().await?;
        join(&a.workspace, &user, role).await?;
        for response in [
            app.get("/gh/install").acting_as(&user).await,
            callback(
                &app,
                &user,
                &format!("installation_id=9001&setup_action=install&state={STATE}"),
                Some(STATE),
            )
            .await,
            app.post("/gh/sync").acting_as(&user).await,
            app.post("/gh/reconcile").acting_as(&user).await,
        ] {
            assert_eq!(response.status().as_u16(), 403, "{role}");
        }
    }
    let admin = User::factory().create().await?;
    join(&a.workspace, &admin, "admin").await?;
    assert_eq!(app.get("/gh/install").acting_as(&admin).await.status().as_u16(), 302);
    assert!(installations(&a).await?.is_empty());
    http.assert_nothing_sent();
    let guest_of_nothing = app.get("/gh/install").await;
    assert_ne!(guest_of_nothing.status().as_u16(), 200);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// GET /gh/install/callback (D84).
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn the_callback_attaches_the_installation_github_confirms_to_the_current_workspace(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let http = github_knows(9001, "acme");
    let response = callback(
        &app,
        &a.user,
        &format!("installation_id=9001&setup_action=install&state={STATE}&code=c"),
        Some(STATE),
    )
    .await;
    assert_eq!(location(&response), "/workspace/github?status=installed");
    assert_eq!(error_of(&response), None);
    assert_eq!(response.session(STATE_KEY), None, "the state is spent");

    let rows = installations(&a).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].installation_id, "9001");
    assert_eq!(
        (
            rows[0].account_login.as_str(),
            rows[0].account_type.as_str(),
            rows[0].repository_selection.as_str()
        ),
        ("acme", "User", "selected")
    );
    assert_eq!(rows[0].suspended_at, None);
    assert!(installations(&b).await?.is_empty());
    http.assert_sent(|request| request.url() == "https://api.github.com/app/installations/9001");

    // Coming back for the same installation (a permission update) refreshes it.
    let again = callback(
        &app,
        &a.user,
        &format!("installation_id=9001&setup_action=update&state={STATE}&code=c"),
        Some(STATE),
    )
    .await;
    assert_eq!(location(&again), "/workspace/github?status=updated");
    assert_eq!(installations(&a).await?.len(), 1);
    Ok(())
}

/// PHP attaches whatever `installation_id` arrives to whatever workspace `state` names.
#[laravel::test(app = configured)]
async fn a_callback_this_session_did_not_start_attaches_nothing(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let http = client::fake().prevent_stray_requests();
    let slug_of_b = b.workspace.slug.clone();
    let attempts: [(String, Option<&str>); 6] = [
        (format!("installation_id=9001&state={STATE}"), None),
        ("installation_id=9001".to_owned(), Some(STATE)),
        ("installation_id=9001&state=".to_owned(), Some(STATE)),
        ("installation_id=9001&state=another-state".to_owned(), Some(STATE)),
        (format!("installation_id=9001&state={slug_of_b}"), Some(STATE)),
        (format!("installation_id=9001&state={STATE}"), Some("")),
    ];
    for (query, session) in attempts {
        let response = callback(&app, &a.user, &query, session).await;
        assert_eq!(location(&response), "/workspace/github", "{query}");
        assert_eq!(
            error_of(&response).as_deref(),
            Some("The installation was not started from this session. Start it again from here."),
            "{query}"
        );
        assert_eq!(response.session(STATE_KEY), None, "spent even when refused");
    }
    let missing = callback(&app, &a.user, &format!("state={STATE}"), Some(STATE)).await;
    assert_eq!(
        error_of(&missing).as_deref(),
        Some("GitHub did not return an installation_id.")
    );
    for id in ["abc", "0", "-5", "9001x", "09001", "1e3", "99999999999999999999999"] {
        let response = callback(
            &app,
            &a.user,
            &format!("installation_id={id}&state={STATE}"),
            Some(STATE),
        )
        .await;
        assert_eq!(
            error_of(&response).as_deref(),
            Some("GitHub did not return an installation_id."),
            "{id}"
        );
    }
    assert!(installations(&a).await?.is_empty());
    assert!(installations(&b).await?.is_empty());
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = configured)]
async fn an_installation_github_does_not_confirm_or_another_workspace_holds_is_refused(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let theirs = create!(GithubInstallation::factory() {
        workspace_id: b.workspace.id,
        installation_id: "9002",
        account_login: "theirs",
    })
    .await?;

    // GitHub answers 404 for an id that is not an installation of this App.
    let http = client::fake()
        .with(
            "github.com/login/oauth/access_token",
            json!({ "access_token": "ghu_user" }),
        )
        .with(
            "api.github.com/user/installations*",
            json!({ "installations": [{ "id": 7777 }] }),
        )
        .with("api.github.com/app/installations/7777", 404)
        .prevent_stray_requests();
    let unknown = callback(
        &app,
        &a.user,
        &format!("installation_id=7777&state={STATE}&code=c"),
        Some(STATE),
    )
    .await;
    assert_eq!(location(&unknown), "/workspace/github");
    assert_eq!(
        error_of(&unknown).as_deref(),
        Some("GitHub did not confirm this installation.")
    );
    drop(http);

    // A real installation that B holds: not moved, and the answer is the same.
    let _http = github_knows(9002, "theirs");
    let taken = callback(
        &app,
        &a.user,
        &format!("installation_id=9002&state={STATE}&code=c"),
        Some(STATE),
    )
    .await;
    assert_eq!(
        error_of(&taken).as_deref(),
        Some("GitHub did not confirm this installation.")
    );
    assert!(installations(&a).await?.is_empty());
    let kept = installations(&b).await?;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].id, kept[0].workspace_id, kept[0].account_login.as_str()),
        (theirs.id, b.workspace.id, "theirs")
    );
    Ok(())
}

/// With the App's OAuth client configured, GitHub is asked whether the installing user sees it.
#[laravel::test(app = configured_with_oauth)]
async fn with_an_oauth_client_the_installer_must_see_the_installation(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let github_as = |visible: Value, membership: Value| {
        client::fake()
            .with("github.com/login/oauth/access_token", |request: &Request| {
                if request.data()["code"] == "good-code" {
                    json!({ "access_token": "ghu_user" })
                } else {
                    json!({ "error": "bad_verification_code" })
                }
            })
            .with(
                "api.github.com/user/installations*",
                json!({ "installations": visible }),
            )
            .with("api.github.com/user/memberships/orgs/acme", membership)
            .with(
                "api.github.com/app/installations/9001/access_tokens",
                json!({ "token": "ghs_t" }),
            )
            .with(
                "api.github.com/app/installations/9001",
                json!({ "account": { "login": "acme", "type": "Organization" }, "repository_selection": "all" }),
            )
            .with(
                "api.github.com/installation/repositories*",
                json!({ "repositories": [] }),
            )
            .prevent_stray_requests()
    };
    let github = |visible: Value| github_as(visible, json!({ "state": "active", "role": "admin" }));
    let attempt = |code: &'static str| {
        let app = &app;
        let user = &a.user;
        async move {
            callback(
                app,
                user,
                &format!("installation_id=9001&setup_action=install&state={STATE}&code={code}"),
                Some(STATE),
            )
            .await
        }
    };
    let refused = Some("GitHub did not confirm this installation.");

    let http = github(json!([{ "id": 9001 }]));
    assert_eq!(error_of(&attempt("").await).as_deref(), refused, "no code");
    assert_eq!(error_of(&attempt("bad-code").await).as_deref(), refused);
    drop(http);
    let http = github(json!([{ "id": 5 }, { "id": 6 }]));
    assert_eq!(error_of(&attempt("good-code").await).as_deref(), refused, "not theirs");
    assert!(installations(&a).await?.is_empty());
    drop(http);

    // D110: seeing the installation is not enough; the installer must administer the organization.
    for membership in [
        json!({ "state": "active", "role": "member" }),
        json!({ "state": "pending", "role": "admin" }),
        json!({}),
    ] {
        let http = github_as(json!([{ "id": 9001 }]), membership.clone());
        assert_eq!(
            error_of(&attempt("good-code").await).as_deref(),
            refused,
            "{membership}"
        );
        drop(http);
    }
    assert!(installations(&a).await?.is_empty());

    let http = github(json!([{ "id": 5 }, { "id": 9001 }]));
    let attached = attempt("good-code").await;
    assert_eq!(location(&attached), "/workspace/github?status=installed");
    assert_eq!(installations(&a).await?.len(), 1);
    http.assert_sent(|request| {
        request.url().starts_with("https://api.github.com/user/installations")
            && request.has_header("authorization", "Bearer ghu_user")
    });
    Ok(())
}

/// Fail closed (D109): without the App's OAuth client GitHub cannot be asked whether the installing
/// user sees the installation, and nothing is attached, however valid the rest is.
#[laravel::test(app = configured_without_oauth)]
async fn without_an_oauth_client_nothing_is_attached(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let _http = github_knows(9001, "acme");
    let response = callback(
        &app,
        &a.user,
        &format!("installation_id=9001&setup_action=install&state={STATE}&code=c"),
        Some(STATE),
    )
    .await;
    assert_eq!(location(&response), "/workspace/github");
    assert!(
        error_of(&response).is_some_and(|message| message.contains("OAuth client is not configured")),
        "{:?}",
        error_of(&response)
    );
    assert!(installations(&a).await?.is_empty());
    Ok(())
}

/// D110: an installation on a user account is attached only by that user.
#[laravel::test(app = configured)]
async fn an_installation_on_a_user_account_is_attached_only_by_that_user(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let query = format!("installation_id=9001&setup_action=install&state={STATE}&code=c");
    let as_user = |login: &'static str| {
        client::fake()
            .with(
                "github.com/login/oauth/access_token",
                json!({ "access_token": "ghu_user" }),
            )
            .with(
                "api.github.com/user/installations*",
                json!({ "installations": [{ "id": 9001 }] }),
            )
            .with("api.github.com/user", json!({ "login": login }))
            .with(
                "api.github.com/app/installations/9001/access_tokens",
                json!({ "token": "ghs_t" }),
            )
            .with(
                "api.github.com/app/installations/9001",
                json!({ "account": { "login": "Octo", "type": "User" }, "repository_selection": "all" }),
            )
            .with(
                "api.github.com/installation/repositories*",
                json!({ "repositories": [] }),
            )
            .prevent_stray_requests()
    };
    let http = as_user("a-collaborator");
    let refused = callback(&app, &a.user, &query, Some(STATE)).await;
    assert_eq!(
        error_of(&refused).as_deref(),
        Some("GitHub did not confirm this installation.")
    );
    assert!(installations(&a).await?.is_empty());
    drop(http);

    let _http = as_user("octo");
    let attached = callback(&app, &a.user, &query, Some(STATE)).await;
    assert_eq!(location(&attached), "/workspace/github?status=installed");
    assert_eq!(installations(&a).await?.len(), 1);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// POST /gh/sync.
// ---------------------------------------------------------------------------------------------

fn pull(id: u64, number: u32, branch: &str) -> Value {
    json!({
        "id": id, "node_id": format!("PR_{id}"), "number": number, "title": "Synced",
        "state": "open", "html_url": "https://github.com/acme/web/pull/1",
        "head": { "ref": branch, "sha": "abc" }, "base": { "ref": "main" },
        "user": { "login": "octo", "id": 42 }, "created_at": "2027-01-10T08:00:00Z",
    })
}

#[laravel::test(app = configured)]
async fn a_sync_reads_repositories_branches_and_pull_requests_and_links_them(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let installation = create!(GithubInstallation::factory() {
        workspace_id: a.workspace.id,
        installation_id: "9001",
        account_login: "old-name",
    })
    .await?;
    create!(GithubInstallation::factory() {
        workspace_id: a.workspace.id,
        installation_id: "9003",
        suspended_at: Some(laravel::now().timestamp()),
    })
    .await?;
    create!(GithubInstallation::factory() { workspace_id: b.workspace.id, installation_id: "9002" }).await?;
    // A pull request a webhook stored with its diff statistics (D97).
    let repo = create!(GithubRepo::factory() { installation_id: installation.id, github_id: 501_u64 }).await?;
    create!(GithubPullRequest::factory() {
        repo_id: repo.id,
        github_id: 7001_u64,
        number: 1_u32,
        additions: 10_u32,
        deletions: 2_u32,
        changed_files: 3_u32,
        commits_count: 4_u32,
    })
    .await?;
    let key = a.team.key.to_lowercase();

    let http = client::fake()
        .with("api.github.com/app/installations/9001/access_tokens", json!({ "token": "ghs_t" }))
        .with(
            "api.github.com/app/installations/9001",
            json!({ "account": { "login": "acme", "type": "Organization" }, "repository_selection": "all" }),
        )
        .with(
            "api.github.com/installation/repositories*",
            json!({ "repositories": [
                { "id": 501, "name": "web", "full_name": "acme/web", "owner": { "login": "acme" }, "default_branch": "main" },
                { "id": 502, "name": "", "full_name": "acme/nameless", "owner": { "login": "acme" } },
                { "id": 503, "name": "api", "full_name": "acme/api" },
            ] }),
        )
        .with(
            "api.github.com/repos/acme/web/branches*",
            json!([{ "name": "main", "commit": { "sha": "m1" } }, { "name": format!("{key}-1-fix"), "commit": { "sha": "f1" } }]),
        )
        .with(
            "api.github.com/repos/acme/web/pulls*",
            json!([pull(7001, 1, &format!("{key}-1-fix")), pull(7002, 2, "no-issue-here")]),
        )
        .prevent_stray_requests();

    let response = app.post("/gh/sync").acting_as(&a.user).await;
    assert_eq!(
        location(&response),
        "/workspace/github?status=synced&linked=1&branches=2&pulls=2&repos=1"
    );

    let ws = a.door().await?;
    assert_eq!(
        ws.query::<GithubRepo>().count().await?,
        1,
        "the nameless and the ownerless are skipped"
    );
    assert_eq!(
        ws.query::<GithubBranch>().count().await?,
        3,
        "two listed, one more as a head branch"
    );
    let pulls = ws
        .query::<GithubPullRequest>()
        .order_by(GithubPullRequest::github_id)
        .get()
        .await?;
    assert_eq!(pulls.len(), 2);
    assert_eq!(pulls[0].title, "Synced");
    assert_eq!(
        (
            pulls[0].additions,
            pulls[0].deletions,
            pulls[0].changed_files,
            pulls[0].commits_count
        ),
        (10, 2, 3, 4),
        "D97: the list has no statistics; the stored ones stay"
    );
    assert_eq!((pulls[1].additions, pulls[1].commits_count), (0, 0));
    let linked = ws.query::<GithubLinkedPullRequest>().get().await?;
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].issue_id, a.issues[0].id);
    assert_eq!(
        installations(&a).await?[0].account_login,
        "acme",
        "the metadata is refreshed"
    );
    // Only the active installation of this workspace was asked about.
    assert!(
        http.sent()
            .iter()
            .all(|request| !request.url().contains("9002") && !request.url().contains("9003"))
    );
    assert_eq!(b.door().await?.query::<GithubRepo>().count().await?, 0);
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_sync_without_an_active_installation_says_so(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    create!(GithubInstallation::factory() { workspace_id: b.workspace.id, installation_id: "9002" }).await?;
    create!(GithubInstallation::factory() {
        workspace_id: a.workspace.id,
        installation_id: "9003",
        suspended_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let http = client::fake().prevent_stray_requests();
    let response = app.post("/gh/sync").acting_as(&a.user).await;
    assert_eq!(location(&response), "/workspace/github");
    assert_eq!(
        error_of(&response).as_deref(),
        Some("No active installations for this workspace.")
    );
    http.assert_nothing_sent();
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// POST /gh/reconcile (D85).
// ---------------------------------------------------------------------------------------------

/// PHP attaches every installation of the App that no workspace holds to the current workspace.
#[laravel::test(app = configured)]
async fn reconcile_refreshes_this_workspaces_installations_and_adopts_none(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    create!(GithubInstallation::factory() {
        workspace_id: a.workspace.id,
        installation_id: "9001",
        account_login: "old-name",
        account_type: "Organization",
        repository_selection: "all",
    })
    .await?;
    create!(GithubInstallation::factory() {
        workspace_id: b.workspace.id,
        installation_id: "9002",
        account_login: "theirs",
    })
    .await?;
    let _http = client::fake()
        .with(
            "api.github.com/app/installations*",
            json!([
                { "id": 9001, "account": { "login": "acme", "type": "Organization" }, "repository_selection": "selected" },
                { "id": 9002, "account": { "login": "renamed-by-a" }, "repository_selection": "all" },
                { "id": 4242, "account": { "login": "somebody-elses", "type": "User" } },
                { "id": 0 }, { "no": "id" },
            ]),
        )
        .prevent_stray_requests();

    let response = app.post("/gh/reconcile").acting_as(&a.user).await;
    assert_eq!(
        location(&response),
        "/workspace/github?status=reconciled&attached=0&refreshed=1"
    );
    let ours = installations(&a).await?;
    assert_eq!(ours.len(), 1, "4242 is not adopted");
    assert_eq!(
        (ours[0].account_login.as_str(), ours[0].repository_selection.as_str()),
        ("acme", "selected")
    );
    let theirs = installations(&b).await?;
    assert_eq!(theirs[0].account_login, "theirs", "A's reconcile never touches B's row");
    app.assert_database_count("github_installations", 2).await;

    // Nothing new the second time.
    let again = app.post("/gh/reconcile").acting_as(&a.user).await;
    assert_eq!(
        location(&again),
        "/workspace/github?status=reconciled&attached=0&refreshed=0"
    );
    Ok(())
}

#[laravel::test]
async fn reconcile_without_an_app_says_so(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let http = client::fake().prevent_stray_requests();
    let response = app.post("/gh/reconcile").acting_as(&a.user).await;
    assert_eq!(location(&response), "/workspace/github");
    assert_eq!(
        error_of(&response).as_deref(),
        Some("GitHub App is not configured (missing app id or private key).")
    );
    http.assert_nothing_sent();
    Ok(())
}
