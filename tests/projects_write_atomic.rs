//! Each project write is one transaction (decision D32): a database failure after its first write
//! leaves nothing of the request. The failure is injected with a `before_executing` hook that
//! refuses one statement; the hook is process-wide, so this is its own binary with one test.

mod support;

use std::sync::atomic::{AtomicU8, Ordering};

use app::modules::projects::models::{Project, ProjectActivity, ProjectMilestone, ProjectTeam};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const OFF: u8 = 0;
const ACTIVITY_INSERT: u8 = 1;
const TEAM_LINK_INSERT: u8 = 2;

static INJECT: AtomicU8 = AtomicU8::new(OFF);

/// Every row a project write can touch, for a before/after comparison.
async fn rows() -> laravel::Result<Value> {
    Ok(json!({
        "projects": Project::query().order_by(Project::id).get().await?,
        "milestones": ProjectMilestone::query().order_by(ProjectMilestone::id).get().await?,
        "activities": ProjectActivity::query().count().await?,
        "teams": ProjectTeam::query().count().await?,
    }))
}

#[laravel::test]
async fn a_failure_after_the_first_write_leaves_nothing_of_the_request(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, name: "Old" }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "M1" }).await?;
    db::manager().before_executing(|query| {
        let sql = query.sql.to_lowercase();
        let refuse = match INJECT.load(Ordering::SeqCst) {
            ACTIVITY_INSERT => sql.starts_with("insert into") && sql.contains("`project_activities`"),
            TEAM_LINK_INSERT => sql.starts_with("insert into") && sql.contains("`project_teams`"),
            _ => false,
        };
        if refuse {
            Err(laravel::Error::msg("injected failure"))
        } else {
            Ok(())
        }
    });
    let before = rows().await?;
    let key = a.team.key.clone();
    let slug = project.slug.clone();

    // Create: the project row and its team link are written before the activity.
    for (what, inject) in [("activity", ACTIVITY_INSERT), ("team link", TEAM_LINK_INSERT)] {
        INJECT.store(inject, Ordering::SeqCst);
        let response = app
            .post("/projects")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(json!({ "name": "New", "team_keys": [key] }))
            .await;
        INJECT.store(OFF, Ordering::SeqCst);
        assert_eq!(response.status().as_u16(), 500, "create, failing at the {what}");
        assert_eq!(
            rows().await?,
            before,
            "create, failing at the {what}: no project, no link"
        );
    }

    // The other three: the row is written before the activity.
    let requests = [
        (
            "update",
            app.patch(format!("/projects/{slug}")),
            json!({ "name": "Renamed", "priority": 2 }),
        ),
        (
            "milestone store",
            app.post(format!("/projects/{slug}/milestones")),
            json!({ "name": "M2" }),
        ),
        (
            "milestone update",
            app.patch(format!("/projects/{slug}/milestones/{}", milestone.id)),
            json!({ "name": "Renamed", "completed": true }),
        ),
    ];
    for (what, request, body) in requests {
        INJECT.store(ACTIVITY_INSERT, Ordering::SeqCst);
        let response = request
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(body)
            .await;
        INJECT.store(OFF, Ordering::SeqCst);
        assert_eq!(response.status().as_u16(), 500, "{what}");
        assert_eq!(rows().await?, before, "{what}: nothing persisted");
    }

    // With the hook off, the same requests write.
    let response = app
        .patch(format!("/projects/{slug}"))
        .acting_as(&a.user)
        .json(json!({ "name": "Renamed" }))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_ne!(rows().await?, before);
    Ok(())
}
