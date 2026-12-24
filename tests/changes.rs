//! The change map, from HaTRuM's fork: what each pull request touches, untested code and open
//! branches that collide.

mod support;

use app::models::User;
use app::modules::changes::models::PullRequestFile;
use app::modules::changes::paths;
use app::modules::changes::sync::{SyncPullRequestFiles, backfill};
use app::modules::github::app::list_pull_files;
use app::modules::github::ingest::upsert_pull_request;
use app::modules::github::models::{
    GithubInstallation, GithubLink, GithubPullRequest, GithubRepo, LINKABLE_ISSUE, SOURCE_PULL_REQUEST,
};
use app::modules::issues::models::Issue;
use app::modules::review::deliveries::{self, Submission};
use app::modules::review::variants;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::{cache, crypt, queue};
use serde_json::{Value, json};
use support::agents_world::{AgentsWorld, IN_PROGRESS, agents_world, props, tool};
use support::join;
use support::mcp::call_tool;

const INSTALLATION: u64 = 4242;
const FILES_URL: &str = "api.github.com/repos/acme/app/pulls/5/files*";

struct World {
    w: AgentsWorld,
    repo: GithubRepo,
    bookings: Issue,
    calendar: Issue,
}

async fn world(app: &Application) -> laravel::Result<World> {
    let w = agents_world(app).await?;
    let repo = repository(w.w.a.workspace.id, INSTALLATION, "acme/app").await?;
    let bookings = w.issue(500, "Reservas", IN_PROGRESS, None, 0).await?;
    let calendar = w.issue(501, "Agenda", IN_PROGRESS, None, 0).await?;
    Ok(World {
        w,
        repo,
        bookings,
        calendar,
    })
}

async fn repository(workspace_id: u64, installation: u64, name: &str) -> laravel::Result<GithubRepo> {
    let installation = create!(GithubInstallation::factory() {
        workspace_id: workspace_id,
        installation_id: installation.to_string(),
    })
    .await?;
    create!(GithubRepo::factory() { installation_id: installation.id, full_name: name }).await
}

/// A pull request linked to the issue whose files were read.
async fn pull(repo: &GithubRepo, issue: &Issue, number: u32, state: &str, touched: &[&str]) -> laravel::Result<u64> {
    let now = laravel::now().timestamp();
    let merged = state == "merged";
    let pull = create!(GithubPullRequest::factory() {
        repo_id: repo.id,
        number: number,
        title: format!("PR {number}"),
        state: if merged { "closed" } else { state },
        merged: merged,
        merged_at: merged.then_some(now),
        opened_at: Some(now),
        files_synced_at: Some(now),
    })
    .await?;
    for path in touched {
        create!(PullRequestFile {
            pull_request_id: pull.id,
            path: *path,
            path_hash: paths::hash(repo.id, path),
            module: paths::module(path),
            status: "modified",
            additions: 3_u32,
            deletions: 1_u32,
            is_test: paths::is_test(path),
            is_noise: paths::is_noise(path),
            ..
        })
        .await?;
    }
    create!(GithubLink::factory() {
        source_type: SOURCE_PULL_REQUEST,
        source_id: pull.id,
        linkable_type: LINKABLE_ISSUE,
        linkable_id: issue.id,
    })
    .await?;
    Ok(pull.id)
}

async fn signed_in_to_github() -> laravel::Result<()> {
    let token = crypt::encrypt_string("ghs_t")?;
    cache::put(&format!("gh:install:{INSTALLATION}"), token, 10.minutes()).await?;
    Ok(())
}

fn payload(sha: &str) -> Value {
    json!({
        "id": 9005, "number": 5, "title": "Reservas", "state": "open",
        "head": { "ref": "aaa-500-reservas", "sha": sha }, "base": { "ref": "main" },
    })
}

async fn changes_of(app: &Application, w: &World, issue: &Issue) -> Value {
    let arguments = json!({ "identifier": w.w.id(issue) });
    tool(app, w.w.owner(), "issues-changes", arguments).await
}

async fn map(app: &Application, w: &World) -> Value {
    tool(app, w.w.owner(), "changes-map", json!({})).await
}

fn module<'a>(map: &'a Value, name: &str) -> &'a Value {
    map["modules"]
        .as_array()
        .and_then(|modules| modules.iter().find(|module| module["module"] == name))
        .unwrap_or_else(|| panic!("no {name} in {map}"))
}

#[laravel::test]
async fn the_files_are_read_again_only_when_there_is_something_new(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let ws = w.w.door(w.w.owner()).await?;
    signed_in_to_github().await?;
    let _http = client::fake()
        .with(
            FILES_URL,
            json!([
                { "filename": "app/Modules/Issues/Models/Issue.php", "status": "modified", "additions": 10, "deletions": 2 },
                { "filename": "tests/Feature/IssueTest.php", "status": "added", "additions": 30, "deletions": 0 },
                { "filename": "composer.lock", "status": "modified", "additions": 300, "deletions": 200 },
                { "filename": "app/New.php", "previous_filename": "app/Old.php", "status": "renamed" },
            ]),
        )
        .prevent_stray_requests();
    let queue = queue::fake().only::<SyncPullRequestFiles>();

    let pull = upsert_pull_request(&ws, &w.repo, &payload("aaa")).await?.unwrap();
    queue.assert_pushed_where::<SyncPullRequestFiles>(|job| job.pull_request_id == pull.id);
    app.job(SyncPullRequestFiles {
        pull_request_id: pull.id,
    })
    .await
    .assert_succeeded();

    let files = PullRequestFile::query().order_by(PullRequestFile::id).get().await?;
    assert_eq!(files.len(), 4);
    assert_eq!((files[0].module.as_str(), files[0].lines()), ("Issues", 12));
    assert!(files[1].is_test && files[2].is_noise);
    assert_eq!(files[3].previous_path.as_deref(), Some("app/Old.php"));
    let read = GithubPullRequest::find_or_fail(pull.id).await?;
    assert_eq!(read.files_synced_sha.as_deref(), Some("aaa"));
    assert!(!read.files_truncated);

    // A label or a comment: the same commit.
    let queue = queue::fake().only::<SyncPullRequestFiles>();
    upsert_pull_request(&ws, &w.repo, &payload("aaa")).await?;
    queue.assert_not_pushed::<SyncPullRequestFiles>();
    upsert_pull_request(&ws, &w.repo, &payload("bbb")).await?;
    queue.assert_pushed::<SyncPullRequestFiles>();
    app.job(SyncPullRequestFiles {
        pull_request_id: pull.id,
    })
    .await
    .assert_succeeded();
    assert_eq!(PullRequestFile::query().count().await?, 4, "the rows are replaced");

    // The merge is news too.
    let mut merged = payload("bbb");
    merged["state"] = json!("closed");
    merged["merged_at"] = json!("2026-12-20T10:00:00Z");
    let queue = queue::fake().only::<SyncPullRequestFiles>();
    upsert_pull_request(&ws, &w.repo, &merged).await?;
    queue.assert_pushed::<SyncPullRequestFiles>();
    Ok(())
}

#[laravel::test]
async fn a_list_cut_short_says_so_and_is_not_asked_for_again(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let ws = w.w.door(w.w.owner()).await?;
    signed_in_to_github().await?;
    let page: Vec<Value> = (0..100)
        .map(|n| json!({ "filename": format!("src/f{n}.rs"), "status": "added" }))
        .collect();
    let http = client::fake()
        .with(&format!("{FILES_URL}page=1"), json!(page))
        .with(&format!("{FILES_URL}page=2"), client::response().status(502))
        .prevent_stray_requests();
    let _queue = queue::fake().only::<SyncPullRequestFiles>();
    let pull = upsert_pull_request(&ws, &w.repo, &payload("aaa")).await?.unwrap();
    let job = || SyncPullRequestFiles {
        pull_request_id: pull.id,
    };

    // GitHub took the App away from the account: there is nothing to ask with.
    let mut connected = GithubInstallation::find_or_fail(w.repo.installation_id).await?;
    update!(connected {
        suspended_at: Some(laravel::now().timestamp())
    })
    .await?;
    app.job(job()).await.assert_succeeded();
    http.assert_nothing_sent();
    update!(connected { suspended_at: None }).await?;

    app.job(job()).await.assert_succeeded();
    assert_eq!(PullRequestFile::query().count().await?, 100);
    assert!(GithubPullRequest::find_or_fail(pull.id).await?.files_truncated);
    http.assert_sent_count(2);

    app.job(job()).await.assert_succeeded();
    http.assert_sent_count(2);
    Ok(())
}

#[laravel::test]
async fn a_reading_github_refuses_keeps_what_was_there(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let id = pull(&w.repo, &w.bookings, 5, "open", &["src/a.rs"]).await?;
    // New commits: the reading is due.
    let ws = w.w.door(w.w.owner()).await?;
    signed_in_to_github().await?;
    let _http = client::fake()
        .with(FILES_URL, client::response().status(502))
        .prevent_stray_requests();
    let row = GithubPullRequest::find_or_fail(id).await?;
    let mut changed = payload("ccc");
    changed["id"] = json!(row.github_id);
    let _queue = queue::fake().only::<SyncPullRequestFiles>();
    upsert_pull_request(&ws, &w.repo, &changed).await?;

    assert!(list_pull_files(INSTALLATION, "acme", "app", 5).await.is_none());
    app.job(SyncPullRequestFiles { pull_request_id: id }).await;
    assert_eq!(PullRequestFile::query().count().await?, 1);
    assert_eq!(GithubPullRequest::find_or_fail(id).await?.files_synced_sha, None);
    Ok(())
}

#[laravel::test]
async fn an_issue_tells_its_untested_code_and_its_collisions(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let shared = "app/Modules/Issues/Models/Issue.php";
    let page = "resources/js/pages/issues/Show.vue";
    pull(&w.repo, &w.bookings, 1, "open", &[shared, page, "composer.lock"]).await?;
    pull(
        &w.repo,
        &w.calendar,
        2,
        "open",
        &[shared, "tests/Feature/AgendaTest.php", "composer.lock"],
    )
    .await?;

    let changes = changes_of(&app, &w, &w.bookings).await;
    assert_eq!(changes["files"], 2, "the lockfile is noise");
    assert_eq!(changes["lines"], 8);
    assert_eq!(changes["untested"], true);
    let collisions = changes["collisions"].as_array().unwrap();
    assert_eq!(collisions.len(), 1);
    assert_eq!(collisions[0]["files"], json!([shared]));
    assert_eq!(collisions[0]["issues"][0]["identifier"], w.w.id(&w.calendar).as_str());
    assert!(changes["summary"].as_str().unwrap().contains("collides with: 1"));

    let other = changes_of(&app, &w, &w.calendar).await;
    assert_eq!(other["untested"], false);
    assert_eq!(other["tests"], json!(["tests/Feature/AgendaTest.php"]));
    Ok(())
}

#[laravel::test]
async fn a_closed_pull_request_collides_with_nothing(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    pull(&w.repo, &w.bookings, 1, "open", &["src/a.rs"]).await?;
    pull(&w.repo, &w.calendar, 2, "merged", &["src/a.rs"]).await?;

    assert_eq!(changes_of(&app, &w, &w.bookings).await["collisions"], json!([]));
    assert_eq!(changes_of(&app, &w, &w.calendar).await["collisions"], json!([]));
    let map = map(&app, &w).await;
    assert_eq!(map["collisions"], json!([]));
    assert_eq!(map["prs"], json!({ "total": 2, "open": 1, "pending": 0 }));
    Ok(())
}

#[laravel::test]
async fn variants_of_one_issue_do_not_collide(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let ws = w.w.door(w.w.owner()).await?;
    let made = variants::create(&ws, &w.w.w.a.team, &w.bookings, 2, &[], None)
        .await?
        .unwrap_or_else(|_| panic!("refused"));
    pull(&w.repo, &made[0], 11, "open", &["src/a.rs"]).await?;
    pull(&w.repo, &made[1], 12, "open", &["src/a.rs"]).await?;

    assert_eq!(changes_of(&app, &w, &made[0]).await["collisions"], json!([]));
    assert_eq!(map(&app, &w).await["collisions"], json!([]));

    pull(&w.repo, &w.calendar, 13, "open", &["src/a.rs"]).await?;
    assert_eq!(map(&app, &w).await["collisions"].as_array().unwrap().len(), 2);
    Ok(())
}

#[laravel::test]
async fn the_map_counts_by_module(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let (issues, clients) = ("app/Modules/Issues/A.php", "app/Modules/Clients/B.php");
    pull(
        &w.repo,
        &w.bookings,
        1,
        "open",
        &[issues, "tests/Feature/Issues/ATest.php"],
    )
    .await?;
    pull(
        &w.repo,
        &w.calendar,
        2,
        "open",
        &[issues, "resources/js/x.vue", "tests/Feature/XTest.php"],
    )
    .await?;
    pull(&w.repo, &w.calendar, 3, "merged", &[clients]).await?;

    let map = map(&app, &w).await;
    assert_eq!(map["prs"]["open"], 2);
    let row = module(&map, "Issues");
    assert_eq!(
        (&row["prs"], &row["files"], &row["open"]),
        (&json!(2), &json!(2), &json!(2))
    );
    assert_eq!(row["test_share"], 33);
    assert_eq!(row["untested_prs"], 0);
    assert_eq!(
        module(&map, "resources/js")["untested_prs"],
        0,
        "its test is in another module"
    );
    let row = module(&map, "Clients");
    assert_eq!(
        (&row["prs"], &row["untested_prs"], &row["open"]),
        (&json!(1), &json!(1), &json!(0))
    );
    assert_eq!(row["issues"][0]["identifier"], w.w.id(&w.calendar).as_str());
    assert_eq!(map["collisions"][0]["count"], 1);

    // Out of the days asked for, but still open.
    app.travel(40.days());
    let later = self::map(&app, &w).await;
    assert_eq!(later["prs"], json!({ "total": 2, "open": 2, "pending": 0 }));
    Ok(())
}

#[laravel::test]
async fn another_workspaces_branches_are_never_shown(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let b = &w.w.w.b;
    let theirs = repository(b.workspace.id, 88, "evil/app").await?;
    let issue = Issue::factory()
        .in_team(&b.team, &b.states[IN_PROGRESS], &b.user)
        .create()
        .number(700_u64)
        .title("Ajena")
        .await?;
    let id = pull(&theirs, &issue, 9, "open", &["src/a.rs"]).await?;
    // The same hash, as if both repositories were one.
    create!(PullRequestFile {
        pull_request_id: id,
        path: "src/a.rs",
        path_hash: paths::hash(w.repo.id, "src/a.rs"),
        module: "src",
        status: "modified",
        ..
    })
    .await?;
    pull(&w.repo, &w.bookings, 1, "open", &["src/a.rs"]).await?;

    assert_eq!(changes_of(&app, &w, &w.bookings).await["collisions"], json!([]));
    assert_eq!(map(&app, &w).await["prs"]["total"], 1);
    Ok(())
}

#[laravel::test]
async fn the_pages_show_what_an_issue_touched(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    pull(&w.repo, &w.bookings, 1, "open", &["app/Modules/Issues/A.php"]).await?;
    let submission = Submission {
        summary: "Hecho".to_owned(),
        preview_url: None,
        evidence: Vec::new(),
        share_with_client: false,
    };
    let owner = w.w.owner();
    let handed = deliveries::submit(&w.w.door(owner).await?, &w.bookings, &submission).await?;
    assert!(handed.is_ok());

    let of = async |issue: &Issue| {
        let page = app.get(format!("/issues/{}", w.w.id(issue))).acting_as(owner).await;
        props(&page)["changes"].clone()
    };
    assert_eq!(of(&w.bookings).await["files"], 1);
    assert_eq!(of(&w.calendar).await, Value::Null);
    let decide = props(&app.get("/decide").acting_as(owner).await);
    assert_eq!(
        decide["reviews"][0]["changes"],
        json!({ "files": 1, "modules": ["Issues"], "untested": true, "tests": 0, "collisions": 0 })
    );
    for (days, shown) in [("7", 7), ("90", 90), ("5000", 30), ("x", 30)] {
        let page = props(&app.get(format!("/changes?days={days}")).acting_as(owner).await);
        assert_eq!(page["map"]["days"], shown);
        assert_eq!(page["map"]["prs"]["total"], 1);
    }
    Ok(())
}

#[laravel::test]
async fn the_change_map_is_for_members(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    pull(&w.repo, &w.bookings, 1, "open", &["src/a.rs"]).await?;
    let guest = User::factory().create().await?;
    join(&w.w.w.a.workspace, &guest, "guest").await?;

    app.get("/changes").acting_as(&guest).await.assert_redirect_to("/map");
    let issue = format!("/issues/{}", w.w.id(&w.bookings));
    assert_eq!(props(&app.get(issue).acting_as(&guest).await)["changes"], Value::Null);
    for (name, arguments) in [
        ("changes-map", json!({})),
        ("issues-changes", json!({ "identifier": w.w.id(&w.bookings) })),
    ] {
        assert_eq!(call_tool(&app, &guest, name, arguments).await["isError"], true);
    }
    Ok(())
}

#[laravel::test]
async fn a_workspace_without_github_is_told_so(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let map = tool(&app, w.owner(), "changes-map", json!({})).await;
    assert!(map["summary"].as_str().unwrap().contains("not connected"));
    let issue = w.issue(500, "Reservas", IN_PROGRESS, None, 0).await?;
    let changes = tool(&app, w.owner(), "issues-changes", json!({ "identifier": w.id(&issue) })).await;
    assert!(changes["summary"].as_str().unwrap().contains("no linked pull request"));
    Ok(())
}

#[laravel::test]
async fn a_backfill_brings_the_recent_pull_requests(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    signed_in_to_github().await?;
    let listed = |id: u64, number: u32, updated: &str| {
        let mut pull = payload("aaa");
        pull["id"] = json!(id);
        pull["number"] = json!(number);
        pull["updated_at"] = json!(updated);
        pull
    };
    let _http = client::fake()
        .with(
            "api.github.com/installation/repositories*",
            json!({ "repositories": [{
                "id": w.repo.github_id, "name": "app", "full_name": "acme/app", "owner": { "login": "acme" },
            }] }),
        )
        .with("api.github.com/repos/acme/app/branches*", json!([]))
        .with(
            "api.github.com/repos/acme/app/pulls*",
            json!([
                listed(1, 5, "2026-12-20T10:00:00Z"),
                listed(2, 6, "2020-01-01T10:00:00Z")
            ]),
        )
        .with("api.github.com/app/installations/*", json!({}));
    let queue = queue::fake().only::<SyncPullRequestFiles>();

    let since = "2026-01-01T00:00:00Z".parse().unwrap();
    let done = backfill(since).await?;

    assert_eq!(done.len(), 1);
    assert_eq!(done[0].1.pulls, 1);
    let numbers = GithubPullRequest::query().pluck(GithubPullRequest::number).await?;
    assert_eq!(numbers, [5]);
    queue.assert_pushed::<SyncPullRequestFiles>();
    Ok(())
}
