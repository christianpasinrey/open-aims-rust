//! The GitHub props of the issue and project pages (Phase 5, Task 5.10), against
//! `github-panel.json` (section `tools/reference/sections/p5-10-github-panel.php`; the world below
//! is that section's, keep the two in step), what the pages show of a link's history, and the
//! links a project takes with it when it is deleted for good.

mod support;

use app::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLink, GithubLinkedPullRequest, GithubPullRequest, GithubRepo,
    LINKABLE_ISSUE, LINKABLE_PROJECT, SOURCE_BRANCH, SOURCE_PULL_REQUEST,
};
use app::modules::projects::models::Project;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Map, Value, json};
use support::normalize::{differences_between, normalize};
use support::php_dump::{DumpWorkspace, php_dump_dataset};
use support::{WsFixture, two_workspaces};

fn instant(time: &str) -> Timestamp {
    format!("2026-01-15T{time}Z").parse().unwrap()
}

fn at(app: &Application, time: &str) {
    app.travel_to(instant(time));
}

async fn installed(workspace_id: u64, external: &str, login: &str) -> laravel::Result<GithubInstallation> {
    create!(GithubInstallation::factory() {
        workspace_id: workspace_id,
        installation_id: external,
        account_login: login,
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

async fn branch(
    repo: &GithubRepo,
    name: &str,
    sha: Option<&str>,
    pushed: Option<&str>,
) -> laravel::Result<GithubBranch> {
    create!(GithubBranch::factory() {
        repo_id: repo.id,
        name: name,
        head_sha: sha.map(str::to_owned),
        last_pushed_at: pushed.map(instant),
    })
    .await
}

async fn link(
    app: &Application,
    source_type: &str,
    source_id: u64,
    linkable_type: &str,
    linkable_id: u64,
    auto: bool,
    created: &str,
) -> laravel::Result<GithubLink> {
    at(app, created);
    create!(GithubLink::factory() {
        source_type: source_type,
        source_id: source_id,
        linkable_type: linkable_type,
        linkable_id: linkable_id,
        auto: auto,
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn legacy(
    installation: &GithubInstallation,
    issue_id: u64,
    number: u32,
    state: &str,
    author: Option<&str>,
    opened: Option<&str>,
    closed: Option<&str>,
    merged: Option<&str>,
) -> laravel::Result<GithubLinkedPullRequest> {
    create!(GithubLinkedPullRequest::factory() {
        issue_id: issue_id,
        installation_id: installation.id,
        pr_number: number,
        pr_node_id: format!("PR_{number}"),
        pr_title: format!("Legacy {number}"),
        pr_state: state,
        pr_url: format!("https://github.com/acme/api/pull/{number}"),
        branch_name: format!("eng-1-{number}"),
        author_login: author.map(str::to_owned),
        opened_at: opened.map(instant),
        closed_at: closed.map(instant),
        merged_at: merged.map(instant),
    })
    .await
}

/// The world of `p5-10-github-panel.php`. Leaves the clock at the dump's request time.
async fn world(app: &Application) -> laravel::Result<(DumpWorkspace, DumpWorkspace)> {
    let (a, b) = php_dump_dataset(app).await?;
    let issue = |side: &DumpWorkspace, number: usize| side.issues[number - 1].id;

    at(app, "10:00:00");
    let acme = installed(a.workspace.id, "7101", "acme").await?;
    let beta = installed(b.workspace.id, "7199", "beta-works").await?;
    let api = repo(&acme, 511, "acme/api").await?;
    let web = repo(&acme, 512, "acme/web").await?;
    let ops = repo(&beta, 519, "beta-works/ops").await?;

    let main = branch(
        &api,
        "main",
        Some("0123456789abcdef0123456789abcdef01234567"),
        Some("11:00:00"),
    )
    .await?;
    let feature = branch(
        &api,
        "feature/ENG-1 fix ñ+%",
        Some("89abcdef0123456789abcdef0123456789abcdef"),
        Some("11:05:00"),
    )
    .await?;
    let never = branch(&web, "never-pushed", None, None).await?;
    let gone = branch(&web, "gone", Some("ffffffffffff"), Some("11:06:00")).await?;
    let beta_branch = branch(&ops, "beta-only", Some("eeeeeeeeeeee"), Some("11:08:00")).await?;

    let p12 = create!(GithubPullRequest::factory() {
        repo_id: api.id,
        github_id: 811_u64,
        number: 12_u32,
        title: "ENG-1 fix the login redirect",
        state: "open",
        head_branch_name: "feature/ENG-1 fix ñ+%".to_owned(),
        html_url: "https://github.com/acme/api/pull/12".to_owned(),
        opened_at: instant("11:10:00"),
    })
    .await?;
    let p3 = create!(GithubPullRequest::factory() {
        repo_id: web.id,
        github_id: 812_u64,
        number: 3_u32,
        title: "Ship <b>the</b> site",
        state: "closed",
        merged: true,
        head_branch_name: "release".to_owned(),
        html_url: "https://github.com/acme/web/pull/3".to_owned(),
        opened_at: instant("11:00:00"),
    })
    .await?;
    let p1 = create!(GithubPullRequest::factory() {
        repo_id: web.id,
        github_id: 813_u64,
        number: 1_u32,
        title: "Never opened",
    })
    .await?;
    let beta_pull = create!(GithubPullRequest::factory() {
        repo_id: ops.id,
        github_id: 819_u64,
        number: 7_u32,
        title: "Beta only",
        head_branch_name: "beta-only".to_owned(),
        opened_at: instant("11:20:00"),
    })
    .await?;

    legacy(
        &acme,
        issue(&a, 1),
        21,
        "open",
        Some("ada"),
        Some("11:10:00"),
        None,
        None,
    )
    .await?;
    legacy(
        &acme,
        issue(&a, 1),
        22,
        "merged",
        None,
        Some("11:10:00"),
        Some("11:40:00"),
        Some("11:40:00"),
    )
    .await?;
    legacy(
        &acme,
        issue(&a, 1),
        23,
        "closed",
        Some("cleo"),
        None,
        Some("11:41:00"),
        None,
    )
    .await?;
    legacy(
        &acme,
        issue(&a, 2),
        24,
        "open",
        Some("ada"),
        Some("11:50:00"),
        None,
        None,
    )
    .await?;
    legacy(
        &beta,
        issue(&b, 1),
        25,
        "open",
        Some("ben"),
        Some("11:51:00"),
        None,
        None,
    )
    .await?;

    let project = a.project.id;
    link(
        app,
        SOURCE_BRANCH,
        feature.id,
        LINKABLE_ISSUE,
        issue(&a, 1),
        false,
        "11:20:00",
    )
    .await?;
    link(
        app,
        SOURCE_PULL_REQUEST,
        p12.id,
        LINKABLE_ISSUE,
        issue(&a, 1),
        true,
        "11:21:00",
    )
    .await?;
    link(
        app,
        SOURCE_BRANCH,
        gone.id,
        LINKABLE_ISSUE,
        issue(&a, 1),
        false,
        "11:22:00",
    )
    .await?;
    link(
        app,
        SOURCE_PULL_REQUEST,
        p3.id,
        LINKABLE_ISSUE,
        issue(&a, 1),
        false,
        "11:23:00",
    )
    .await?;
    link(
        app,
        SOURCE_BRANCH,
        never.id,
        LINKABLE_ISSUE,
        issue(&a, 1),
        true,
        "11:24:00",
    )
    .await?;
    link(
        app,
        SOURCE_BRANCH,
        main.id,
        LINKABLE_PROJECT,
        project,
        false,
        "11:25:00",
    )
    .await?;
    link(
        app,
        SOURCE_PULL_REQUEST,
        p1.id,
        LINKABLE_PROJECT,
        project,
        true,
        "11:26:00",
    )
    .await?;
    link(
        app,
        SOURCE_PULL_REQUEST,
        p12.id,
        LINKABLE_ISSUE,
        issue(&a, 2),
        false,
        "11:27:00",
    )
    .await?;
    link(
        app,
        SOURCE_BRANCH,
        beta_branch.id,
        LINKABLE_ISSUE,
        issue(&b, 1),
        false,
        "11:28:00",
    )
    .await?;
    link(
        app,
        SOURCE_PULL_REQUEST,
        beta_pull.id,
        LINKABLE_ISSUE,
        issue(&b, 1),
        true,
        "11:29:00",
    )
    .await?;
    let (gone_id, gone_at) = (gone.id, instant("11:07:00"));
    laravel::db::query!("UPDATE github_branches SET deleted_at = {gone_at} WHERE id = {gone_id}")
        .update()
        .await?;

    at(app, "12:00:00");
    Ok((a, b))
}

/// The props the fixture keeps of one page, with the picker's ids named after their kind as the
/// section names them.
async fn panel(app: &Application, uri: &str, user: &app::models::User, keys: &[&str]) -> Value {
    let response = app.get(uri).acting_as(user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let props = &page.page().props;
    let mut out = Map::new();
    for key in keys {
        out.insert((*key).to_owned(), props[*key].clone());
    }
    for item in out["available_github_sources"].as_array_mut().unwrap() {
        let item = item.as_object_mut().unwrap();
        let kind = item["kind"].as_str().unwrap().to_owned();
        let id = item.shift_remove("id").unwrap();
        item.insert(format!("{kind}_id"), id);
    }
    Value::Object(out)
}

const ISSUE_PROPS: [&str; 4] = [
    "legacy_linked_pull_requests",
    "linked_branches",
    "linked_pull_requests",
    "available_github_sources",
];
const PROJECT_PROPS: [&str; 3] = ["linked_branches", "linked_pull_requests", "available_github_sources"];

#[laravel::test]
async fn both_pages_match_the_php_contract(app: Application) -> laravel::Result<()> {
    let (a, b) = world(&app).await?;

    let mut pages = Map::new();
    pages.insert(
        "issue".to_owned(),
        panel(&app, "/issues/ENG-1", &a.user, &ISSUE_PROPS).await,
    );
    pages.insert(
        "project".to_owned(),
        panel(&app, "/projects/platform", &a.user, &PROJECT_PROPS).await,
    );
    pages.insert(
        "bare_issue".to_owned(),
        panel(&app, "/issues/ENG-3", &a.user, &ISSUE_PROPS).await,
    );
    pages.insert(
        "other_workspace".to_owned(),
        panel(&app, "/issues/OPS-1", &b.user, &ISSUE_PROPS).await,
    );
    let actual = normalize(&Value::Object(pages));

    let path = format!("{}/tests/fixtures/php/github-panel.json", env!("CARGO_MANIFEST_DIR"));
    let expected: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut differences = Vec::new();
    differences_between("panel", &actual, &expected, &mut differences);
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    assert_eq!(
        serde_json::to_string_pretty(&actual).unwrap(),
        serde_json::to_string_pretty(&expected).unwrap(),
        "same values, but the keys are not in PHP's order"
    );
    Ok(())
}

struct Sources {
    branch: GithubBranch,
    pull: GithubPullRequest,
}

async fn sources(fixture: &WsFixture, external: &str, github_id: u64) -> laravel::Result<Sources> {
    let installation = installed(fixture.workspace.id, external, "acme").await?;
    let repo = repo(&installation, github_id, &format!("acme/r{github_id}")).await?;
    let branch = branch(&repo, "feature/login", Some("abc"), None).await?;
    let pull = create!(GithubPullRequest::factory() {
        repo_id: repo.id,
        github_id: github_id,
        number: 12_u32,
        title: "Fix the login",
        head_branch_name: "feature/login".to_owned(),
        html_url: "https://github.com/acme/web/pull/12".to_owned(),
    })
    .await?;
    Ok(Sources { branch, pull })
}

/// PHP looks the source of a link up by id alone, so a link to another workspace's branch shows that
/// branch's name and repository.
#[laravel::test]
async fn a_link_to_another_workspaces_source_shows_nothing(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let theirs = sources(&b, "9301", 731).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    for (kind, id) in [(SOURCE_BRANCH, theirs.branch.id), (SOURCE_PULL_REQUEST, theirs.pull.id)] {
        link(&app, kind, id, LINKABLE_ISSUE, a.issues[0].id, false, "11:00:00").await?;
        link(&app, kind, id, LINKABLE_PROJECT, project.id, false, "11:00:00").await?;
    }

    for uri in [
        format!("/issues/{}-{}", a.team.key, a.issues[0].number),
        format!("/projects/{}", project.slug),
    ] {
        app.get(uri)
            .acting_as(&a.user)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("linked_branches", json!([]))
            .equals("linked_pull_requests", json!([]))
            .equals("available_github_sources", json!([]));
    }
    Ok(())
}

#[laravel::test]
async fn the_picker_offers_a_hundred_of_each(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(a.workspace.id, "9302", "acme").await?;
    let repo = repo(&installation, 732, "acme/many").await?;
    for n in 0..101_u32 {
        create!(GithubBranch::factory() { repo_id: repo.id, name: format!("b-{n}") }).await?;
        create!(GithubPullRequest::factory() { repo_id: repo.id, number: n + 1, title: "x" }).await?;
    }

    let response = app
        .get(format!("/issues/{}-{}", a.team.key, a.issues[0].number))
        .acting_as(&a.user)
        .await;

    let page = response.assert_inertia();
    let items = page.page().props["available_github_sources"]
        .as_array()
        .unwrap()
        .clone();
    let of = |kind: &str| items.iter().filter(|item| item["kind"] == kind).count();
    assert_eq!((of("branch"), of("pull_request")), (100, 100));
    Ok(())
}

/// The history line a link leaves reaches both pages whole (an unknown kind's payload is blanked).
#[laravel::test]
async fn the_history_of_a_link_is_shown_with_its_names(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ours = sources(&a, "9303", 733).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    for body in [
        json!({ "source_type": "pull_request", "source_id": ours.pull.id, "linkable_type": "issue", "linkable_id": a.issues[0].id }),
        json!({ "source_type": "branch", "source_id": ours.branch.id, "linkable_type": "project", "linkable_id": project.id }),
    ] {
        app.post("/github-links")
            .acting_as(&a.user)
            .json(body)
            .await
            .assert_redirect();
    }

    let payload_of = async |uri: String, kind: &str| -> Value {
        let response = app.get(uri).acting_as(&a.user).await;
        let page = response.assert_inertia();
        let activities = page.page().props["activities"].as_array().unwrap().clone();
        activities
            .into_iter()
            .find(|activity| activity["kind"] == kind)
            .unwrap_or_else(|| panic!("no {kind}"))["payload"]
            .clone()
    };
    let issue = payload_of(
        format!("/issues/{}-{}", a.team.key, a.issues[0].number),
        "pull_request_linked",
    )
    .await;
    assert_eq!(
        issue,
        json!({
            "pr_number": 12,
            "pr_title": "Fix the login",
            "pr_url": "https://github.com/acme/web/pull/12",
            "branch_name": "feature/login",
        })
    );
    let project = payload_of(format!("/projects/{}", project.slug), "branch_linked").await;
    assert_eq!(project, json!({ "branch_name": "feature/login" }));
    Ok(())
}

/// PHP's force delete leaves the project's links naming a project that is gone.
#[laravel::test]
async fn a_project_deleted_for_good_takes_its_links(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ours = sources(&a, "9304", 734).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    link(
        &app,
        SOURCE_BRANCH,
        ours.branch.id,
        LINKABLE_PROJECT,
        project.id,
        false,
        "11:00:00",
    )
    .await?;
    link(
        &app,
        SOURCE_PULL_REQUEST,
        ours.pull.id,
        LINKABLE_PROJECT,
        project.id,
        true,
        "11:00:00",
    )
    .await?;
    let kept = link(
        &app,
        SOURCE_BRANCH,
        ours.branch.id,
        LINKABLE_ISSUE,
        a.issues[0].id,
        false,
        "11:00:00",
    )
    .await?;
    a.door().await?.trash(&ours.branch).await?;

    app.delete(format!("/projects/{}", project.slug))
        .acting_as(&a.user)
        .await
        .assert_redirect();
    app.delete(format!("/projects/{}/force", project.slug))
        .acting_as(&a.user)
        .await
        .assert_redirect();

    app.assert_database_count("projects", 0).await;
    let left: Vec<u64> = laravel::db::query!("SELECT id FROM github_links ORDER BY id")
        .select_as::<(u64,)>()
        .await?
        .into_iter()
        .map(|(id,)| id)
        .collect();
    assert_eq!(left, vec![kept.id]);
    Ok(())
}

/// PHP's `IssueDetailControllerTest` case of the same name.
#[laravel::test]
async fn linked_pull_requests_includes_linked_pr_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(a.workspace.id, "9305", "acme").await?;
    create!(GithubLinkedPullRequest::factory() {
        issue_id: a.issues[0].id,
        installation_id: installation.id,
        pr_number: 42_u32,
    })
    .await?;

    let response = app
        .get(format!("/issues/{}-{}", a.team.key, a.issues[0].number))
        .acting_as(&a.user)
        .await;

    let page = response.assert_inertia();
    let rows = page.page().props["legacy_linked_pull_requests"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["number"], 42);
    Ok(())
}
