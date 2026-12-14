//! `POST /gh/webhook` (Phase 5, Task 5.5): `src/modules/github/{handlers,ingest}.rs`, PHP's
//! `GithubWebhookHandler` and `GithubEventIngester`. PHP has no test of its own for these; the
//! expectations are read from its source (`GithubWebhookHandler.php`, `GithubEventIngester.php`).
//! The secret is a fixed fake.

mod support;

use app::modules::github::models::{
    GithubBranch, GithubInstallation, GithubLink, GithubPullRequest, GithubRepo, GithubWebhookEvent, LINKABLE_ISSUE,
    SOURCE_BRANCH, SOURCE_PULL_REQUEST,
};
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::Sha256;
use support::{WsFixture, two_workspaces};

const SECRET: &str = "fake-webhook-secret-value";

fn configured() -> Application {
    app::testing::configure()
        .with_envs([("GITHUB_APP_WEBHOOK_SECRET", SECRET)])
        .create()
}

fn signature(body: &str, secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// A delivery signed with the configured secret.
async fn deliver(app: &Application, event: &str, delivery: &str, payload: &Value) -> TestResponse {
    let body = payload.to_string();
    app.post("/gh/webhook")
        .header("content-type", "application/json")
        .header("x-github-event", event)
        .header("x-github-delivery", delivery)
        .header("x-hub-signature-256", signature(&body, SECRET))
        .body(body)
        .await
}

fn assert_ok(response: &TestResponse) {
    assert_eq!(response.status().as_u16(), 200, "{}", response.text());
    assert_eq!(response.json(), json!({ "ok": true }));
}

/// An installation of `fixture`'s workspace known to GitHub as `external`.
async fn installed(fixture: &WsFixture, external: &str) -> laravel::Result<GithubInstallation> {
    create!(GithubInstallation::factory() {
        workspace_id: fixture.workspace.id,
        installation_id: external,
    })
    .await
}

fn repository(id: u64, full_name: &str) -> Value {
    json!({
        "id": id,
        "node_id": "R_node",
        "full_name": full_name,
        "default_branch": "develop",
        "language": "Rust",
        "private": false,
        "archived": false,
        "html_url": format!("https://github.com/{full_name}"),
        "description": "A repository",
        "pushed_at": 1_800_000_000,
    })
}

fn pull_request(id: u64, number: u32, branch: &str) -> Value {
    json!({
        "id": id,
        "node_id": "PR_node",
        "number": number,
        "title": "Add the feed",
        "body": "Closes nothing",
        "state": "open",
        "merged": false,
        "draft": true,
        "user": { "login": "octo", "id": 42 },
        "head": { "ref": branch, "sha": "abc123" },
        "base": { "ref": "main" },
        "merge_commit_sha": null,
        "additions": 10,
        "deletions": 2,
        "changed_files": 3,
        "commits": 4,
        "html_url": "https://github.com/acme/web/pull/7",
        "created_at": "2027-01-10T08:00:00Z",
        "closed_at": null,
        "merged_at": null,
    })
}

async fn events(fixture: &WsFixture) -> laravel::Result<Vec<GithubWebhookEvent>> {
    fixture
        .door()
        .await?
        .query::<GithubWebhookEvent>()
        .order_by(GithubWebhookEvent::id)
        .get()
        .await
}

async fn installation_of(fixture: &WsFixture) -> laravel::Result<Option<GithubInstallation>> {
    fixture.door().await?.query::<GithubInstallation>().first().await
}

// ---------------------------------------------------------------------------------------------
// The signature (D87) and unknown installations (D103).
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn a_delivery_that_does_not_verify_is_refused_and_nothing_is_stored(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let payload = json!({ "action": "suspend", "installation": { "id": 9001 } });
    let body = payload.to_string();
    let attempts = [
        ("sha256=zzz".to_owned(), body.clone()),
        (String::new(), body.clone()),
        (signature(&body, "another-secret"), body.clone()),
        (signature(&body, SECRET), format!("{body} ")),
        (signature(&body, SECRET).replace("sha256=", "sha1="), body.clone()),
    ];
    for (signature, body) in attempts {
        let response = app
            .post("/gh/webhook")
            .header("x-github-event", "installation")
            .header("x-github-delivery", "d-bad")
            .header("x-hub-signature-256", &signature)
            .body(body)
            .await;
        assert_eq!(response.status().as_u16(), 401, "{signature}");
        assert_eq!(response.json(), json!({ "ok": false, "reason": "invalid signature" }));
    }
    let unsigned = app.post("/gh/webhook").body(body).await;
    assert_eq!(unsigned.status().as_u16(), 401);
    app.assert_database_count("github_webhook_events", 0).await; // PHP stores these; D87 does not.
    let installation = a.door().await?.query::<GithubInstallation>().first().await?.unwrap();
    assert_eq!(installation.suspended_at, None);
    Ok(())
}

/// Without a configured secret nothing verifies, whatever the header says.
#[laravel::test]
async fn without_a_secret_every_delivery_is_refused(app: Application) -> laravel::Result<()> {
    let body = "{}";
    for signature in [signature(body, ""), "sha256=".to_owned(), String::new()] {
        let response = app
            .post("/gh/webhook")
            .header("x-github-event", "ping")
            .header("x-hub-signature-256", &signature)
            .body(body)
            .await;
        assert_eq!(response.status().as_u16(), 401, "{signature}");
    }
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_signed_delivery_of_an_installation_no_workspace_has_is_answered_and_not_stored(
    app: Application,
) -> laravel::Result<()> {
    let (_a, _b) = two_workspaces(&app).await?;
    let cases = [
        ("ping", json!({ "zen": "Keep it logically awesome." }), 200, None),
        (
            "installation",
            json!({ "action": "created", "installation": { "id": 777 } }),
            200,
            None,
        ),
        ("installation", json!({ "action": "created" }), 422, Some("missing id")),
        (
            "installation",
            json!({ "action": "created", "installation": { "id": 0 } }),
            422,
            Some("missing id"),
        ),
        (
            "push",
            json!({ "ref": "refs/heads/main", "installation": { "id": 777 }, "repository": repository(1, "acme/web") }),
            200,
            None,
        ),
        (
            "pull_request",
            json!({ "action": "opened", "installation": { "id": 777 }, "pull_request": pull_request(5, 7, "eng-1") }),
            200,
            None,
        ),
        (
            "pull_request",
            json!({ "action": "opened", "pull_request": pull_request(5, 7, "eng-1") }),
            422,
            Some("missing installation"),
        ),
        ("pull_request", json!({ "action": "labeled" }), 200, None),
        (
            "issues",
            json!({ "action": "opened", "installation": { "id": 777 } }),
            200,
            None,
        ),
        ("", json!([1, 2, 3]), 200, None),
    ];
    for (index, (event, payload, status, reason)) in cases.iter().enumerate() {
        let response = deliver(&app, event, &format!("d-{index}"), payload).await;
        assert_eq!(response.status().as_u16(), *status, "{event} {payload}");
        match reason {
            Some(reason) => assert_eq!(response.json(), json!({ "ok": false, "reason": reason })),
            None => assert_eq!(response.json(), json!({ "ok": true })),
        }
    }
    // A body that is not JSON is an empty payload, as PHP's `json_decode(..) ?: []`.
    let body = "not json";
    let response = app
        .post("/gh/webhook")
        .header("x-github-event", "ping")
        .header("x-hub-signature-256", signature(body, SECRET))
        .body(body)
        .await;
    assert_ok(&response);
    for table in [
        "github_webhook_events",
        "github_repos",
        "github_branches",
        "github_pull_requests",
    ] {
        app.assert_database_count(table, 0).await;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The ingester.
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn a_push_stores_the_delivery_the_repository_and_the_branch(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    installed(&b, "9002").await?;
    let _http = client::fake().prevent_stray_requests();
    let payload = json!({
        "ref": "refs/heads/eng-1-feed",
        "after": "f00d",
        "deleted": false,
        "pusher": { "name": "octo" },
        "sender": { "login": "someone-else" },
        "head_commit": { "timestamp": "2027-01-15T10:00:00+02:00" },
        "installation": { "id": 9001 },
        "repository": repository(501, "acme/web"),
    });
    assert_ok(&deliver(&app, "push", "d-1", &payload).await);

    let ws = a.door().await?;
    let stored = events(&a).await?;
    assert_eq!(stored.len(), 1);
    let event = &stored[0];
    assert_eq!(event.delivery_id, "d-1");
    assert_eq!(event.installation_id, Some(installation.id));
    assert_eq!(event.installation_external_id.as_deref(), Some("9001"));
    assert_eq!((event.event_type.as_str(), event.action.as_deref()), ("push", None));
    assert_eq!(event.repository_full_name.as_deref(), Some("acme/web"));
    assert_eq!(event.sender_login.as_deref(), Some("someone-else"));
    assert!(event.signature_ok);
    assert_eq!(event.payload, payload);
    assert!(event.processed_at.is_some());
    assert_eq!(event.processing_error, None);

    let repo = ws.query::<GithubRepo>().first().await?.expect("the repository");
    assert_eq!((repo.installation_id, repo.github_id), (installation.id, 501));
    assert_eq!(repo.full_name, "acme/web");
    assert_eq!(repo.default_branch, "develop");
    assert_eq!(repo.language.as_deref(), Some("Rust"));
    assert!(!repo.private && !repo.archived);
    assert_eq!(repo.node_id.as_deref(), Some("R_node"));
    assert_eq!(
        repo.last_pushed_at,
        Some(laravel::time::Timestamp::from_second(1_800_000_000).unwrap())
    );

    let branch = ws.query::<GithubBranch>().first().await?.expect("the branch");
    assert_eq!((branch.repo_id, branch.name.as_str()), (repo.id, "eng-1-feed"));
    assert_eq!(branch.head_sha.as_deref(), Some("f00d"));
    assert_eq!(branch.last_pusher_login.as_deref(), Some("octo"));
    assert_eq!(branch.last_pushed_at, Some("2027-01-15T08:00:00Z".parse().unwrap()));

    // Nothing of it is B's.
    let ws_b = b.door().await?;
    assert_eq!(ws_b.query::<GithubRepo>().count().await?, 0);
    assert!(events(&b).await?.is_empty());
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_delivery_seen_before_is_answered_again_without_a_second_derivation(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let first = json!({
        "ref": "refs/heads/main", "after": "one",
        "installation": { "id": 9001 }, "repository": repository(501, "acme/web"),
    });
    let replay = json!({
        "ref": "refs/heads/main", "after": "two",
        "installation": { "id": 9001 }, "repository": repository(501, "acme/renamed"),
    });
    assert_ok(&deliver(&app, "push", "d-same", &first).await);
    assert_ok(&deliver(&app, "push", "d-same", &replay).await);

    let ws = a.door().await?;
    assert_eq!(events(&a).await?.len(), 1);
    assert_eq!(
        ws.query::<GithubBranch>().first().await?.unwrap().head_sha.as_deref(),
        Some("one")
    );
    assert_eq!(ws.query::<GithubRepo>().first().await?.unwrap().full_name, "acme/web");

    // A delivery with no id gets one of its own each time.
    for _ in 0..2 {
        assert_ok(&deliver(&app, "ping", "", &json!({ "installation": { "id": 9001 } })).await);
    }
    let stored = events(&a).await?;
    assert_eq!(stored.len(), 3);
    assert_ne!(stored[1].delivery_id, stored[2].delivery_id);
    assert_eq!(stored[1].delivery_id.len(), 36);
    Ok(())
}

#[laravel::test(app = configured)]
async fn pushes_and_ref_events_move_restore_and_trash_branches(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let ws = a.door().await?;
    let base = |extra: Value| {
        let mut payload = json!({ "installation": { "id": 9001 }, "repository": repository(501, "acme/web") });
        for (key, value) in extra.as_object().unwrap() {
            payload[key] = value.clone();
        }
        payload
    };
    let branch = || async {
        ws.query_with_trashed::<GithubBranch>()
            .filter(GithubBranch::name.eq("feature"))
            .first()
            .await
    };

    // A tag push and a ref event that is not a branch change nothing.
    assert_ok(
        &deliver(
            &app,
            "push",
            "d-1",
            &base(json!({ "ref": "refs/tags/v1", "after": "t" })),
        )
        .await,
    );
    assert_ok(&deliver(&app, "create", "d-2", &base(json!({ "ref": "v1", "ref_type": "tag" }))).await);
    assert_ok(&deliver(&app, "create", "d-3", &base(json!({ "ref": "", "ref_type": "branch" }))).await);
    assert_eq!(ws.query_with_trashed::<GithubBranch>().count().await?, 0);

    assert_ok(
        &deliver(
            &app,
            "create",
            "d-4",
            &base(json!({ "ref": "feature", "ref_type": "branch" })),
        )
        .await,
    );
    let created = branch().await?.expect("created");
    assert_eq!((created.head_sha.as_deref(), created.deleted_at), (None, None));

    assert_ok(
        &deliver(
            &app,
            "push",
            "d-5",
            &base(json!({ "ref": "refs/heads/feature", "after": "aaa" })),
        )
        .await,
    );
    assert_eq!(branch().await?.unwrap().head_sha.as_deref(), Some("aaa"));
    // No pusher: the sender; no head commit: the repository's `pushed_at`.
    assert_ok(
        &deliver(
            &app,
            "push",
            "d-6",
            &base(json!({ "ref": "refs/heads/feature", "after": "", "sender": { "login": "hubot" } })),
        )
        .await,
    );
    let pushed = branch().await?.unwrap();
    assert_eq!(
        pushed.head_sha.as_deref(),
        Some("aaa"),
        "an empty `after` keeps the head"
    );
    assert_eq!(pushed.last_pusher_login.as_deref(), Some("hubot"));
    assert_eq!(
        pushed.last_pushed_at,
        Some(laravel::time::Timestamp::from_second(1_800_000_000).unwrap())
    );

    assert_ok(
        &deliver(
            &app,
            "delete",
            "d-7",
            &base(json!({ "ref": "feature", "ref_type": "branch" })),
        )
        .await,
    );
    assert!(branch().await?.unwrap().deleted_at.is_some());
    assert_ok(
        &deliver(
            &app,
            "create",
            "d-8",
            &base(json!({ "ref": "feature", "ref_type": "branch" })),
        )
        .await,
    );
    assert_eq!(branch().await?.unwrap().deleted_at, None);
    assert_ok(
        &deliver(
            &app,
            "push",
            "d-9",
            &base(json!({ "ref": "refs/heads/feature", "after": "bbb", "deleted": true })),
        )
        .await,
    );
    let gone = branch().await?.unwrap();
    assert!(gone.deleted_at.is_some());
    assert_eq!(gone.head_sha.as_deref(), Some("bbb"));
    // A push to a trashed branch restores it.
    assert_ok(
        &deliver(
            &app,
            "push",
            "d-10",
            &base(json!({ "ref": "refs/heads/feature", "after": "ccc" })),
        )
        .await,
    );
    assert_eq!(branch().await?.unwrap().deleted_at, None);

    assert_eq!(ws.query_with_trashed::<GithubBranch>().count().await?, 1);
    assert_eq!(ws.query::<GithubRepo>().count().await?, 1);
    assert!(events(&a).await?.iter().all(|event| event.processed_at.is_some()));
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_pull_request_event_stores_the_pull_request_and_its_head_branch(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let ws = a.door().await?;
    let opened = json!({
        "action": "opened",
        "installation": { "id": 9001 },
        "repository": repository(501, "acme/web"),
        "sender": { "login": "octo" },
        "pull_request": pull_request(7001, 7, "eng-1-feed"),
    });
    assert_ok(&deliver(&app, "pull_request", "d-1", &opened).await);

    let repo = ws.query::<GithubRepo>().first().await?.unwrap();
    let branch = ws.query::<GithubBranch>().first().await?.expect("the head branch");
    assert_eq!(
        (branch.name.as_str(), branch.head_sha.as_deref()),
        ("eng-1-feed", Some("abc123"))
    );
    let pull = ws
        .query::<GithubPullRequest>()
        .first()
        .await?
        .expect("the pull request");
    assert_eq!((pull.repo_id, pull.github_id, pull.number), (repo.id, 7001, 7));
    assert_eq!(pull.title, "Add the feed");
    assert_eq!(pull.body.as_deref(), Some("Closes nothing"));
    assert_eq!((pull.state.as_str(), pull.merged, pull.draft), ("open", false, true));
    assert_eq!((pull.author_login.as_deref(), pull.author_id), (Some("octo"), Some(42)));
    assert_eq!(
        (pull.head_branch_name.as_deref(), pull.head_branch_id),
        (Some("eng-1-feed"), Some(branch.id))
    );
    assert_eq!(
        (pull.head_sha.as_deref(), pull.base_ref.as_deref()),
        (Some("abc123"), Some("main"))
    );
    assert_eq!(pull.merge_commit_sha, None);
    assert_eq!(
        (pull.additions, pull.deletions, pull.changed_files, pull.commits_count),
        (10, 2, 3, 4)
    );
    assert_eq!(pull.opened_at, Some("2027-01-10T08:00:00Z".parse().unwrap()));
    assert_eq!((pull.closed_at, pull.merged_at), (None, None));
    assert_eq!(events(&a).await?[0].action.as_deref(), Some("opened"));

    // The merge: the same row, brought up to date; `merged_at` alone makes it merged.
    let mut merged = opened.clone();
    merged["action"] = json!("closed");
    merged["pull_request"]["state"] = json!("closed");
    merged["pull_request"]["title"] = json!("x".repeat(600));
    merged["pull_request"]["merged_at"] = json!("2027-01-11T09:30:00Z");
    merged["pull_request"]["closed_at"] = json!("2027-01-11T09:30:00Z");
    merged["pull_request"]["merge_commit_sha"] = json!("beef");
    assert_ok(&deliver(&app, "pull_request", "d-2", &merged).await);
    assert_eq!(ws.query::<GithubPullRequest>().count().await?, 1);
    let pull = ws.query::<GithubPullRequest>().first().await?.unwrap();
    assert!(pull.merged);
    assert_eq!(pull.state, "closed");
    assert_eq!(pull.title.chars().count(), 500);
    assert_eq!(pull.merged_at, Some("2027-01-11T09:30:00Z".parse().unwrap()));
    assert_eq!(pull.merge_commit_sha.as_deref(), Some("beef"));

    // PHP's answers for what it does not link.
    let mut labeled = opened.clone();
    labeled["action"] = json!("labeled");
    assert_ok(&deliver(&app, "pull_request", "d-3", &labeled).await);
    let mut empty = opened.clone();
    empty["pull_request"] = json!({});
    let refused = deliver(&app, "pull_request", "d-4", &empty).await;
    assert_eq!(refused.status().as_u16(), 422);
    assert_eq!(refused.json(), json!({ "ok": false, "reason": "empty pull_request" }));
    assert_eq!(
        events(&a).await?.len(),
        4,
        "a refused delivery of a known installation is stored, as PHP"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Isolation.
// ---------------------------------------------------------------------------------------------

/// GitHub's ids are global, the rows are a workspace's: a delivery of A's installation never
/// touches a repository, branch or pull request B holds under the same GitHub id.
#[laravel::test(app = configured)]
async fn leak_a_delivery_never_touches_another_workspaces_rows(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let theirs = installed(&b, "9002").await?;
    let their_repo = create!(GithubRepo::factory() {
        installation_id: theirs.id,
        github_id: 501_u64,
        full_name: "theirs/secret",
    })
    .await?;
    let their_branch =
        create!(GithubBranch::factory() { repo_id: their_repo.id, name: "main", head_sha: Some("keep".to_owned()) })
            .await?;
    let their_pull = create!(GithubPullRequest::factory() {
        repo_id: their_repo.id,
        github_id: 7001_u64,
        number: 7_u32,
        title: "Theirs",
    })
    .await?;

    // A's installation claims the same repository and pull request ids.
    let push = json!({
        "ref": "refs/heads/main", "after": "evil",
        "installation": { "id": 9001 }, "repository": repository(501, "acme/hijack"),
    });
    assert_ok(&deliver(&app, "push", "d-1", &push).await);
    let pull = json!({
        "action": "opened", "installation": { "id": 9001 },
        "repository": repository(502, "acme/web"),
        "pull_request": pull_request(7001, 7, "main"),
    });
    assert_ok(&deliver(&app, "pull_request", "d-2", &pull).await);

    let ws_b = b.door().await?;
    let repo = ws_b.query::<GithubRepo>().first().await?.unwrap();
    assert_eq!(
        (repo.id, repo.installation_id, repo.full_name.as_str()),
        (their_repo.id, theirs.id, "theirs/secret")
    );
    let branch = ws_b.query::<GithubBranch>().first().await?.unwrap();
    assert_eq!((branch.id, branch.head_sha.as_deref()), (their_branch.id, Some("keep")));
    let kept = ws_b.query::<GithubPullRequest>().first().await?.unwrap();
    assert_eq!(
        (kept.id, kept.repo_id, kept.title.as_str()),
        (their_pull.id, their_repo.id, "Theirs")
    );
    assert!(events(&b).await?.is_empty());

    // In A: both deliveries are stored with their failure, and nothing half done is left.
    let stored = events(&a).await?;
    assert_eq!(stored.len(), 2);
    for event in &stored {
        assert_eq!(event.processed_at, None, "{}", event.delivery_id);
        assert_eq!(event.processing_error.as_deref(), Some("database error"));
    }
    let ws_a = a.door().await?;
    assert_eq!(
        ws_a.query::<GithubRepo>().count().await?,
        0,
        "the savepoint rolled the repository back"
    );
    assert_eq!(ws_a.query_with_trashed::<GithubBranch>().count().await?, 0);
    assert_eq!(ws_a.query::<GithubPullRequest>().count().await?, 0);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The installation lifecycle (D104).
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn suspend_and_unsuspend_mark_the_installation(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    installed(&b, "9002").await?;
    let lifecycle = |action: &str| json!({ "action": action, "installation": { "id": 9001 } });

    assert_ok(&deliver(&app, "installation", "d-1", &lifecycle("suspend")).await);
    assert!(installation_of(&a).await?.unwrap().suspended_at.is_some());
    assert_eq!(installation_of(&b).await?.unwrap().suspended_at, None);
    assert_ok(&deliver(&app, "installation", "d-2", &lifecycle("unsuspend")).await);
    assert_eq!(installation_of(&a).await?.unwrap().suspended_at, None);
    assert_ok(&deliver(&app, "installation", "d-3", &lifecycle("new_permissions_accepted")).await);
    assert!(installation_of(&a).await?.is_some());
    assert_eq!(events(&a).await?.len(), 3);
    Ok(())
}

#[laravel::test(app = configured)]
async fn an_uninstall_deletes_the_installation_with_its_rows_and_links(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ours = installed(&a, "9001").await?;
    let theirs = installed(&b, "9002").await?;
    let repo = create!(GithubRepo::factory() { installation_id: ours.id }).await?;
    let branch = create!(GithubBranch::factory() { repo_id: repo.id }).await?;
    let trashed = create!(GithubBranch::factory() { repo_id: repo.id, name: "old" }).await?;
    a.door().await?.trash(&trashed).await?;
    let pull = create!(GithubPullRequest::factory() { repo_id: repo.id }).await?;
    for (source_type, source_id) in [
        (SOURCE_BRANCH, branch.id),
        (SOURCE_BRANCH, trashed.id),
        (SOURCE_PULL_REQUEST, pull.id),
    ] {
        create!(GithubLink::factory() {
            source_type: source_type,
            source_id: source_id,
            linkable_type: LINKABLE_ISSUE,
            linkable_id: a.issues[0].id,
        })
        .await?;
    }
    let their_repo = create!(GithubRepo::factory() { installation_id: theirs.id }).await?;
    let their_branch = create!(GithubBranch::factory() { repo_id: their_repo.id }).await?;
    create!(GithubLink::factory() {
        source_type: SOURCE_BRANCH,
        source_id: their_branch.id,
        linkable_type: LINKABLE_ISSUE,
        linkable_id: b.issues[0].id,
    })
    .await?;

    let uninstall = json!({ "action": "deleted", "installation": { "id": 9001 } });
    assert_ok(&deliver(&app, "installation", "d-1", &uninstall).await);

    let ws_a = a.door().await?;
    assert_eq!(ws_a.query::<GithubInstallation>().count().await?, 0);
    assert_eq!(ws_a.query::<GithubRepo>().count().await?, 0);
    assert_eq!(ws_a.query_with_trashed::<GithubBranch>().count().await?, 0);
    assert_eq!(ws_a.query::<GithubPullRequest>().count().await?, 0);
    app.assert_database_count("github_links", 1).await;
    let ws_b = b.door().await?;
    assert_eq!(ws_b.query::<GithubInstallation>().count().await?, 1);
    assert_eq!(ws_b.query::<GithubLink>().count().await?, 1);
    // A's issue is untouched.
    assert_eq!(
        ws_a.query::<app::modules::issues::models::Issue>().count().await?,
        a.issues.len() as u64
    );

    // A second uninstall is an unknown installation.
    assert_ok(&deliver(&app, "installation", "d-2", &uninstall).await);
    Ok(())
}

/// D102/D104: a link whose other end is not this workspace's cannot be judged, so it is never
/// deleted; the uninstall keeps the installation and records why.
#[laravel::test(app = configured)]
async fn an_uninstall_with_a_link_it_cannot_judge_keeps_the_installation(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ours = installed(&a, "9001").await?;
    let repo = create!(GithubRepo::factory() { installation_id: ours.id }).await?;
    let branch = create!(GithubBranch::factory() { repo_id: repo.id }).await?;
    // Corrupt: A's branch linked to B's issue.
    create!(GithubLink::factory() {
        source_type: SOURCE_BRANCH,
        source_id: branch.id,
        linkable_type: LINKABLE_ISSUE,
        linkable_id: b.issues[0].id,
    })
    .await?;

    let uninstall = json!({ "action": "deleted", "installation": { "id": 9001 } });
    assert_ok(&deliver(&app, "installation", "d-1", &uninstall).await);

    let ws_a = a.door().await?;
    assert_eq!(ws_a.query::<GithubInstallation>().count().await?, 1);
    assert_eq!(ws_a.query::<GithubBranch>().count().await?, 1);
    app.assert_database_count("github_links", 1).await;
    let stored = events(&a).await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].processed_at, None);
    assert_eq!(
        stored[0].processing_error.as_deref(),
        Some("refused by the workspace boundary")
    );
    Ok(())
}

/// D99: a delivery larger than the default body limit is taken, up to 25 MB, on this route.
#[laravel::test(app = configured)]
async fn a_large_delivery_is_accepted(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let payload = json!({ "installation": { "id": 9001 }, "padding": "x".repeat(3 * 1024 * 1024) });
    assert_ok(&deliver(&app, "ping", "d-big", &payload).await);
    // Counted, not read: MySQL refuses to sort rows that carry a payload this large ("Out of sort
    // memory"), so nothing may list deliveries with their payload in an `ORDER BY`.
    assert_eq!(a.door().await?.query::<GithubWebhookEvent>().count().await?, 1);
    Ok(())
}
