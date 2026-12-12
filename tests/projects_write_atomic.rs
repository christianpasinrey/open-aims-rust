//! Each project write is one transaction (decision D32): a database failure after its first write
//! leaves nothing of the request. The failure is injected with a `before_executing` hook that
//! refuses one statement; the hook is process-wide, so this is its own binary with one test.

mod support;

use std::sync::atomic::{AtomicU8, Ordering};

use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::issues::models::Issue;
use app::modules::media::files::path_of;
use app::modules::media::models::{Media, PROJECT_RESOURCE_MEDIA};
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use app::modules::teams::models::Label;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const OFF: u8 = 0;
const ACTIVITY_INSERT: u8 = 1;
const TEAM_LINK_INSERT: u8 = 2;
const PROJECT_DELETE: u8 = 3;
const CYCLE_RESOURCE_DELETE: u8 = 5;
const PLAN_INSERT: u8 = 4;

static INJECT: AtomicU8 = AtomicU8::new(OFF);

/// Every row a project write can touch, for a before/after comparison.
async fn rows() -> laravel::Result<Value> {
    Ok(json!({
        "projects": Project::query().order_by(Project::id).get().await?,
        "milestones": ProjectMilestone::query().order_by(ProjectMilestone::id).get().await?,
        "activities": ProjectActivity::query().count().await?,
        "teams": ProjectTeam::query().count().await?,
        "issues": Issue::query().order_by(Issue::id).get().await?,
        "members": ProjectMember::query().order_by(ProjectMember::id).get().await?,
        "labels": ProjectLabel::query().order_by(ProjectLabel::id).get().await?,
        "plans": Plan::query().count().await?,
        "media": Media::query().count().await?,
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
            PROJECT_DELETE => sql.starts_with("delete from `projects`"),
            CYCLE_RESOURCE_DELETE => sql.starts_with("delete from `cycle_resources`"),
            PLAN_INSERT => sql.starts_with("insert into") && sql.contains("`plans`"),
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

    // Task 3.3: members, labels, trash and restore write their rows before the activity; the force
    // delete removes the media rows and plans before the project.
    let disk = laravel::storage::fake("public")?;
    let ws = a.door().await?;
    ws.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    let label = create!(Label::factory() { team: &a.team, name: "atomic" }).await?;
    let mut issue = a.issues[0].clone();
    laravel::model::update!(issue { project_id: project.id }).await?;
    let before = rows().await?;
    let requests = [
        (
            "member add",
            app.post(format!("/projects/{slug}/members")),
            json!({ "user_id": a.user.id }),
        ),
        (
            "label attach",
            app.post(format!("/projects/{slug}/labels")),
            json!({ "label_id": label.id }),
        ),
        ("trash", app.delete(format!("/projects/{slug}")), json!({})),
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

    // Removals: the row goes before the activity.
    create!(ProjectMember::factory() { project_id: project.id, user_id: a.user.id }).await?;
    ws.pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
        .attach(&[label.id])
        .await?;
    let before = rows().await?;
    for (what, request) in [
        (
            "member remove",
            app.delete(format!("/projects/{slug}/members/{}", a.user.id)),
        ),
        (
            "label detach",
            app.delete(format!("/projects/{slug}/labels/{}", label.id)),
        ),
    ] {
        INJECT.store(ACTIVITY_INSERT, Ordering::SeqCst);
        let response = request.acting_as(&a.user).header("accept", "application/json").await;
        INJECT.store(OFF, Ordering::SeqCst);
        assert_eq!(response.status().as_u16(), 500, "{what}");
        assert_eq!(rows().await?, before, "{what}: nothing persisted");
    }

    // Restore: the project, milestones and issues come back before the activity is written.
    let response = app.delete(format!("/projects/{slug}")).acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);
    let before = rows().await?;
    INJECT.store(ACTIVITY_INSERT, Ordering::SeqCst);
    let response = app
        .post(format!("/projects/{slug}/restore"))
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(response.status().as_u16(), 500, "restore");
    assert_eq!(rows().await?, before, "restore: still in the trash");

    // Force delete: media rows and plans go before the project; a failure at the project keeps them,
    // and keeps the file.
    let resource = create!(ProjectResource::factory() {
        project_id: project.id,
        kind: "file",
        name: "spec.pdf",
        url: None::<String>,
    })
    .await?;
    let media = create!(Media::factory() { model_type: PROJECT_RESOURCE_MEDIA, model_id: resource.id }).await?;
    disk.put(&path_of(&media), "spec").await?;
    create!(Plan::factory() { planable_type: PROJECT_PLANABLE, planable_id: project.id, format: "md", content: "x" })
        .await?;
    let before = rows().await?;
    INJECT.store(PROJECT_DELETE, Ordering::SeqCst);
    let response = app
        .delete(format!("/projects/{slug}/force"))
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    INJECT.store(OFF, Ordering::SeqCst);
    assert_eq!(response.status().as_u16(), 500, "force delete");
    assert_eq!(rows().await?, before, "force delete: plans and media rows kept");
    assert!(disk.exists(&path_of(&media)).await?, "force delete: the file kept");
    let response = app.post(format!("/projects/{slug}/restore")).acting_as(&a.user).await;
    assert_eq!(response.status().as_u16(), 302);

    // Task 3.5: removing a resource deletes its media rows and the row (and, for a project, writes
    // the activity) in one transaction, and the file only after the commit: a failure at the last
    // statement keeps the row, the media row and the file.
    create!(Cycle::factory() { team: &a.team, number: 1_u32 }).await?;
    let cycle_uri = format!("/cycles/1/resources?team={}", a.team.key);
    for uri in [format!("/projects/{slug}/resources"), cycle_uri.clone()] {
        let response = app
            .post(&uri)
            .acting_as(&a.user)
            .attach("file", Attachment::from_data("kept\n", "kept.txt"))
            .form([("type", "file")])
            .await;
        assert_eq!(response.status().as_u16(), 302, "upload through {uri}");
    }
    let resource_state = || async {
        use laravel::stream::TryStreamExt;
        let mut files: Vec<String> = disk.all_files("").try_collect().await?;
        files.sort();
        Ok::<_, laravel::Error>(json!({
            "project_resources": ProjectResource::query().order_by(ProjectResource::id).get().await?,
            "cycle_resources": CycleResource::query().order_by(CycleResource::id).get().await?,
            "media": Media::query().order_by(Media::id).get().await?,
            "activities": ProjectActivity::query().count().await?,
            "files": files,
        }))
    };
    let before = resource_state().await?;
    let project_resource = ProjectResource::query()
        .filter(ProjectResource::project_id.eq(project.id) & ProjectResource::kind.eq("file"))
        .first()
        .await?
        .expect("the uploaded project file");
    let cycle_resource = CycleResource::query().first().await?.expect("the uploaded cycle file");
    for (what, inject, uri) in [
        (
            "project resource remove",
            ACTIVITY_INSERT,
            format!("/projects/{slug}/resources/{}", project_resource.id),
        ),
        (
            "cycle resource remove",
            CYCLE_RESOURCE_DELETE,
            format!("/cycles/1/resources/{}?team={}", cycle_resource.id, a.team.key),
        ),
    ] {
        INJECT.store(inject, Ordering::SeqCst);
        let response = app
            .delete(&uri)
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        INJECT.store(OFF, Ordering::SeqCst);
        assert_eq!(response.status().as_u16(), 500, "{what}");
        assert_eq!(
            resource_state().await?,
            before,
            "{what}: row, media row and file all stay"
        );
    }

    // With the hook off, the same requests write.
    let response = app
        .patch(format!("/projects/{slug}"))
        .acting_as(&a.user)
        .json(json!({ "name": "Renamed" }))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_ne!(rows().await?, before);

    // Task 3.9: the project tools are one transaction each, the plan and the activity included.
    // `projects-create` writes the project and its team links before the activity and the plan;
    // `projects-update` the row, then the activity, then the plan; `projects-add-milestone` the
    // milestone, then the activity.
    let before = rows().await?;
    let failure = json!({ "code": -32603, "message": "Something went wrong while processing the request." });
    let create = json!({ "name": "By tool", "team_keys": [key], "skip_scrum": true, "plan_content": "plan" });
    let update = json!({ "slug": slug, "name": "Renamed by tool", "plan_content": "plan" });
    let milestone = json!({ "project_slug": slug, "name": "M by tool" });
    let calls = [
        (
            "projects-create, failing at the activity",
            ACTIVITY_INSERT,
            "projects-create",
            create.clone(),
        ),
        (
            "projects-create, failing at the team link",
            TEAM_LINK_INSERT,
            "projects-create",
            create.clone(),
        ),
        (
            "projects-create, failing at the plan",
            PLAN_INSERT,
            "projects-create",
            create.clone(),
        ),
        (
            "projects-update, failing at the activity",
            ACTIVITY_INSERT,
            "projects-update",
            update.clone(),
        ),
        (
            "projects-update, failing at the plan",
            PLAN_INSERT,
            "projects-update",
            update.clone(),
        ),
        (
            "projects-add-milestone, failing at the activity",
            ACTIVITY_INSERT,
            "projects-add-milestone",
            milestone.clone(),
        ),
    ];
    for (what, inject, tool, arguments) in calls {
        INJECT.store(inject, Ordering::SeqCst);
        let reply = support::mcp::call(&app, &a.user, tool, arguments).await;
        INJECT.store(OFF, Ordering::SeqCst);
        assert_eq!(reply["error"], failure, "{what}: {reply}");
        assert_eq!(rows().await?, before, "{what}: nothing persisted");
    }
    for (tool, arguments) in [
        ("projects-create", create),
        ("projects-update", update),
        ("projects-add-milestone", milestone),
    ] {
        let answer = support::mcp::call_tool(&app, &a.user, tool, arguments).await;
        assert_eq!(answer["isError"], false, "{tool} with the hook off: {answer}");
    }
    assert_ne!(rows().await?, before);
    Ok(())
}
