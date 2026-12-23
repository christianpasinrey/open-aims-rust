//! The GitHub settings page (Phase 5, Task 5.8): `GET /workspace/github` and the `/settings/github`
//! redirect, PHP's `GithubIntegrationSettingsController`. The page is compared with
//! `inertia-workspace-github*.json` (section `tools/reference/sections/p5-8-github-page.php`); the
//! world below is that section's, row for row. Keep the two in step.

mod support;

use app::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLinkedPullRequest, GithubPullRequest, GithubRepo, GithubWebhookEvent,
};
use app::modules::teams::models::Team;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;
use support::normalize::{differences_between, normalize};
use support::php_dump::{DumpWorkspace, php_dump_dataset};
use support::{join, two_workspaces};

fn like_the_dump() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear"), ("GITHUB_APP_NAME", "aims-fixture")])
        .create()
}

fn with_a_key() -> Application {
    app::testing::configure()
        .with_envs([
            ("GITHUB_APP_ID", "4242"),
            ("GITHUB_APP_NAME", "aims-fixture"),
            ("GITHUB_APP_PRIVATE_KEY_PATH", "tests/fixtures/github/test-app-key.pem"),
        ])
        .create()
}

fn instant(time: &str) -> Timestamp {
    format!("2026-01-15T{time}Z").parse().unwrap()
}

fn at(app: &Application, time: &str) {
    app.travel_to(instant(time));
}

struct World {
    a: DumpWorkspace,
    b: DumpWorkspace,
    beta_installation: GithubInstallation,
}

#[allow(clippy::too_many_arguments)]
async fn installation(
    app: &Application,
    side: &DumpWorkspace,
    external: &str,
    login: &str,
    kind: &str,
    selection: &str,
    suspended: Option<&str>,
    created: &str,
) -> laravel::Result<GithubInstallation> {
    at(app, created);
    create!(GithubInstallation::factory() {
        workspace_id: side.workspace.id,
        installation_id: external,
        account_login: login,
        account_type: kind,
        repository_selection: selection,
        suspended_at: suspended.map(instant),
    })
    .await
}

async fn repo(installation: &GithubInstallation, github_id: u64, full_name: &str) -> laravel::Result<GithubRepo> {
    create!(GithubRepo::factory() {
        installation_id: installation.id,
        github_id: github_id,
        full_name: full_name,
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn branch(
    app: &Application,
    repo: &GithubRepo,
    name: &str,
    sha: Option<&str>,
    pusher: Option<&str>,
    pushed: Option<&str>,
    updated: &str,
    deleted: Option<&str>,
) -> laravel::Result<GithubBranch> {
    at(app, updated);
    create!(GithubBranch::factory() {
        repo_id: repo.id,
        name: name,
        head_sha: sha.map(str::to_owned),
        last_pusher_login: pusher.map(str::to_owned),
        last_pushed_at: pushed.map(instant),
        deleted_at: deleted.map(instant),
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn linked(
    installation: &GithubInstallation,
    issue_id: u64,
    number: u32,
    node: &str,
    state: &str,
    branch: &str,
    author: Option<&str>,
    opened: Option<&str>,
) -> laravel::Result<GithubLinkedPullRequest> {
    create!(GithubLinkedPullRequest::factory() {
        issue_id: issue_id,
        installation_id: installation.id,
        pr_number: number,
        pr_node_id: node.to_owned(),
        pr_title: format!("Linked {number}"),
        pr_state: state,
        pr_url: format!("https://github.com/acme/api/pull/{number}"),
        branch_name: branch,
        author_login: author.map(str::to_owned),
        opened_at: opened.map(instant),
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn delivery(
    installation: Option<&GithubInstallation>,
    delivery: &str,
    kind: &str,
    action: Option<&str>,
    repo: Option<&str>,
    sender: Option<&str>,
    signed: bool,
    processed: Option<&str>,
    error: Option<&str>,
    received: &str,
) -> laravel::Result<GithubWebhookEvent> {
    create!(GithubWebhookEvent::factory() {
        delivery_id: delivery,
        installation_id: installation.map(|installation| installation.id),
        event_type: kind,
        action: action.map(str::to_owned),
        repository_full_name: repo.map(str::to_owned),
        sender_login: sender.map(str::to_owned),
        signature_ok: signed,
        processed_at: processed.map(instant),
        processing_error: error.map(str::to_owned),
        received_at: instant(received),
    })
    .await
}

/// The world of `p5-8-github-page.php`. Leaves the clock at the dump's request time.
async fn world(app: &Application) -> laravel::Result<World> {
    let (mut a, mut b) = php_dump_dataset(app).await?;
    for (side, email, slug) in [
        (&mut a, "p58-ada@example.test", "p58-alpha-lab"),
        (&mut b, "p58-ben@example.test", "p58-beta-works"),
    ] {
        let (user_id, workspace_id) = (side.user.id, side.workspace.id);
        laravel::db::query!("UPDATE users SET email = {email} WHERE id = {user_id}")
            .update()
            .await?;
        laravel::db::query!("UPDATE workspaces SET slug = {slug} WHERE id = {workspace_id}")
            .update()
            .await?;
        side.user.email = email.to_owned();
        side.workspace.slug = slug.to_owned();
    }

    at(app, "10:00:00");
    create!(Team::factory() {
        workspace: &a.workspace,
        name: "Docs",
        key: "DOC",
        color: "#6366f1",
        github_repo_full_name: "acme/docs".to_owned(),
    })
    .await?;
    let (trashed, trashed_at) = (a.issues[1].id, instant("10:01:00"));
    laravel::db::query!("UPDATE issues SET deleted_at = {trashed_at} WHERE id = {trashed}")
        .update()
        .await?;

    let acme = installation(app, &a, "7001", "acme", "Organization", "all", None, "10:02:00").await?;
    let ada = installation(
        app,
        &a,
        "7002",
        "ada-example",
        "User",
        "selected",
        Some("10:30:00"),
        "10:03:00",
    )
    .await?;
    let beta = installation(app, &b, "7999", "beta-works", "Organization", "all", None, "10:04:00").await?;

    at(app, "10:05:00");
    let api = repo(&acme, 501, "acme/api").await?;
    let web = repo(&acme, 502, "acme/web").await?;
    let notes = repo(&ada, 503, "ada-example/notes").await?;
    let ops = repo(&beta, 599, "beta-works/ops").await?;

    let sha = "0123456789abcdef0123456789abcdef01234567";
    branch(
        app,
        &api,
        "main",
        Some(sha),
        Some("ada"),
        Some("11:00:00"),
        "11:00:00",
        None,
    )
    .await?;
    branch(
        app,
        &api,
        "feature/ENG-1 fix login",
        Some("abc"),
        Some("ada"),
        Some("11:05:00"),
        "11:05:00",
        None,
    )
    .await?;
    branch(app, &web, "never-pushed", None, None, None, "10:10:00", None).await?;
    branch(app, &web, "never-pushed-later", None, None, None, "10:20:00", None).await?;
    branch(
        app,
        &web,
        "fix/ñandú+100%",
        Some("89abcdef0123"),
        Some("cleo"),
        Some("10:50:00"),
        "10:50:00",
        None,
    )
    .await?;
    branch(
        app,
        &notes,
        "gone",
        Some("ffffffffffff"),
        Some("ada"),
        Some("11:20:00"),
        "11:20:00",
        Some("11:25:00"),
    )
    .await?;
    branch(
        app,
        &ops,
        "beta-only",
        Some("eeeeeeeeeeee"),
        Some("ben"),
        Some("11:30:00"),
        "11:30:00",
        None,
    )
    .await?;

    at(app, "10:07:00");
    create!(GithubPullRequest::factory() {
        repo_id: api.id,
        github_id: 801_u64,
        number: 12_u32,
        title: "ENG-1 fix the login redirect",
        state: "open",
        draft: true,
        author_login: "ada".to_owned(),
        head_branch_name: "feature/ENG-1 fix login".to_owned(),
        base_ref: "main".to_owned(),
        html_url: "https://github.com/acme/api/pull/12".to_owned(),
        opened_at: instant("11:10:00"),
    })
    .await?;
    create!(GithubPullRequest::factory() {
        repo_id: web.id,
        github_id: 802_u64,
        number: 3_u32,
        title: "Ship <b>the</b> site",
        state: "closed",
        merged: true,
        author_login: "cleo".to_owned(),
        head_branch_name: "fix/ñandú+100%".to_owned(),
        base_ref: "main".to_owned(),
        html_url: "https://github.com/acme/web/pull/3".to_owned(),
        opened_at: instant("11:00:00"),
        closed_at: instant("11:30:00"),
        merged_at: instant("11:30:00"),
    })
    .await?;
    create!(GithubPullRequest::factory() {
        repo_id: notes.id,
        github_id: 803_u64,
        number: 1_u32,
        title: "Never opened",
    })
    .await?;
    create!(GithubPullRequest::factory() {
        repo_id: ops.id,
        github_id: 899_u64,
        number: 1_u32,
        title: "Beta only",
        opened_at: instant("11:40:00"),
    })
    .await?;

    at(app, "10:08:00");
    let issue = |side: &DumpWorkspace, number: usize| side.issues[number - 1].id;
    linked(
        &acme,
        issue(&a, 1),
        12,
        "PR_12",
        "open",
        "feature/ENG-1 fix login",
        Some("ada"),
        Some("11:10:00"),
    )
    .await?;
    // ENG-2 is trashed: the door creates no row under a trashed issue, as PHP's page would not.
    let (acme_id, second) = (acme.id, issue(&a, 2));
    let (opened, made) = (instant("11:15:00"), instant("10:08:00"));
    laravel::db::query!(
        "INSERT INTO github_linked_pull_requests
            (issue_id, installation_id, pr_number, pr_node_id, pr_title, pr_state, pr_url, branch_name, author_login, opened_at, created_at, updated_at)
         VALUES ({second}, {acme_id}, 13, 'PR_13', 'Linked 13', 'merged', 'https://github.com/acme/api/pull/13', 'eng-2-guide', 'cleo', {opened}, {made}, {made})"
    )
    .insert()
    .await?;
    linked(&ada, issue(&a, 3), 1, "PR_1", "closed", "eng-3-redirect", None, None).await?;
    linked(
        &acme,
        issue(&a, 3),
        14,
        "PR_14",
        "open",
        "eng-3-again",
        Some("ada"),
        Some("11:10:00"),
    )
    .await?;
    linked(
        &beta,
        issue(&b, 1),
        1,
        "PR_B",
        "open",
        "ops-1",
        Some("ben"),
        Some("11:50:00"),
    )
    .await?;

    delivery(
        Some(&acme),
        "p58-d1",
        "push",
        None,
        Some("acme/api"),
        Some("ada"),
        true,
        Some("11:00:05"),
        None,
        "11:00:00",
    )
    .await?;
    delivery(
        Some(&acme),
        "p58-d2",
        "pull_request",
        Some("opened"),
        Some("acme/api"),
        Some("ada"),
        true,
        None,
        Some("boom"),
        "11:10:00",
    )
    .await?;
    delivery(
        Some(&ada),
        "p58-d3",
        "installation",
        Some("suspend"),
        None,
        None,
        false,
        Some("11:10:01"),
        None,
        "11:10:00",
    )
    .await?;
    delivery(
        None,
        "p58-d4",
        "ping",
        None,
        None,
        None,
        true,
        Some("11:12:00"),
        None,
        "11:12:00",
    )
    .await?;
    delivery(
        Some(&beta),
        "p58-d5",
        "push",
        None,
        Some("beta-works/ops"),
        Some("ben"),
        true,
        Some("11:13:00"),
        None,
        "11:13:00",
    )
    .await?;

    at(app, "12:00:00");
    Ok(World {
        a,
        b,
        beta_installation: beta,
    })
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// The page against a PHP fixture, but for `installUrl`: PHP hands the page GitHub's URL with the
/// workspace slug as `state`; the port hands it its own `/gh/install`, which makes the state (D84).
fn assert_page_equals(response: &TestResponse, name: &str) {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    let actual = normalize(&json!({ "component": page.component, "props": props, "url": page.url }));
    let mut expected = fixture(name);
    assert!(
        expected["props"]["installUrl"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://github.com/apps/aims-fixture/installations/new?state="))
    );
    expected["props"]["installUrl"] = json!("/gh/install");

    let mut differences = Vec::new();
    differences_between("page", &actual, &expected, &mut differences);
    assert!(
        differences.is_empty(),
        "differs from {name}:\n{}",
        differences.join("\n")
    );
    assert_eq!(
        serde_json::to_string_pretty(&actual).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap(),
        "same values, but the keys are not in PHP's order"
    );
}

#[laravel::test(app = like_the_dump)]
async fn the_page_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;

    let response = app.get("/workspace/github").acting_as(&world.a.user).await;

    response.assert_ok();
    assert_page_equals(&response, "inertia-workspace-github.json");
    Ok(())
}

#[laravel::test(app = like_the_dump)]
async fn a_workspace_with_nothing_installed_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let world = world(&app).await?;
    let installation = world.beta_installation.id;
    laravel::db::query!("DELETE FROM github_installations WHERE id = {installation}")
        .delete()
        .await?;

    let response = app.get("/workspace/github").acting_as(&world.b.user).await;

    response.assert_ok();
    assert_page_equals(&response, "inertia-workspace-github-empty.json");
    Ok(())
}

#[laravel::test]
async fn any_member_may_see_the_page(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let guest = app::models::User::factory().create().await?;
    join(&a.workspace, &guest, "guest").await?;
    let outsider = support::user_in_workspace().await?;
    create!(GithubInstallation::factory() { workspace_id: a.workspace.id, installation_id: "8101" }).await?;

    let response = app.get("/workspace/github").acting_as(&guest).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let page = page
        .component("workspace/Github")
        .equals("configured", false)
        .equals("installUrl", "/gh/install");
    assert_eq!(page.page().props["installations"][0]["installation_id"], "8101");
    // The outsider sees their own workspace's page, never this one's rows.
    app.get("/workspace/github")
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("installations", json!([]));
    app.get("/workspace/github").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = with_a_key)]
async fn the_page_says_when_the_app_can_sign(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    app.get("/workspace/github")
        .acting_as(&a.user)
        .await
        .assert_inertia()
        .equals("configured", true)
        .equals("appName", "aims-fixture");
    Ok(())
}

/// D89: PHP maps team keys to repositories across every workspace, so a team shows the repository
/// another workspace's team of the same key was given.
#[laravel::test]
async fn a_team_shows_its_own_repository_only(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    create!(Team::factory() {
        workspace: &b.workspace,
        key: a.team.key.as_str(),
        github_repo_full_name: "other/secret".to_owned(),
    })
    .await?;

    let response = app.get("/workspace/github").acting_as(&a.user).await;

    let page = response.assert_inertia();
    let teams = page.page().props["teams"].as_array().unwrap().clone();
    assert!(!teams.is_empty());
    assert!(teams.iter().all(|team| team["repo_full_name"].is_null()), "{teams:?}");
    Ok(())
}

#[laravel::test]
async fn each_list_is_capped_as_php_caps_it(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation =
        create!(GithubInstallation::factory() { workspace_id: a.workspace.id, installation_id: "8201" }).await?;
    let repo = repo(&installation, 601, "acme/many").await?;
    for n in 0..51_u32 {
        create!(GithubBranch::factory() { repo_id: repo.id, name: format!("b-{n}") }).await?;
        create!(GithubPullRequest::factory() { repo_id: repo.id, number: n + 1, title: "x" }).await?;
    }
    for n in 0..21_u32 {
        linked(
            &installation,
            a.issues[0].id,
            n + 1,
            &format!("N{n}"),
            "open",
            "b",
            None,
            None,
        )
        .await?;
    }
    for n in 0..26 {
        // A delivery carries what GitHub sent, which the page never reads.
        create!(GithubWebhookEvent::factory() {
            installation_id: Some(installation.id),
            delivery_id: format!("cap-{n}"),
            payload: json!({ "filler": "x".repeat(4096) }),
        })
        .await?;
    }

    let response = app.get("/workspace/github").acting_as(&a.user).await;

    let page = response.assert_inertia();
    let props = &page.page().props;
    let count = |prop: &str| props[prop].as_array().unwrap().len();
    assert_eq!(
        (
            count("branches"),
            count("pulls"),
            count("recentPullRequests"),
            count("events")
        ),
        (50, 50, 20, 25)
    );
    assert!(props["events"][0].get("payload").is_none());
    Ok(())
}

#[laravel::test]
async fn the_old_address_redirects_whatever_the_verb(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;

    app.get("/settings/github")
        .acting_as(&a.user)
        .await
        .assert_redirect_to("/workspace/github");
    app.post("/settings/github")
        .acting_as(&a.user)
        .await
        .assert_redirect_to("/workspace/github");
    app.delete("/settings/github")
        .acting_as(&a.user)
        .await
        .assert_redirect_to("/workspace/github");
    app.get("/settings/github").await.assert_redirect_to("/login");
    Ok(())
}
