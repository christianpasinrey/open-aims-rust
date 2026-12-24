//! Offers and their packages for the team, the development plan and what it blocks, from HaTRuM's
//! fork (`OfferManagementTest`, `DevelopmentPlanTest`, `McpPackageGateTest`, `StoriesTest`).

mod support;

use app::models::User;
use app::modules::clients::models::Client;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::Issue;
use app::modules::offers::mails::OfferSentMail;
use app::modules::offers::models::{ACCEPTED, DRAFT, Offer, OfferPackage, OfferPackageIssue, REJECTED, SENT};
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::offers_world::{
    CANCELED, DONE, IN_PROGRESS, OffersWorld, TODO, needs, offer_for, offers_world, package, put_in,
};
use support::{join, mcp};

const BLOCKED: &str = "Blocked task: its package depends on “Exportaciones”, which is not finished yet.";

fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

async fn decide(package: &OfferPackage, status: &str) -> laravel::Result<()> {
    update!(Offer::query().filter(Offer::id.eq(package.offer_id)) { status: SENT }).await?;
    update!(OfferPackage::query().filter(OfferPackage::id.eq(package.id)) { status: status }).await?;
    Ok(())
}

async fn attached(package: &OfferPackage) -> laravel::Result<Vec<u64>> {
    OfferPackageIssue::query()
        .filter(OfferPackageIssue::offer_package_id.eq(package.id))
        .order_by(OfferPackageIssue::id)
        .pluck(OfferPackageIssue::issue_id)
        .await
}

async fn move_to(o: &OffersWorld, issue: &Issue, state: usize) -> laravel::Result<()> {
    let state = o.w.a.states[state].id;
    update!(Issue::query().filter(Issue::id.eq(issue.id)) { workflow_state_id: state }).await?;
    Ok(())
}

async fn sprint(o: &OffersWorld, number: u32, starts_in: i64) -> laravel::Result<Cycle> {
    let start: Timestamp = laravel::now().checked_add(starts_in.days())?.into();
    let end: Timestamp = laravel::now().checked_add((starts_in + 6).days())?.into();
    create!(Cycle {
        team_id: o.w.a.team.id,
        name: format!("Sprint {number}"),
        number: number,
        starts_at: start,
        ends_at: end,
    })
    .await
}

fn uri(o: &OffersWorld, rest: &str) -> String {
    format!("/offers/{}{rest}", o.offer.id)
}

fn of_package(o: &OffersWorld, package: &OfferPackage, rest: &str) -> String {
    uri(o, &format!("/packages/{}{rest}", package.id))
}

#[laravel::test]
async fn creates_a_draft_with_the_next_number_of_the_year(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let year = laravel::now().date().year();
    offer_for(&o.w, &o.w.client, &format!("{year}-009")).await?;

    app.post("/offers")
        .acting_as(&o.w.a.user)
        .json(json!({
            "client_id": o.w.client.id, "title": "Fase 2", "vat_rate": 10, "valid_until": "2027-01-31",
        }))
        .await
        .assert_redirect();

    let offer = Offer::query().filter(Offer::title.eq("Fase 2")).first_or_fail().await?;
    assert_eq!(offer.number, format!("{year}-010"));
    assert_eq!((offer.status.as_str(), offer.vat_rate), (DRAFT, 10));
    assert_eq!(
        offer.valid_until.map(|day| day.to_string()).as_deref(),
        Some("2027-01-31")
    );
    assert_eq!(offer.created_by_user_id, Some(o.w.a.user.id));
    Ok(())
}

#[laravel::test]
async fn refuses_a_client_of_another_workspace_and_a_project_of_another_client(
    app: Application,
) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let foreign = create!(Client::factory() { workspace_id: o.w.b.workspace.id }).await?;
    let post = async |body: Value| app.post("/offers").acting_as(&o.w.a.user).json(body).await;

    post(json!({ "client_id": foreign.id, "title": "Hack" }))
        .await
        .assert_invalid(&["client_id"]);
    post(json!({ "client_id": o.w.client.id, "project_id": o.w.other_project.id, "title": "Hack" }))
        .await
        .assert_invalid(&["project_id"]);
    post(json!({ "client_id": o.w.client.id }))
        .await
        .assert_invalid(&["title"]);
    assert_eq!(Offer::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn another_workspaces_offer_does_not_exist(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let stranger = &o.w.b.user;

    app.get(uri(&o, "")).acting_as(stranger).await.assert_not_found();
    app.post(uri(&o, "/send")).acting_as(stranger).await.assert_not_found();
    app.delete(of_package(&o, &o.exports, ""))
        .acting_as(stranger)
        .await
        .assert_not_found();
    let page = props(&app.get("/offers").acting_as(stranger).await);
    assert_eq!(page["offers"], json!([]));

    // A package is reached only through its own offer.
    let other = offer_for(&o.w, &o.w.client, "2026-002").await?;
    app.delete(format!("/offers/{}/packages/{}", other.id, o.exports.id))
        .acting_as(&o.w.a.user)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn shows_the_offer_with_its_packages_totals_and_dependencies(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;

    let page = props(&app.get(uri(&o, "")).acting_as(&o.w.a.user).await);

    let packages = &page["offer"]["packages"];
    assert_eq!(packages.as_array().unwrap().len(), 2);
    assert_eq!(packages[0]["title"], "Exportaciones");
    assert_eq!(packages[1]["depends_on"], json!([o.exports.id]));
    assert_eq!(
        page["offer"]["totals"],
        json!({ "subtotal_cents": 170_000, "vat_cents": 35_700, "total_cents": 205_700 })
    );
    // One of its story's tasks, not the whole story: it can still be included.
    let story = &packages[1]["stories"][0];
    assert_eq!(story["title"], "Reservas online");
    assert_eq!((&story["whole"], &story["of"]), (&json!(false), &json!(1)));
    assert_eq!(story["can_include"], json!(true));
    assert_eq!(story["tasks"][0]["identifier"], "AAA-201");
    assert_eq!(packages[0]["tasks"][0]["identifier"], "AAA-100");
    // Everything of the client is in a package, or holds something that is.
    let taken: Vec<_> = page["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["identifier"].as_str().unwrap(), row["taken"].as_bool().unwrap()))
        .collect();
    assert_eq!(taken, [("AAA-100", true), ("AAA-200", true), ("AAA-201", true)]);
    Ok(())
}

#[laravel::test]
async fn lists_the_offers_with_what_was_decided(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    decide(&o.exports, ACCEPTED).await?;

    let page = props(&app.get("/offers").acting_as(&o.w.a.user).await);

    let row = &page["offers"][0];
    assert_eq!(row["client"], "Clínica Ejemplo SL");
    assert_eq!(row["counts"], json!({ "pending": 1, "accepted": 1, "rejected": 0 }));
    assert_eq!(
        (&row["subtotal_cents"], &row["accepted_cents"]),
        (&json!(170_000), &json!(50_000))
    );
    assert_eq!(page["clients"][0]["name"], "Ana Pérez");
    Ok(())
}

#[laravel::test]
async fn edits_the_packages_of_a_draft(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let user = &o.w.a.user;

    app.post(uri(&o, "/packages"))
        .acting_as(user)
        .json(json!({ "title": "Informes", "price": "1.350,50", "lead_time_days": 5 }))
        .await
        .assert_redirect();
    let added = OfferPackage::query()
        .filter(OfferPackage::title.eq("Informes"))
        .first_or_fail()
        .await?;
    assert_eq!(
        (added.price_cents, added.lead_time_days, added.position),
        (135_050, Some(5), 3)
    );

    app.patch(of_package(&o, &added, ""))
        .acting_as(user)
        .json(json!({ "title": "Informes", "price": "99", "lead_time_days": null }))
        .await
        .assert_redirect();
    let edited = OfferPackage::find_or_fail(added.id).await?;
    assert_eq!((edited.price_cents, edited.lead_time_days), (9_900, None));

    app.post(uri(&o, "/packages"))
        .acting_as(user)
        .json(json!({ "title": "Informes", "price": "mucho" }))
        .await
        .assert_invalid(&["price"]);

    app.delete(of_package(&o, &o.exports, ""))
        .acting_as(user)
        .await
        .assert_redirect();
    assert!(OfferPackage::find(o.exports.id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn a_guest_of_the_workspace_only_looks(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let guest = User::factory().create().await?;
    join(&o.w.a.workspace, &guest, "guest").await?;

    let page = props(&app.get(uri(&o, "")).acting_as(&guest).await);
    assert_eq!(page["can_manage"], json!(false));
    for (method, path) in [
        ("POST", "/offers".to_owned()),
        ("PATCH", uri(&o, "")),
        ("POST", uri(&o, "/send")),
        ("POST", uri(&o, "/packages")),
        ("PATCH", of_package(&o, &o.exports, "")),
        ("DELETE", of_package(&o, &o.exports, "")),
        ("PUT", of_package(&o, &o.exports, "/issues")),
        ("PUT", of_package(&o, &o.exports, "/dependencies")),
        ("POST", of_package(&o, &o.exports, "/sprint")),
        ("PUT", "/plan/order".to_owned()),
    ] {
        let answer = app
            .request(method.parse().unwrap(), &path)
            .acting_as(&guest)
            .json(json!({ "title": "X", "price": "1", "package_ids": [], "issue_ids": [] }))
            .await;
        assert_eq!(answer.status().as_u16(), 403, "{method} {path}");
    }
    Ok(())
}

#[laravel::test]
async fn takes_only_the_clients_issues_each_in_one_live_package(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let put = async |issues: Vec<u64>| {
        app.put(of_package(&o, &o.exports, "/issues"))
            .acting_as(&o.w.a.user)
            .json(json!({ "issue_ids": issues }))
            .await
    };
    let loose = o.loose().id;

    put(vec![o.internal.id]).await.assert_invalid(&["issue_ids"]);
    put(vec![loose, o.task.id]).await.assert_invalid(&["issue_ids"]);
    // Its story holds the other package's task.
    put(vec![loose, o.story.id]).await.assert_invalid(&["issue_ids"]);
    assert_eq!(attached(&o.exports).await?, [loose]);

    update!(OfferPackage::query().filter(OfferPackage::id.eq(o.bookings.id)) { status: REJECTED }).await?;
    // With the story in, its task goes without saying.
    put(vec![loose, o.task.id, o.story.id]).await.assert_redirect();
    assert_eq!(attached(&o.exports).await?, [loose, o.story.id]);
    Ok(())
}

#[laravel::test]
async fn adds_the_clients_issues_of_a_sprint_in_one_go(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let cycle = sprint(&o, 3, 0).await?;
    let free = o.issue(202, "Recordatorios", &o.w.project, None).await?;
    let ids = vec![free.id, o.loose().id, o.internal.id];
    update!(Issue::query().filter(Issue::id.is_in(ids)) { cycle_id: cycle.id }).await?;
    let empty = package(&o.offer, "Sprint 3", 300_000, 3).await?;

    app.post(of_package(&o, &empty, "/sprint"))
        .acting_as(&o.w.a.user)
        .json(json!({ "cycle_id": cycle.id }))
        .await
        .assert_redirect();

    // The loose one is in another package and the internal one is not the client's.
    assert_eq!(attached(&empty).await?, [free.id]);
    Ok(())
}

#[laravel::test]
async fn dependencies_stay_inside_the_client_and_close_no_loop(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let put = async |package: &OfferPackage, on: u64| {
        app.put(of_package(&o, package, "/dependencies"))
            .acting_as(&o.w.a.user)
            .json(json!({ "package_ids": [on] }))
            .await
    };

    put(&o.exports, o.bookings.id).await.assert_invalid(&["package_ids"]);
    put(&o.exports, o.exports.id).await.assert_invalid(&["package_ids"]);
    let anas = offer_for(&o.w, &o.w.other_client, "2026-050").await?;
    let foreign = package(&anas, "De Ana", 1, 1).await?;
    put(&o.exports, foreign.id).await.assert_invalid(&["package_ids"]);

    // A longer way round: bookings → exports → base → bookings.
    let earlier = offer_for(&o.w, &o.w.client, "2025-009").await?;
    let base = package(&earlier, "Base", 1, 1).await?;
    put(&o.exports, base.id).await.assert_redirect();
    app.put(format!("/offers/{}/packages/{}/dependencies", earlier.id, base.id))
        .acting_as(&o.w.a.user)
        .json(json!({ "package_ids": [o.bookings.id] }))
        .await
        .assert_invalid(&["package_ids"]);
    Ok(())
}

#[laravel::test]
async fn sending_freezes_the_offer_and_mails_the_contacts(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let mail = mail::fake();
    let send = async || app.post(uri(&o, "/send")).acting_as(&o.w.a.user).await;

    send().await.assert_redirect();

    let offer = Offer::find_or_fail(o.offer.id).await?;
    assert_eq!(offer.status, SENT);
    assert!(offer.sent_at.is_some());
    let frozen = OfferPackage::find_or_fail(o.bookings.id).await?.frozen();
    assert_eq!((frozen.price_cents, frozen.vat_rate), (120_000, 21));
    assert_eq!(frozen.depends_on, [o.exports.id]);
    assert_eq!(frozen.stories[0].title, "Reservas online");
    assert_eq!(frozen.stories[0].tasks[0].title, "Formulario de cita");
    let sent = mail.queued::<OfferSentMail>();
    assert_eq!(sent.len(), 1);

    // From here it cannot change.
    let user = &o.w.a.user;
    assert_eq!(send().await.status().as_u16(), 409);
    for (method, path) in [
        ("PATCH", uri(&o, "")),
        ("POST", uri(&o, "/packages")),
        ("PATCH", of_package(&o, &o.exports, "")),
        ("DELETE", of_package(&o, &o.exports, "")),
        ("PUT", of_package(&o, &o.exports, "/issues")),
        ("PUT", of_package(&o, &o.exports, "/dependencies")),
    ] {
        let answer = app
            .request(method.parse().unwrap(), &path)
            .acting_as(user)
            .json(json!({ "title": "Más barato", "price": "1", "vat_rate": 0, "issue_ids": [], "package_ids": [] }))
            .await;
        assert_eq!(answer.status().as_u16(), 409, "{method} {path}");
    }
    assert_eq!(attached(&o.exports).await?, [o.loose().id]);
    Ok(())
}

#[laravel::test]
async fn an_offer_that_is_not_ready_is_not_sent(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let mail = mail::fake();
    let send = async || app.post(uri(&o, "/send")).acting_as(&o.w.a.user).await;

    // It needs a package the client cannot see yet.
    let other = offer_for(&o.w, &o.w.client, "2026-009").await?;
    let base = package(&other, "Base en borrador", 1, 1).await?;
    needs(&o.exports, &base).await?;
    send().await.assert_invalid(&["offer"]);

    update!(Offer::query().filter(Offer::id.eq(other.id)) { status: SENT }).await?;
    let empty = package(&o.offer, "Vacío", 100, 3).await?;
    send().await.assert_invalid(&["offer"]);
    assert_eq!(Offer::find_or_fail(o.offer.id).await?.status, DRAFT);
    assert!(mail.queued::<OfferSentMail>().is_empty());

    empty.delete().await?;
    // Nobody to tell: sent all the same.
    let disabled_at = laravel::now().timestamp();
    update!(User::query().filter(User::id.eq(o.w.contact.id)) { disabled_at: disabled_at }).await?;
    send().await.assert_redirect();
    assert_eq!(Offer::find_or_fail(o.offer.id).await?.status, SENT);
    assert!(mail.queued::<OfferSentMail>().is_empty());
    Ok(())
}

#[laravel::test]
async fn the_plan_puts_what_a_package_needs_before_the_teams_order(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let user = &o.w.a.user;
    let plan = async || props(&app.get("/plan").acting_as(user).await);
    assert_eq!(plan().await["packages"], json!([]));

    decide(&o.bookings, ACCEPTED).await?;
    let page = plan().await;
    assert_eq!(page["packages"].as_array().unwrap().len(), 1);
    assert_eq!(page["packages"][0]["status"], "blocked");
    assert_eq!(page["packages"][0]["blocked_by"][0]["status"], "pending");
    assert_eq!(page["summary"]["pending"], 1);

    decide(&o.exports, ACCEPTED).await?;
    app.put("/plan/order")
        .acting_as(user)
        .json(json!({ "package_ids": [o.bookings.id, o.exports.id] }))
        .await
        .assert_redirect();
    let page = plan().await;
    let rows: Vec<_> = page["packages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["title"].as_str().unwrap(), row["status"].as_str().unwrap()))
        .collect();
    assert_eq!(rows, [("Exportaciones", "ready"), ("Citas online", "blocked")]);
    assert_eq!(page["packages"][1]["dev_priority"], 1);

    // A cancelled task no longer holds anything back.
    move_to(&o, o.loose(), CANCELED).await?;
    assert_eq!(plan().await["packages"][0]["status"], "done");
    move_to(&o, o.loose(), DONE).await?;
    let page = plan().await;
    assert_eq!(page["packages"][0]["status"], "done");
    assert_eq!(page["packages"][1]["status"], "in_progress");
    assert_eq!(page["packages"][1]["blocked_by"], json!([]));
    Ok(())
}

#[laravel::test]
async fn a_task_of_a_blocked_package_enters_no_sprint_and_does_not_start(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let cycle = sprint(&o, 7, 0).await?;
    let patch = async |issue: &str, body: Value| {
        app.patch(format!("/issues/{issue}"))
            .acting_as(&o.w.a.user)
            .json(body)
            .await
    };
    let start = json!({ "workflow_state_id": o.w.a.states[IN_PROGRESS].id });
    move_to(&o, &o.task, TODO).await?;

    // Nothing is accepted yet, so nothing is blocked.
    patch("AAA-201", json!({ "cycle_id": cycle.id }))
        .await
        .assert_redirect();
    patch("AAA-201", json!({ "cycle_id": null })).await.assert_redirect();

    decide(&o.exports, ACCEPTED).await?;
    decide(&o.bookings, ACCEPTED).await?;
    patch("AAA-201", json!({ "cycle_id": cycle.id }))
        .await
        .assert_invalid(&["cycle_id"]);
    patch("AAA-201", start.clone())
        .await
        .assert_invalid(&["workflow_state_id"]);
    // Other edits, the package it waits for and issues in no package go on.
    patch("AAA-201", json!({ "title": "Otro título" }))
        .await
        .assert_redirect();
    patch("AAA-100", json!({ "cycle_id": cycle.id }))
        .await
        .assert_redirect();
    patch("AAA-301", start.clone()).await.assert_redirect();

    for (tool, arguments) in [
        ("issues-start", json!({ "identifier": "AAA-201" })),
        (
            "issues-transition",
            json!({ "identifier": "AAA-201", "to": "In Progress" }),
        ),
        (
            "issues-update",
            json!({ "identifier": "AAA-201", "cycle_number": 7, "skip_plan": true }),
        ),
    ] {
        let answer = mcp::call(&app, &o.w.a.user, tool, arguments).await;
        assert_eq!(mcp::error_text(&answer["result"]), BLOCKED, "{tool}");
    }
    let task = Issue::find_or_fail(o.task.id).await?;
    assert_eq!((task.cycle_id, task.workflow_state_id), (None, o.w.a.states[TODO].id));

    move_to(&o, o.loose(), DONE).await?;
    patch("AAA-201", start).await.assert_redirect();
    Ok(())
}

#[laravel::test]
async fn a_task_added_to_a_blocked_story_later_is_blocked_too(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    OfferPackageIssue::query()
        .filter(OfferPackageIssue::offer_package_id.eq(o.bookings.id))
        .delete()
        .await?;
    put_in(&o.bookings, &o.story).await?;
    decide(&o.bookings, ACCEPTED).await?;
    o.issue(210, "Cancelar una cita", &o.w.project, Some(&o.story)).await?;

    app.patch("/issues/AAA-210")
        .acting_as(&o.w.a.user)
        .json(json!({ "workflow_state_id": o.w.a.states[IN_PROGRESS].id }))
        .await
        .assert_invalid(&["workflow_state_id"]);
    Ok(())
}

#[laravel::test]
async fn closing_a_sprint_leaves_blocked_work_in_the_backlog(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let now = sprint(&o, 1, 0).await?;
    let next = sprint(&o, 2, 7).await?;
    decide(&o.exports, ACCEPTED).await?;
    decide(&o.bookings, ACCEPTED).await?;
    let ids = vec![o.loose().id, o.task.id];
    update!(Issue::query().filter(Issue::id.is_in(ids)) { cycle_id: now.id }).await?;

    let preview = mcp::call(
        &app,
        &o.w.a.user,
        "cycles-close",
        json!({ "cycle": "1", "carry_to": "next" }),
    )
    .await;
    assert!(
        mcp::error_text(&preview["result"]).contains(
            "Unfinished issues: 1. They would move to “Sprint 2”. Blocked by a dependency of their offer: 1."
        ),
        "{preview}"
    );

    app.post("/cycles/1/close?team=AAA")
        .acting_as(&o.w.a.user)
        .json(json!({ "carry_to": "next" }))
        .await
        .assert_redirect();
    assert_eq!(Issue::find_or_fail(o.loose().id).await?.cycle_id, Some(next.id));
    assert_eq!(Issue::find_or_fail(o.task.id).await?.cycle_id, None);
    Ok(())
}
