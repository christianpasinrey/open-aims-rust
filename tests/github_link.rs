//! The pull request link (Phase 5, Task 5.6): `src/modules/github/link.rs`, PHP's
//! `LinkPullRequestAction`. PHP's `LinkPullRequestActionTest` cases keep their names; the rest is
//! read from its source. The action is reached the way GitHub reaches it: a signed `pull_request`
//! delivery to `POST /gh/webhook` (and directly, through a member's door, for the return value).

mod support;

use app::modules::github::link::link_pull_request;
use app::modules::github::models::{
    GithubInstallation, GithubLink, GithubLinkedPullRequest, GithubPullRequest, LINKABLE_ISSUE, SOURCE_PULL_REQUEST,
};
use app::modules::issues::mails::IssueStatusChangedMail;
use app::modules::issues::models::{Issue, IssueActivity};
use hmac::{Hmac, KeyInit, Mac};
use laravel::mail;
use laravel::model::{Fill, create};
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

async fn installed(fixture: &WsFixture, external: &str) -> laravel::Result<GithubInstallation> {
    create!(GithubInstallation::factory() {
        workspace_id: fixture.workspace.id,
        installation_id: external,
    })
    .await
}

#[derive(Fill)]
#[fills(Issue)]
struct Branch {
    git_branch_name: Option<String>,
}

async fn on_branch(fixture: &WsFixture, issue: &Issue, branch: &str) -> laravel::Result<Issue> {
    fixture
        .door()
        .await?
        .update(
            issue,
            Branch {
                git_branch_name: Some(branch.to_owned()),
            },
        )
        .await
}

fn pull(node_id: &str, number: u32, branch: &str) -> Value {
    json!({
        "id": 7000 + u64::from(number),
        "number": number,
        "node_id": node_id,
        "title": "x",
        "state": "open",
        "html_url": "https://example.com",
        "head": { "ref": branch, "sha": "abc" },
        "base": { "ref": "main" },
        "user": { "login": "oc" },
        "created_at": "2027-01-10T08:00:00Z",
    })
}

async fn deliver(app: &Application, delivery: &str, external: u64, pull: &Value) {
    let payload = json!({
        "action": "opened",
        "installation": { "id": external },
        "repository": { "id": 501, "full_name": "acme/web" },
        "pull_request": pull,
    });
    let body = payload.to_string();
    let mut mac = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    let response = app
        .post("/gh/webhook")
        .header("x-github-event", "pull_request")
        .header("x-github-delivery", delivery)
        .header(
            "x-hub-signature-256",
            format!("sha256={}", hex::encode(mac.finalize().into_bytes())),
        )
        .body(body)
        .await;
    assert_eq!(response.status().as_u16(), 200, "{}", response.text());
}

async fn linked(fixture: &WsFixture) -> laravel::Result<Vec<GithubLinkedPullRequest>> {
    fixture
        .door()
        .await?
        .query::<GithubLinkedPullRequest>()
        .order_by(GithubLinkedPullRequest::id)
        .get()
        .await
}

async fn activities(fixture: &WsFixture, issue: &Issue) -> laravel::Result<Vec<IssueActivity>> {
    fixture
        .door()
        .await?
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(issue.id))
        .order_by(IssueActivity::id)
        .get()
        .await
}

fn kinds(rows: &[IssueActivity]) -> Vec<&str> {
    rows.iter().map(|row| row.kind.as_str()).collect()
}

async fn issue_now(fixture: &WsFixture, issue: &Issue) -> laravel::Result<Issue> {
    Ok(fixture
        .door()
        .await?
        .query::<Issue>()
        .filter(Issue::id.eq(issue.id))
        .first()
        .await?
        .expect("the issue"))
}

// ---------------------------------------------------------------------------------------------
// PHP's LinkPullRequestActionTest.
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn matches_by_exact_git_branch_name_first(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    // The branch also names AAA-2; the exact match wins.
    let issue = on_branch(&a, &a.issues[0], "feat/aaa-2-exact").await?;
    let ws = a.door().await?;
    assert_eq!(
        link_pull_request(&ws, &installation, &pull("PR_a", 7, "feat/aaa-2-exact")).await?,
        1
    );
    let rows = linked(&a).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].issue_id, issue.id);
    assert_eq!((rows[0].pr_number, rows[0].pr_node_id.as_deref()), (7, Some("PR_a")));
    assert_eq!((rows[0].pr_title.as_str(), rows[0].pr_state.as_str()), ("x", "open"));
    assert_eq!(
        (rows[0].pr_url.as_str(), rows[0].branch_name.as_str()),
        ("https://example.com", "feat/aaa-2-exact")
    );
    assert_eq!(rows[0].author_login.as_deref(), Some("oc"));
    assert_eq!(rows[0].opened_at, Some("2027-01-10T08:00:00Z".parse().unwrap()));
    let logged = activities(&a, &issue).await?;
    assert_eq!(kinds(&logged), ["branch_linked"]);
    assert_eq!(logged[0].actor_user_id, None);
    assert_eq!(
        logged[0].payload,
        Some(
            json!({ "branch_name": "feat/aaa-2-exact", "pr_number": 7, "pr_url": "https://example.com", "pr_title": "x" })
        )
    );
    Ok(())
}

#[laravel::test(app = configured)]
async fn falls_back_to_lam_n_parsing_when_no_exact_branch_match(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    let ws = a.door().await?;
    let key = a.team.key.to_lowercase();
    assert_eq!(
        link_pull_request(
            &ws,
            &installation,
            &pull("PR_b", 8, &format!("feature/{key}-2-something"))
        )
        .await?,
        1
    );
    assert_eq!(linked(&a).await?[0].issue_id, a.issues[1].id);
    Ok(())
}

#[laravel::test(app = configured)]
async fn returns_0_when_neither_branch_nor_identifier_matches(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    let ws = a.door().await?;
    let key = &a.team.key;
    for branch in [
        "main".to_owned(),
        "random-99".to_owned(),
        format!("{key}-999"),
        format!("{key}-99999999999999999999999999"),
        format!("{key}2"),
        String::new(),
    ] {
        assert_eq!(
            link_pull_request(&ws, &installation, &pull("PR_c", 9, &branch)).await?,
            0,
            "{branch}"
        );
    }
    let mut no_head = pull("PR_c", 9, "x");
    no_head["head"] = Value::Null;
    assert_eq!(link_pull_request(&ws, &installation, &no_head).await?, 0);
    assert!(linked(&a).await?.is_empty());
    Ok(())
}

#[laravel::test(app = configured)]
async fn upserts_by_installation_id_and_pr_node_id_re_running_does_not_duplicate(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    let ws = a.door().await?;
    let branch = format!("{}-1-fix", a.team.key);
    let first = pull("PR_d", 10, &branch);
    assert_eq!(link_pull_request(&ws, &installation, &first).await?, 1);
    assert_eq!(
        link_pull_request(&ws, &installation, &first).await?,
        0,
        "nothing changed"
    );
    let mut retitled = first.clone();
    retitled["title"] = json!("é".repeat(300));
    assert_eq!(link_pull_request(&ws, &installation, &retitled).await?, 1);

    let rows = linked(&a).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].pr_title.chars().count(), 250, "Str::limit(.., 250, '')");
    assert_eq!(
        kinds(&activities(&a, &a.issues[0]).await?),
        ["branch_linked"],
        "logged once"
    );
    Ok(())
}

#[laravel::test(app = configured)]
async fn resolves_merged_state_from_merged_at(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    let ws = a.door().await?;
    let branch = format!("{}-1-fix", a.team.key);
    let mut merged = pull("PR_e", 11, &branch);
    merged["state"] = json!("closed");
    merged["merged_at"] = json!("2027-01-11T09:30:00Z");
    link_pull_request(&ws, &installation, &merged).await?;
    let rows = linked(&a).await?;
    assert_eq!(rows[0].pr_state, "merged");
    assert_eq!(rows[0].merged_at, Some("2027-01-11T09:30:00Z".parse().unwrap()));

    let mut closed = pull("PR_f", 12, &format!("{}-2-fix", a.team.key));
    closed["state"] = json!("closed");
    link_pull_request(&ws, &installation, &closed).await?;
    let mut flagged = pull("PR_g", 13, &format!("{}-3-fix", a.team.key));
    flagged["merged"] = json!(true);
    link_pull_request(&ws, &installation, &flagged).await?;
    let states: Vec<String> = linked(&a).await?.into_iter().map(|row| row.pr_state).collect();
    assert_eq!(states, ["merged", "closed", "merged"]);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Through the webhook: the mirror link, the merge and the automatic transition.
// ---------------------------------------------------------------------------------------------

#[laravel::test(app = configured)]
async fn a_delivery_links_once_mirrors_the_link_and_a_merge_into_main_completes_the_issue(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let issue = &a.issues[0];
    let branch = format!("{}-1-fix", a.team.key.to_lowercase());
    let opened = pull("PR_h", 21, &branch);
    let mail = mail::fake();
    deliver(&app, "d-1", 9001, &opened).await;

    let ws = a.door().await?;
    assert_eq!(linked(&a).await?.len(), 1);
    assert_eq!(
        kinds(&activities(&a, issue).await?),
        ["branch_linked"],
        "D96: PHP links twice per delivery; once here"
    );
    let stored = ws
        .query::<GithubPullRequest>()
        .first()
        .await?
        .expect("the pull request row");
    let links = ws.query::<GithubLink>().get().await?;
    assert_eq!(links.len(), 1);
    assert_eq!(
        (
            links[0].source_type.as_str(),
            links[0].source_id,
            links[0].linkable_type.as_str(),
            links[0].linkable_id
        ),
        (SOURCE_PULL_REQUEST, stored.id, LINKABLE_ISSUE, issue.id)
    );
    assert!(links[0].auto);
    assert_eq!(links[0].linked_by_user_id, None);
    assert_eq!(
        issue_now(&a, issue).await?.workflow_state_id,
        a.states[1].id,
        "still in the backlog"
    );

    let mut merged = opened.clone();
    merged["state"] = json!("closed");
    merged["merged_at"] = json!("2027-01-11T09:30:00Z");
    deliver(&app, "d-2", 9001, &merged).await;

    let done = issue_now(&a, issue).await?;
    assert_eq!(done.workflow_state_id, a.states[4].id, "the team's completed state");
    assert!(done.completed_at.is_some());
    let logged = activities(&a, issue).await?;
    assert_eq!(kinds(&logged), ["branch_linked", "branch_merged", "status_changed"]);
    assert_eq!(
        logged[1].payload,
        Some(json!({ "branch_name": branch, "base_branch": "main", "pr_number": 21, "pr_url": "https://example.com" }))
    );
    let from = &a.states[1];
    let to = &a.states[4];
    assert_eq!(
        logged[2].payload,
        Some(json!({
            "from": { "id": from.id, "name": from.name, "type": from.kind, "color": from.color },
            "to": { "id": to.id, "name": to.name, "type": to.kind, "color": to.color },
            "auto": true,
            "reason": "pr_merged",
        }))
    );
    assert!(logged.iter().all(|row| row.actor_user_id.is_none()));
    assert_eq!(
        ws.query::<GithubLink>().count().await?,
        1,
        "the mirror link is not doubled"
    );

    // The creator is told, with no "changed by" (Task 5.1's listener, NULL actor).
    let queued = mail.queued::<IssueStatusChangedMail>();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].has_to(&a.user.email));
    assert_eq!(queued[0].mailable().actor_name, None);

    // The same merge again, and a later edit of the merged pull request: nothing more.
    deliver(&app, "d-3", 9001, &merged).await;
    assert_eq!(kinds(&activities(&a, issue).await?).len(), 3);
    Ok(())
}

#[laravel::test(app = configured)]
async fn a_merge_elsewhere_or_of_a_finished_issue_does_not_move_it(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    installed(&a, "9001").await?;
    let key = a.team.key.to_lowercase();

    // Merged into a branch that is neither `main` nor `master`.
    let mut into_develop = pull("PR_i", 31, &format!("{key}-1-x"));
    into_develop["merged"] = json!(true);
    into_develop["base"] = json!({ "ref": "develop" });
    deliver(&app, "d-1", 9001, &into_develop).await;
    assert_eq!(
        kinds(&activities(&a, &a.issues[0]).await?),
        ["branch_linked", "branch_merged"]
    );
    assert_eq!(issue_now(&a, &a.issues[0]).await?.workflow_state_id, a.states[1].id);

    // Into `master`, of an issue that is canceled already.
    #[derive(Fill)]
    #[fills(Issue)]
    struct Moved {
        workflow_state_id: u64,
    }
    a.door()
        .await?
        .update(
            &a.issues[1],
            Moved {
                workflow_state_id: a.states[5].id,
            },
        )
        .await?;
    let mut into_master = pull("PR_j", 32, &format!("{key}-2-x"));
    into_master["merged_at"] = json!("2027-01-11T09:30:00Z");
    into_master["base"] = json!({ "ref": "master" });
    deliver(&app, "d-2", 9001, &into_master).await;
    assert_eq!(
        kinds(&activities(&a, &a.issues[1]).await?),
        ["branch_linked", "branch_merged"]
    );
    assert_eq!(issue_now(&a, &a.issues[1]).await?.workflow_state_id, a.states[5].id);

    // Into `master`, of an open issue: it moves.
    let mut third = pull("PR_k", 33, &format!("{key}-3-x"));
    third["merged"] = json!(true);
    third["base"] = json!({ "ref": "master" });
    deliver(&app, "d-3", 9001, &third).await;
    assert_eq!(issue_now(&a, &a.issues[2]).await?.workflow_state_id, a.states[4].id);
    Ok(())
}

/// A branch name is matched inside the installation's workspace only: B's installation naming A's
/// issue (by identifier or by its exact branch) links nothing and moves nothing.
#[laravel::test(app = configured)]
async fn leak_a_pull_request_never_links_another_workspaces_issue(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    installed(&b, "9002").await?;
    on_branch(&a, &a.issues[1], "shared/secret-branch").await?;
    let key = a.team.key.to_lowercase();
    assert_ne!(a.team.key, b.team.key);

    let mut by_identifier = pull("PR_x", 41, &format!("{key}-1-steal"));
    by_identifier["merged"] = json!(true);
    deliver(&app, "d-1", 9002, &by_identifier).await;
    let mut by_branch = pull("PR_y", 42, "shared/secret-branch");
    by_branch["merged"] = json!(true);
    deliver(&app, "d-2", 9002, &by_branch).await;

    assert!(linked(&a).await?.is_empty());
    assert!(linked(&b).await?.is_empty());
    for issue in &a.issues {
        assert!(activities(&a, issue).await?.is_empty());
        assert_eq!(issue_now(&a, issue).await?.workflow_state_id, a.states[1].id);
    }
    app.assert_database_count("github_links", 0).await;
    app.assert_database_count("github_linked_pull_requests", 0).await;
    // B stored its pull requests; they are B's alone.
    assert_eq!(b.door().await?.query::<GithubPullRequest>().count().await?, 2);
    assert_eq!(a.door().await?.query::<GithubPullRequest>().count().await?, 0);
    Ok(())
}

/// PHP's quirk 8, kept: several issues on one branch share the one row, which ends on the last.
#[laravel::test(app = configured)]
async fn issues_that_share_a_branch_share_the_row(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let installation = installed(&a, "9001").await?;
    on_branch(&a, &a.issues[0], "feat/shared").await?;
    on_branch(&a, &a.issues[2], "feat/shared").await?;
    let ws = a.door().await?;
    assert_eq!(
        link_pull_request(&ws, &installation, &pull("PR_s", 51, "feat/shared")).await?,
        2
    );
    let rows = linked(&a).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].issue_id, a.issues[2].id);
    assert_eq!(kinds(&activities(&a, &a.issues[0]).await?), ["branch_linked"]);
    assert!(
        activities(&a, &a.issues[2]).await?.is_empty(),
        "the row existed by then"
    );
    Ok(())
}
