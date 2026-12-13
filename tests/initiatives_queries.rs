//! The initiative pages run a fixed number of queries: adding initiatives (the list), or children,
//! members, projects and the issues of those projects (the list and the show page) adds none (D48).
//!
//! Its own test binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::initiatives::models::{Initiative, InitiativeMember, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);

async fn queries_of(app: &Application, user: &User, uri: &str) -> usize {
    QUERIES.store(0, Ordering::SeqCst);
    app.get(uri).acting_as(user).await.assert_ok();
    QUERIES.swap(0, Ordering::SeqCst)
}

/// `rows` more of everything the two pages list: initiatives (children of `hub`, each with an owner,
/// projects with a lead, and issues of every kind), members of `hub`, and projects attached to `hub`.
async fn grow(a: &WsFixture, hub: &Initiative, start: usize, rows: usize) -> laravel::Result<()> {
    for n in start..start + rows {
        let person = create!(User::factory() {}).await?;
        join(&a.workspace, &person, "member").await?;
        create!(InitiativeMember::factory() { initiative_id: hub.id, user_id: person.id, role: "member" }).await?;

        let child = create!(Initiative::factory() {
            workspace_id: a.workspace.id,
            owner_user_id: person.id,
            parent_initiative_id: hub.id,
            state: ["planned", "active", "completed", "canceled"][n % 4],
            sort_order: n as u32,
        })
        .await?;
        for target in [hub, &child] {
            let project = create!(Project::factory() { workspace: &a.workspace, lead_user_id: person.id }).await?;
            create!(InitiativeProject::factory() {
                initiative_id: target.id,
                project_id: project.id,
                sort_order: n as u32,
            })
            .await?;
            for (number, state, archived) in [(1_u64, 4, false), (2, 2, false), (3, 4, true)] {
                let mut draft = Issue::factory()
                    .in_team(&a.team, &a.states[state], &a.user)
                    .create()
                    .number(1000 + (n as u64) * 10 + number + if target.id == hub.id { 500_000 } else { 0 })
                    .project_id(project.id);
                if archived {
                    draft = draft.archived_at(laravel::now());
                }
                draft.await?;
            }
        }
    }
    Ok(())
}

#[laravel::test]
async fn the_number_of_queries_does_not_grow_with_the_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let hub = create!(Initiative::factory() {
        workspace_id: a.workspace.id,
        slug: "hub",
        owner_user_id: a.user.id,
    })
    .await?;
    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });

    grow(&a, &hub, 0, 1).await?;
    let one = [
        queries_of(&app, &a.user, "/initiatives").await,
        queries_of(&app, &a.user, "/initiatives/hub").await,
    ];
    grow(&a, &hub, 1, 20).await?;
    let twenty_one = [
        queries_of(&app, &a.user, "/initiatives").await,
        queries_of(&app, &a.user, "/initiatives/hub").await,
    ];

    assert_eq!(one, twenty_one, "the pages' queries depend on the number of rows");
    // Pinned: the list, the show page (middleware included).
    assert_eq!(one, [17, 20], "queries per page: list, show");
    eprintln!("GET /initiatives, /initiatives/hub: {one:?} queries");
    Ok(())
}
