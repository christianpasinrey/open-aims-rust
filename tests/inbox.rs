//! Task 2.5: `GET /inbox` and `GET /plans/{plan}/raw`, replayed against what the PHP app answered
//! (`inertia-inbox.json`, `inertia-inbox-preview.json`, `inbox-cases.json`, `plans-raw.json`, from
//! `tools/reference/sections/p2-5-inbox-plans.php`), plus PHP's own tests and the strip-tags subset.
//! The dump ran on its own world, rebuilt here by [`World::new`].

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::issues::inbox::{snippet, strip_tags};
use app::modules::issues::models::{Comment, Issue};
use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Map, Value, json};
use support::join;
use support::normalize::normalize;
use support::php_dump::php_dump_dataset;

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

struct World {
    users: HashMap<&'static str, User>,
    plans: HashMap<&'static str, Plan>,
}

fn start() -> Timestamp {
    "2026-02-10T09:00:00Z".parse().unwrap()
}

impl World {
    /// The dump's dataset plus the section's cleo, dan, ENG-4 to ENG-28, comments and plans (see the
    /// header of the PHP section for the timeline).
    async fn new(app: &Application) -> laravel::Result<Self> {
        let (a, b) = php_dump_dataset(app).await?;
        let at = |minutes: i64| app.travel_to(start() + minutes.minutes());
        app.travel_to(start());
        let mut users = HashMap::new();
        for (who, name) in [("cleo", "Cleo Example"), ("dan", "Dan Example")] {
            let user = create!(User::factory() {
                name: name,
                email: format!("p25-{who}@example.test"),
                email_verified_at: laravel::now(),
            })
            .await?;
            join(&a.workspace, &user, "member").await?;
            users.insert(who, user);
        }
        users.insert("ada", a.user.clone());
        users.insert("ben", b.user.clone());
        let (ada, cleo, dan) = (&users["ada"], &users["cleo"], &users["dan"]);

        let comment = async |issue: &Issue, user: &User, body: &str| -> laravel::Result<Comment> {
            create!(Comment::factory() { issue_id: issue.id, user_id: user.id, body: body }).await
        };
        let issue =
            async |number: u64, title: &str, creator: &User, assignee: Option<&User>| -> laravel::Result<Issue> {
                let mut draft = Issue::factory()
                    .in_team(&a.team, a.state("Todo"), creator)
                    .create()
                    .number(number)
                    .title(title);
                if let Some(assignee) = assignee {
                    draft = draft.assignee_user_id(assignee.id);
                }
                draft.await
            };

        let (issue1, issue2, issue3) = (&a.issues[0], &a.issues[1], &a.issues[2]);
        for n in 1..=45 {
            at(n);
            comment(issue3, cleo, &format!("c{n}")).await?;
        }
        at(61);
        let issue4 = Issue::factory()
            .in_team(&a.team, a.state("Todo"), cleo)
            .create()
            .number(4)
            .title("Assigned by Cleo")
            .assignee_user_id(ada.id)
            .priority(2_u8)
            .description("é".repeat(8100))
            .await?;
        comment(&issue4, dan, "same second as the issue").await?;
        at(62);
        let issue5 = Issue::factory()
            .in_team(&a.team, a.state("Todo"), ada)
            .create()
            .number(5)
            .title("Archived and mine")
            .assignee_user_id(ada.id)
            .archived_at(laravel::now().timestamp())
            .await?;
        at(63);
        let mut issue6 = issue(6, "Given to Cleo", ada, Some(cleo)).await?;
        let issue7 = issue(7, "Cleo to Dan", cleo, Some(dan)).await?;
        comment(&issue7, dan, "about an issue ada has nothing to do with").await?;
        at(64);
        comment(issue1, cleo, "<p>Hello   <b>world</b></p>\n there").await?;
        at(65);
        comment(issue1, ada, "my own comment").await?;
        at(66);
        comment(&issue4, dan, &format!("<p>{} {}</p>", "a".repeat(159), "b".repeat(20))).await?;
        at(67);
        comment(&issue5, cleo, "on the archived one").await?;
        at(68);
        comment(
            issue2,
            cleo,
            "<p class=\"a>b\">Tom &amp; Jerry</p>  x < y   and 3 > 2 <!-- hidden --> done",
        )
        .await?;
        at(69);
        comment(issue2, dan, "unterminated <b and more").await?;
        at(70);
        comment(issue2, cleo, "love <3 you").await?;
        at(71);
        comment(issue2, dan, "<br>").await?;
        at(72);
        comment(issue2, cleo, &"ñ".repeat(200)).await?;
        at(73);
        update!(issue6 {
            title: "Given to Cleo (retitled)"
        })
        .await?;
        at(74);
        let mut issue1 = issue1.clone();
        update!(issue1 { priority: 2_u8 }).await?;
        for number in 8..=27 {
            at(60 + number as i64 + 12);
            issue(number, &format!("Bulk {number}"), ada, Some(cleo)).await?;
        }
        at(130);
        let mut issue28 = issue(28, "Trashed", ada, None).await?;

        // Rows without a timestamp: eve's ENG-29 has no `updated_at`, cleo's comment on it no `created_at`.
        let eve = create!(User::factory() {
            name: "Eve Example",
            email: "p25-eve@example.test",
            email_verified_at: laravel::now(),
        })
        .await?;
        join(&a.workspace, &eve, "member").await?;
        at(131);
        let issue29 = issue(29, "No updated_at", &eve, Some(&eve)).await?;
        at(132);
        let issue30 = issue(30, "Has updated_at", &eve, Some(&eve)).await?;
        at(133);
        comment(&issue29, cleo, "no created_at").await?;
        at(134);
        comment(&issue30, dan, "has created_at").await?;
        let issue29_id = issue29.id;
        laravel::db::query!("UPDATE issues SET updated_at = NULL WHERE id = {issue29_id}")
            .statement()
            .await?;
        laravel::db::query!("UPDATE comments SET created_at = NULL WHERE issue_id = {issue29_id}")
            .statement()
            .await?;
        users.insert("eve", eve);

        let plan = async |kind: &str, id: u64, format: &str, content: &str| -> laravel::Result<Plan> {
            create!(Plan::factory() { planable_type: kind, planable_id: id, format: format, content: content }).await
        };
        let mut plans = HashMap::new();
        plans.insert(
            "html",
            plan(
                ISSUE_PLANABLE,
                issue1.id,
                "html",
                "<h1>Plan</h1><script>window.planRan = 1</script> é",
            )
            .await?,
        );
        plans.insert(
            "md",
            plan(ISSUE_PLANABLE, issue2.id, "md", "# Title\n\n<b>raw</b> text").await?,
        );
        plans.insert(
            "project",
            plan(PROJECT_PLANABLE, a.project.id, "html", "<p>project plan</p>").await?,
        );
        plans.insert(
            "trashed",
            plan(ISSUE_PLANABLE, issue28.id, "html", "<p>plan of a trashed issue</p>").await?,
        );
        update!(issue28 {
            deleted_at: laravel::now().timestamp()
        })
        .await?;
        plans.insert(
            "other",
            plan(ISSUE_PLANABLE, b.issues[0].id, "html", "<p>secret of workspace B</p>").await?,
        );

        app.travel_to("2026-02-11T09:00:00Z".parse::<Timestamp>().unwrap());
        Ok(Self { users, plans })
    }
}

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}")))
        .expect("the fixture is valid JSON")
}

/// `{component, props: {feed?, counts, preview}}` as the section dumped it, normalised.
fn page_document(response: &TestResponse, with_feed: bool) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = Map::new();
    if with_feed {
        props.insert("feed".to_owned(), page.props["feed"].clone());
    }
    props.insert("counts".to_owned(), page.props["counts"].clone());
    props.insert(
        "preview".to_owned(),
        page.props.get("preview").cloned().unwrap_or(Value::Null),
    );
    normalize(&json!({ "component": page.component, "props": props }))
}

fn assert_same(actual: &Value, expected: &Value, what: &str) {
    assert_eq!(actual, expected, "{what} differs from the PHP fixture");
    assert_eq!(
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap(),
        "{what}: same values, but the keys are not in PHP's order"
    );
}

#[laravel::test(app = app_named_like_php)]
async fn the_inbox_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ada = &world.users["ada"];

    let response = app.get("/inbox").acting_as(ada).await;
    response.assert_ok();
    assert_same(
        &page_document(&response, true),
        &fixture("inertia-inbox.json"),
        "GET /inbox",
    );

    let response = app.get("/inbox?preview=ENG-1").acting_as(ada).await;
    response.assert_ok();
    assert_same(
        &page_document(&response, true),
        &fixture("inertia-inbox-preview.json"),
        "GET /inbox?preview=ENG-1",
    );
    Ok(())
}

/// PHP's `parse_str` turns an unclosed `[` into `_`: `preview[=y` is the variable `preview_`, so it
/// leaves `preview` alone. Only `preview[…]` with a `]` makes `preview` an array (Task 4.7, F3; the
/// same reading as the graph routes' `validated_query`).
#[laravel::test(app = app_named_like_php)]
async fn an_unclosed_preview_bracket_is_another_variable_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let ada = &world.users["ada"];
    let preview_of = |response: TestResponse| response.assert_inertia().page().props["preview"].clone();

    let plain = preview_of(app.get("/inbox?preview=ENG-1").acting_as(ada).await);
    assert_ne!(plain, Value::Null);
    for query in [
        "preview=ENG-1&preview[=x",
        "preview=ENG-1&preview[a=x",
        "preview[=x&preview=ENG-1",
    ] {
        let preview = preview_of(app.get(format!("/inbox?{query}")).acting_as(ada).await);
        assert_eq!(preview, plain, "GET /inbox?{query}");
    }
    for query in ["preview=ENG-1&preview[]=x", "preview=ENG-1&preview[a]=x"] {
        let preview = preview_of(app.get(format!("/inbox?{query}")).acting_as(ada).await);
        assert_eq!(preview, Value::Null, "GET /inbox?{query}");
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn every_inbox_case_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let cases = fixture("inbox-cases.json");
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), 20);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let who = &world.users[case["as"].as_str().unwrap()];
        let response = app.get(case["uri"].as_str().unwrap()).acting_as(who).await;
        response.assert_ok();
        let with_feed = case["page"]["props"].get("feed").is_some();
        assert_same(&page_document(&response, with_feed), &case["page"], name);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn every_raw_plan_case_matches_the_php_contract(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let cases = fixture("plans-raw.json");
    for case in cases.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let mut uri = case["uri"].as_str().unwrap().to_owned();
        for (key, plan) in &world.plans {
            uri = uri.replace(&format!("@plan.{key}"), &plan.id.to_string());
        }
        let who = &world.users[case["as"].as_str().unwrap()];
        let response = app.get(&uri).acting_as(who).await;
        assert_eq!(
            u64::from(response.status().as_u16()),
            case["status"].as_u64().unwrap(),
            "{name}: status"
        );
        if let Some(headers) = case.get("headers") {
            for (header, expected) in headers.as_object().unwrap() {
                assert_eq!(response.header(header), expected.as_str(), "{name}: {header}");
            }
            assert_eq!(response.text(), case["body"].as_str().unwrap(), "{name}: body");
            // Ruling D9: the one header PHP does not send.
            assert_eq!(
                response.header("content-security-policy"),
                Some("sandbox allow-scripts allow-popups"),
                "{name}: sandbox"
            );
        } else {
            assert!(response.header("content-security-policy").is_none() || response.status().as_u16() == 404);
            assert!(
                !response.text().contains("secret of workspace B"),
                "{name}: leaked a body"
            );
        }
    }
    Ok(())
}

// ---- PHP's InboxControllerTest ----

#[laravel::test]
async fn a_guest_is_sent_to_login(app: Application) -> laravel::Result<()> {
    app.get("/inbox").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn the_inbox_page_renders_for_a_member(app: Application) -> laravel::Result<()> {
    let user = support::user_in_workspace().await?;
    let response = app.get("/inbox").acting_as(&user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    assert_eq!(page.page().component, "inbox/Index");
    assert_eq!(page.page().props["feed"], json!([]));
    assert_eq!(
        page.page().props["counts"],
        json!({ "total": 0, "assigned": 0, "comments": 0 })
    );
    assert_eq!(page.page().props["preview"], Value::Null);
    Ok(())
}

#[laravel::test]
async fn an_assigned_issue_is_an_assigned_entry(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let response = app.get("/inbox").acting_as(&a.user).await;
    let feed = response.assert_inertia().page().props["feed"].clone();
    let kinds: Vec<_> = feed
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    // The newest first: ENG-3 and ENG-2 are hers but unassigned, ENG-1 is assigned to her.
    assert_eq!(kinds, ["created", "created", "assigned"]);
    assert_eq!(feed[0]["issue"]["identifier"], "ENG-3");
    Ok(())
}

#[laravel::test]
async fn an_issue_created_for_someone_else_is_a_created_entry(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let other = User::factory().create().await?;
    join(&a.workspace, &other, "member").await?;
    Issue::factory()
        .in_team(&a.team, a.state("Backlog"), &a.user)
        .create()
        .number(9)
        .title("mine but theirs")
        .assignee_user_id(other.id)
        .await?;
    app.travel_to("2026-01-16T09:00:00Z".parse::<Timestamp>().unwrap());
    let mut issue = a.issues[2].clone();
    update!(issue { title: "touched" }).await?;
    let response = app.get("/inbox").acting_as(&a.user).await;
    let feed = response.assert_inertia().page().props["feed"].clone();
    assert_eq!(feed[0]["kind"], "created");
    let created = feed
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["issue"]["title"] == "mine but theirs")
        .unwrap();
    assert_eq!(created["actor"]["email"], other.email);
    Ok(())
}

#[laravel::test]
async fn a_comment_by_another_user_is_a_commented_entry_with_a_snippet(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let other = User::factory().create().await?;
    join(&a.workspace, &other, "member").await?;
    create!(Comment::factory() { issue_id: a.issues[0].id, user_id: other.id, body: "hello there" }).await?;
    let response = app.get("/inbox").acting_as(&a.user).await;
    let feed = response.assert_inertia().page().props["feed"].clone();
    let commented = feed
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "commented")
        .unwrap();
    assert_eq!(commented["snippet"], "hello there");
    Ok(())
}

// ---- PHP's PlanRawControllerTest ----

#[laravel::test]
async fn a_member_reads_the_raw_plan(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let plan = create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE, planable_id: a.issues[0].id, format: "html", content: "<h1>hi</h1>",
    })
    .await?;
    let response = app.get(format!("/plans/{}/raw", plan.id)).acting_as(&a.user).await;
    response.assert_ok();
    assert_eq!(response.text(), "<h1>hi</h1>");
    Ok(())
}

/// PHP answers 403 to a user outside the workspace (its `planable` resolved first); the port
/// answers 404, as for an id that does not exist, because the door never reads the plan.
#[laravel::test]
async fn a_non_member_gets_the_answer_of_a_plan_that_does_not_exist(app: Application) -> laravel::Result<()> {
    let (a, _b) = php_dump_dataset(&app).await?;
    let plan = create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE, planable_id: a.issues[0].id, format: "html", content: "<h1>secret</h1>",
    })
    .await?;
    let outsider = support::user_in_workspace().await?;
    let real = app.get(format!("/plans/{}/raw", plan.id)).acting_as(&outsider).await;
    let missing = app.get("/plans/999999999/raw").acting_as(&outsider).await;
    assert_eq!(real.status(), missing.status());
    assert_eq!(real.status().as_u16(), 404);
    assert_eq!(real.header("content-type"), missing.header("content-type"));
    Ok(())
}

// ---- strip_tags and the snippet ----

#[test]
fn strip_tags_follows_php_on_the_subset_the_inbox_uses() {
    for (input, expected) in [
        ("plain", "plain"),
        ("<p>a</p>", "a"),
        ("a <b>b</b> c", "a b c"),
        (r#"<a href="x>y">link</a>"#, "link"),
        ("<a title='>'>x</a>", "x"),
        ("x < y", "x < y"),
        ("3 > 2", "3 > 2"),
        ("love <3 you", "love "),
        ("open <b and more", "open "),
        ("a<!-- hidden -->b", "ab"),
        ("a<!DOCTYPE html>b", "ab"),
        ("a<?php echo 1 ?>b", "ab"),
        ("<script>x()</script>", "x()"),
        ("Tom &amp; Jerry", "Tom &amp; Jerry"),
        ("é <i>ñ</i>", "é ñ"),
        ("a <", "a <"),
    ] {
        assert_eq!(strip_tags(input), expected, "{input:?}");
    }
}

#[test]
fn the_snippet_collapses_whitespace_and_cuts_at_160_characters() {
    assert_eq!(snippet("  <p>Hello \n\t  world</p> "), "Hello world");
    assert_eq!(snippet("<br>"), "");
    let long = format!("{} {}", "a".repeat(159), "b".repeat(20));
    assert_eq!(
        snippet(&long),
        format!("{}…", "a".repeat(159)),
        "the cut lands on the space, which rtrim drops"
    );
    assert_eq!(snippet(&"ñ".repeat(160)), "ñ".repeat(160));
    assert_eq!(snippet(&"ñ".repeat(161)), format!("{}…", "ñ".repeat(160)));
}

// ---- the detail page's plan link ----

/// The URL the issue page gives for the current plan (`{APP_URL}/plans/{id}/raw`) is answered by the raw route.
#[laravel::test]
async fn the_plan_url_of_the_issue_page_is_served_by_the_raw_route(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE,
        planable_id: a.issues[0].id,
        format: "html",
        content: "<p>the plan</p>",
        is_current: true,
    })
    .await?;
    let page = app.get("/issues/AAA-1").acting_as(&a.user).await;
    page.assert_ok();
    let url = page.assert_inertia().page().props["issue"]["latest_plan"]["url"]
        .as_str()
        .expect("the page names the plan's URL")
        .to_owned();
    let path = url::Url::parse(&url).expect("an absolute URL").path().to_owned();

    let raw = app.get(&path).acting_as(&a.user).await;
    raw.assert_ok();
    assert_eq!(raw.text(), "<p>the plan</p>");
    assert_eq!(raw.header("content-type"), Some("text/html; charset=UTF-8"));
    Ok(())
}
