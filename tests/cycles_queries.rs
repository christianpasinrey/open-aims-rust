//! `GET /cycles` and `GET /cycles/{number}` run a fixed number of queries: adding cycles, issues,
//! assignees, labels, projects, teams or resources adds none (each model is read once with its ids
//! batched and matched in memory).
//!
//! Its own test binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::issues::models::Issue;
use app::modules::media::models::{CYCLE_RESOURCE_MEDIA, Media};
use app::modules::projects::models::Project;
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);

/// Adds `rows` of everything the pages list: a current cycle each (the index builds a burndown for
/// it), and in the first cycle `rows` issues, each with its own assignee, label, project, team,
/// state and resource.
async fn grow(a: &WsFixture, first_cycle: &Cycle, start: usize, rows: usize) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    for n in start..start + rows {
        let cycle = create!(Cycle::factory() {
            team: &a.team,
            number: 1000 + u32::try_from(n).unwrap(),
            starts_at: now - 48.hours(),
            ends_at: now + 48.hours(),
        })
        .await?;
        let member = create!(User::factory() {}).await?;
        join(&a.workspace, &member, "member").await?;
        let label = create!(Label::factory() { team: &a.team, name: format!("label {n}") }).await?;
        let project = create!(Project::factory() { workspace: &a.workspace }).await?;
        let team = create!(Team::factory() { workspace: &a.workspace, key: format!("T{n}") }).await?;
        let state = create!(WorkflowState::factory() { team: &team, name: "Done", kind: "completed" }).await?;
        for (own_team, own_state, number, cycle_id) in [
            (&a.team, &a.states[4], 100 + n as u64, first_cycle.id),
            (&team, &state, 1, first_cycle.id),
            (&a.team, &a.states[3], 500 + n as u64, cycle.id),
        ] {
            let issue = Issue::factory()
                .in_team(own_team, own_state, &a.user)
                .create()
                .number(number)
                .cycle_id(cycle_id)
                .assignee_user_id(member.id)
                .project_id(project.id)
                .priority(u8::try_from(n % 5).unwrap())
                .await?;
            create!(IssueLabel::factory() { issue_id: issue.id, label_id: label.id }).await?;
        }
        let file = create!(CycleResource::factory() {
            cycle_id: first_cycle.id,
            kind: "file",
            url: Option::<String>::None,
            created_by_user_id: member.id,
        })
        .await?;
        create!(Media::factory() { model_type: CYCLE_RESOURCE_MEDIA, model_id: file.id }).await?;
    }
    Ok(())
}

async fn queries_of(app: &Application, user: &User, uri: &str) -> usize {
    QUERIES.store(0, Ordering::SeqCst);
    app.get(uri).acting_as(user).await.assert_ok();
    QUERIES.swap(0, Ordering::SeqCst)
}

#[laravel::test]
async fn the_number_of_queries_does_not_grow_with_the_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let now = laravel::now().timestamp();
    let first = create!(Cycle::factory() {
        team: &a.team,
        number: 1_u32,
        starts_at: now - 48.hours(),
        ends_at: now + 48.hours(),
    })
    .await?;

    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });

    grow(&a, &first, 0, 1).await?;
    let index_one = queries_of(&app, &a.user, "/cycles?team=AAA").await;
    let show_one = queries_of(&app, &a.user, "/cycles/1?team=AAA").await;
    grow(&a, &first, 1, 20).await?;
    let index_many = queries_of(&app, &a.user, "/cycles?team=AAA").await;
    let show_many = queries_of(&app, &a.user, "/cycles/1?team=AAA").await;

    assert_eq!(index_one, index_many, "the index's queries depend on the rows");
    assert_eq!(show_one, show_many, "the show page's queries depend on the rows");
    eprintln!("GET /cycles: {index_one} queries; GET /cycles/1: {show_one} queries");
    assert_eq!(index_one, INDEX_QUERIES, "the index runs {index_one} queries");
    assert_eq!(show_one, SHOW_QUERIES, "the show page runs {show_one} queries");
    Ok(())
}

const INDEX_QUERIES: usize = 13;
const SHOW_QUERIES: usize = 22;
