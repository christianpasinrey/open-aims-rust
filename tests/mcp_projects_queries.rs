//! `projects-list` and `projects-get` run a fixed number of queries: more projects, milestones,
//! issues, members, teams, leads or plans add none (every related model is read once, with its ids
//! batched, and matched in memory).
//!
//! Its own test binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMember, ProjectMilestone, ProjectTeam};
use app::modules::teams::models::Team;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, payload};
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);

/// An issue of `project` (and `milestone`) in the fixture's state number `state` (2 Todo, 4 Done).
async fn issue_in(
    a: &WsFixture,
    project: &Project,
    milestone: Option<&ProjectMilestone>,
    number: u64,
    state: usize,
) -> laravel::Result<()> {
    let mut draft = Issue::factory()
        .in_team(&a.team, &a.states[state], &a.user)
        .create()
        .number(number)
        .project_id(project.id);
    if let Some(milestone) = milestone {
        draft = draft.project_milestone_id(milestone.id);
    }
    draft.await?;
    Ok(())
}

/// Adds `rows` projects to `a`, each with its own lead, member, team, plan, milestones and issues.
async fn grow(a: &WsFixture, start: usize, rows: usize) -> laravel::Result<()> {
    let ws = a.door().await?;
    for n in start..start + rows {
        let person = create!(User::factory() {}).await?;
        join(&a.workspace, &person, "member").await?;
        let team =
            create!(Team::factory() { workspace: &a.workspace, name: format!("T{n}"), key: format!("T{n}") }).await?;
        let project = create!(Project::factory() {
            workspace: &a.workspace, name: format!("Project {n:03}"), slug: format!("project-{n:03}"),
            lead_user_id: person.id, creator_user_id: a.user.id,
        })
        .await?;
        ws.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[team.id, a.team.id])
            .await?;
        create!(ProjectMember::factory() { project_id: project.id, user_id: person.id }).await?;
        create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: project.id }).await?;
        for m in 0..2 {
            let milestone =
                create!(ProjectMilestone::factory() { project: &project, name: format!("M{n}-{m}"), sort_order: m as u32 })
                    .await?;
            // Four workflow states in all: the breakdown reads each state once however many there are.
            let states = if m == 0 { [(1, 2), (2, 4)] } else { [(1, 3), (2, 5)] };
            for (number, state) in states {
                issue_in(
                    a,
                    &project,
                    Some(&milestone),
                    1000 + (n * 10 + m) as u64 * 10 + number,
                    state,
                )
                .await?;
            }
        }
        let initiative = Initiative::factory()
            .create()
            .workspace_id(a.workspace.id)
            .name(format!("I{n}"))
            .slug(format!("i-{n}"))
            .await?;
        create!(InitiativeProject::factory() { initiative_id: initiative.id, project_id: project.id }).await?;
    }
    Ok(())
}

async fn queries_of(app: &Application, user: &User, tool: &str, arguments: Value) -> (usize, Value) {
    QUERIES.store(0, Ordering::SeqCst);
    let answer = call_tool(app, user, tool, arguments).await;
    (QUERIES.swap(0, Ordering::SeqCst), payload(&answer))
}

#[laravel::test]
async fn the_number_of_queries_does_not_grow_with_the_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });

    grow(&a, 0, 1).await?;
    let (list_one, listed_one) = queries_of(&app, &a.user, "projects-list", json!({})).await;
    let (get_one, got_one) = queries_of(&app, &a.user, "projects-get", json!({ "slug": "project-000" })).await;
    grow(&a, 1, 20).await?;
    let (list_many, listed_many) = queries_of(&app, &a.user, "projects-list", json!({})).await;
    let (get_many, got_many) = queries_of(&app, &a.user, "projects-get", json!({ "slug": "project-020" })).await;

    assert_eq!(
        (listed_one["count"].clone(), listed_many["count"].clone()),
        (json!(1), json!(21))
    );
    assert_eq!(listed_many["projects"][20]["teams"].as_array().unwrap().len(), 2);
    assert_eq!(listed_many["projects"][20]["total_issues"], 4);
    assert_eq!(got_one["milestones"].as_array().unwrap().len(), 2);
    assert_eq!(got_many["milestones"].as_array().unwrap().len(), 2);
    assert_eq!(got_many["members"].as_array().unwrap().len(), 1);
    assert_eq!(got_many["initiative"]["slug"], "i-20");

    // Grow the project itself: more milestones, issues and members add no query either.
    let project = Project::query()
        .filter(Project::slug.eq("project-020"))
        .first()
        .await?
        .unwrap();
    for m in 2..22 {
        let milestone =
            create!(ProjectMilestone::factory() { project: &project, name: format!("More {m}"), sort_order: m as u32 })
                .await?;
        issue_in(&a, &project, Some(&milestone), 5000 + m as u64, 2 + m % 4).await?;
        let person = create!(User::factory() {}).await?;
        join(&a.workspace, &person, "member").await?;
        create!(ProjectMember::factory() { project_id: project.id, user_id: person.id }).await?;
    }
    let (get_big, got_big) = queries_of(&app, &a.user, "projects-get", json!({ "slug": "project-020" })).await;
    assert_eq!(got_big["milestones"].as_array().unwrap().len(), 22);
    assert_eq!(got_big["members"].as_array().unwrap().len(), 21);

    // The documented numbers (shared middleware and the note of when the user was seen included): a change that adds a fixed query shows here.
    assert_eq!((list_one, get_one), (11, 19), "the documented query counts");
    assert_eq!(list_one, list_many, "projects-list: the queries depend on the rows");
    assert_eq!(get_one, get_many, "projects-get: the queries depend on the projects");
    assert_eq!(
        get_one, get_big,
        "projects-get: the queries depend on the project's rows"
    );
    eprintln!("queries: projects-list {list_one}, projects-get {get_one}");
    Ok(())
}
