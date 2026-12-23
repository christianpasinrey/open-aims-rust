//! Sprint cadence and closing a sprint, from HaTRuM's fork (`SprintPlanningTest`), and what the port
//! adds. The dates alone are unit tests of `cycles::planner`.

mod support;

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::Issue;
use app::modules::teams::models::Team;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::{WsFixture, join, two_workspaces};

const TODO: usize = 2;
const IN_PROGRESS: usize = 3;
const DONE: usize = 4;
const CANCELED: usize = 5;

fn at(day: &str) -> Timestamp {
    format!("{day}T00:00:00Z").parse().unwrap()
}

/// 2026-12-16, a Wednesday: sprint 1 ended on Sunday.
async fn start(app: &Application) -> laravel::Result<(WsFixture, Cycle)> {
    app.travel_to(at("2026-12-16"));
    let (a, _b) = two_workspaces(app).await?;
    let cycle = sprint(&a.team, 1, "2026-11-30", "2026-12-13").await?;
    Ok((a, cycle))
}

async fn sprint(team: &Team, number: u32, from: &str, to: &str) -> laravel::Result<Cycle> {
    create!(Cycle::factory() {
        team: team,
        name: format!("Sprint {number}"),
        number: number,
        starts_at: at(from),
        ends_at: at(to),
    })
    .await
}

async fn issue_in(a: &WsFixture, cycle: &Cycle, state: usize, number: u64) -> laravel::Result<Issue> {
    Issue::factory()
        .in_team(&a.team, &a.states[state], &a.user)
        .create()
        .number(number)
        .cycle_id(cycle.id)
        .await
}

async fn cycle_of(issue: &Issue) -> laravel::Result<Option<u64>> {
    Ok(Issue::query()
        .filter(Issue::id.eq(issue.id))
        .first_or_fail()
        .await?
        .cycle_id)
}

/// The team's cycles as `(number, name, first day, last day, closed)`.
async fn cycles(team: &Team) -> laravel::Result<Vec<(u32, String, String, String, bool)>> {
    let day = |at: &Timestamp| at.strftime("%Y-%m-%d").to_string();
    Ok(Cycle::query()
        .filter(Cycle::team_id.eq(team.id))
        .order_by(Cycle::number)
        .get()
        .await?
        .iter()
        .map(|c| {
            (
                c.number,
                c.name.clone(),
                day(&c.starts_at),
                day(&c.ends_at),
                c.completed_at.is_some(),
            )
        })
        .collect())
}

fn row(number: u32, from: &str, to: &str, closed: bool) -> (u32, String, String, String, bool) {
    (
        number,
        format!("Sprint {number}"),
        from.to_owned(),
        to.to_owned(),
        closed,
    )
}

async fn close(app: &Application, user: &User, uri: &str, body: Value) -> TestResponse {
    app.post(uri)
        .acting_as(user)
        .from("/cycles/1?team=AAA")
        .header("accept", "application/json")
        .json(body)
        .await
}

#[laravel::test]
async fn the_cadence_is_stored_shown_and_kept_in_range(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let patch = |body: Value| {
        app.patch("/teams/AAA")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(body)
    };
    let shown = async || {
        let page = app.get("/teams/AAA/settings").acting_as(&a.user).await;
        let team = page.assert_inertia().page().props["team"].clone();
        json!([team["sprint_length_weeks"], team["sprint_start_weekday"]])
    };
    assert_eq!(shown().await, json!([2, 1]), "two weeks from Monday by default");

    patch(json!({ "sprint_length_weeks": 3, "sprint_start_weekday": 4 }))
        .await
        .assert_redirect();
    assert_eq!(shown().await, json!([3, 4]));

    for (field, value) in [
        ("sprint_length_weeks", json!(0)),
        ("sprint_length_weeks", json!(9)),
        ("sprint_length_weeks", json!(null)),
        ("sprint_start_weekday", json!(0)),
        ("sprint_start_weekday", json!(8)),
        ("sprint_start_weekday", json!("lunes")),
    ] {
        let refused = patch(json!({ field: value })).await;
        assert_eq!(refused.status().as_u16(), 422, "{field}: {value}");
        assert!(refused.json()["errors"][field].is_array(), "{}", refused.text());
    }
    assert_eq!(shown().await, json!([3, 4]), "a refused value writes nothing");
    Ok(())
}

#[laravel::test]
async fn a_sprint_without_dates_follows_the_cadence(app: Application) -> laravel::Result<()> {
    let (a, _) = start(&app).await?;
    let post = |body: Value| {
        app.post("/cycles?team=AAA")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(body)
    };
    post(json!({})).await.assert_redirect_to("/cycles/2?team=AAA");
    post(json!({ "name": "Navidad" }))
        .await
        .assert_redirect_to("/cycles/3?team=AAA");

    let found = cycles(&a.team).await?;
    assert_eq!(found[1], row(2, "2026-12-14", "2026-12-27", false));
    assert_eq!(
        (found[2].1.as_str(), found[2].2.as_str(), found[2].3.as_str()),
        ("Navidad", "2026-12-28", "2027-01-10")
    );

    // An end alone is refused by its own rule: it does not come after a start.
    for given in ["starts_at", "ends_at"] {
        let refused = post(json!({ given: "2027-03-01" })).await;
        assert_eq!(refused.status().as_u16(), 422, "{given} alone");
        assert!(refused.json()["errors"]["ends_at"].is_array(), "{}", refused.text());
    }
    assert_eq!(cycles(&a.team).await?.len(), 3);
    Ok(())
}

#[laravel::test]
async fn closing_carries_what_is_not_finished_to_a_new_sprint(app: Application) -> laravel::Result<()> {
    let (a, cycle) = start(&app).await?;
    let done = issue_in(&a, &cycle, DONE, 10).await?;
    let canceled = issue_in(&a, &cycle, CANCELED, 11).await?;
    let todo = issue_in(&a, &cycle, TODO, 12).await?;
    let started = issue_in(&a, &cycle, IN_PROGRESS, 13).await?;

    let closed = close(&app, &a.user, "/cycles/1/close?team=AAA", json!({ "carry_to": "next" })).await;
    closed.assert_redirect_to("/cycles/1?team=AAA");

    assert_eq!(
        cycles(&a.team).await?,
        [
            row(1, "2026-11-30", "2026-12-13", true),
            row(2, "2026-12-14", "2026-12-27", false)
        ]
    );
    let next = Cycle::query().filter(Cycle::number.eq(2_u32)).first_or_fail().await?;
    assert_eq!(cycle_of(&todo).await?, Some(next.id));
    assert_eq!(cycle_of(&started).await?, Some(next.id));
    assert_eq!(cycle_of(&done).await?, Some(cycle.id), "finished work stays");
    assert_eq!(cycle_of(&canceled).await?, Some(cycle.id));

    let page = app
        .get("/cycles/1?team=AAA")
        .with_cookies_from(&closed)
        .acting_as(&a.user)
        .await;
    assert_eq!(
        page.assert_inertia().page().flash["toast"]["message"],
        "Sprint 1 closed. 2 issues move to Sprint 2."
    );
    Ok(())
}

#[laravel::test]
async fn an_open_sprint_that_follows_is_used_before_creating_one(app: Application) -> laravel::Result<()> {
    let (a, cycle) = start(&app).await?;
    let mut closed = sprint(&a.team, 2, "2026-12-14", "2026-12-20").await?;
    laravel::model::update!(closed {
        completed_at: laravel::now().timestamp()
    })
    .await?;
    let later = sprint(&a.team, 4, "2027-01-04", "2027-01-10").await?;
    let next = sprint(&a.team, 3, "2026-12-21", "2026-12-27").await?;
    let todo = issue_in(&a, &cycle, TODO, 10).await?;

    close(&app, &a.user, "/cycles/1/close?team=AAA", json!({ "carry_to": "next" }))
        .await
        .assert_redirect();
    assert_eq!(cycle_of(&todo).await?, Some(next.id), "not {}", later.id);
    assert_eq!(cycles(&a.team).await?.len(), 4);
    Ok(())
}

#[laravel::test]
async fn closing_can_send_the_rest_to_the_backlog_and_happens_once(app: Application) -> laravel::Result<()> {
    let (a, cycle) = start(&app).await?;
    let todo = issue_in(&a, &cycle, TODO, 10).await?;
    let uri = "/cycles/1/close?team=AAA";

    for body in [json!({}), json!({ "carry_to": "elsewhere" })] {
        assert_eq!(close(&app, &a.user, uri, body).await.status().as_u16(), 422);
    }
    assert_eq!(
        cycle_of(&todo).await?,
        Some(cycle.id),
        "a refused request moves nothing"
    );

    close(&app, &a.user, uri, json!({ "carry_to": "backlog" }))
        .await
        .assert_redirect();
    assert_eq!(cycle_of(&todo).await?, None);
    let after = cycles(&a.team).await?;
    assert_eq!(
        after,
        [row(1, "2026-11-30", "2026-12-13", true)],
        "no sprint is created"
    );

    let again = close(&app, &a.user, uri, json!({ "carry_to": "next" })).await;
    assert_eq!(again.status().as_u16(), 409, "{}", again.text());
    assert_eq!(cycles(&a.team).await?, after);
    Ok(())
}

#[laravel::test]
async fn a_finished_sprint_closes_without_creating_the_next(app: Application) -> laravel::Result<()> {
    let (a, cycle) = start(&app).await?;
    issue_in(&a, &cycle, DONE, 10).await?;
    let member = User::factory().create().await?;
    join(&a.workspace, &member, "member").await?;

    close(&app, &member, "/cycles/1/close?team=AAA", json!({ "carry_to": "next" }))
        .await
        .assert_redirect();
    assert_eq!(cycles(&a.team).await?, [row(1, "2026-11-30", "2026-12-13", true)]);
    Ok(())
}
