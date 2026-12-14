//! The project read pages run a fixed number of queries: adding projects (the list) or issues,
//! labels, milestones, activities and resources (the project and milestone pages) adds none (D48).
//!
//! Its own test binary: the query listener is process-wide, so no other test may run beside it.

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::media::models::{Media, PROJECT_RESOURCE_MEDIA};
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use app::modules::teams::models::{IssueLabel, Label, Team};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{WsFixture, join, two_workspaces};

static QUERIES: AtomicUsize = AtomicUsize::new(0);

async fn queries_of(app: &Application, user: &User, uri: &str) -> usize {
    QUERIES.store(0, Ordering::SeqCst);
    app.get(uri).acting_as(user).await.assert_ok();
    QUERIES.swap(0, Ordering::SeqCst)
}

/// `rows` more projects, each with a lead, a member, a team and issues (one done, one archived).
async fn grow_list(a: &WsFixture, member: &User, start: usize, rows: usize) -> laravel::Result<()> {
    let door = a.door().await?;
    for n in start..start + rows {
        let project = create!(Project::factory() {
            workspace: &a.workspace,
            name: format!("Project {n}"),
            lead_user_id: member.id,
        })
        .await?;
        create!(ProjectMember::factory() { project_id: project.id, user_id: member.id }).await?;
        door.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[a.team.id])
            .await?;
        for (number, state) in [(1_u64, &a.states[4]), (2, &a.states[2])] {
            Issue::factory()
                .in_team(&a.team, state, &a.user)
                .create()
                .number(1000 + (n as u64) * 10 + number)
                .project_id(project.id)
                .await?;
        }
    }
    Ok(())
}

/// `rows` more of everything the project page and the milestone page list.
async fn grow_project(
    a: &WsFixture,
    member: &User,
    project: &Project,
    milestone: &ProjectMilestone,
    start: usize,
    rows: usize,
) -> laravel::Result<()> {
    for n in start..start + rows {
        let label = create!(Label::factory() { team: &a.team, name: format!("label {n}") }).await?;
        let issue = Issue::factory()
            .in_team(&a.team, &a.states[(n % 5) + 1], &a.user)
            .create()
            .number(2000 + n as u64)
            .project_id(project.id)
            .project_milestone_id(milestone.id)
            .assignee_user_id(member.id)
            .await?;
        create!(IssueLabel::factory() { issue_id: issue.id, label_id: label.id }).await?;
        create!(ProjectMilestone::factory() { project: project, name: format!("Milestone {n}") }).await?;
        create!(ProjectResource::factory() { project_id: project.id, created_by_user_id: member.id }).await?;
        let file = create!(ProjectResource::factory() {
            project_id: project.id,
            kind: "file",
            name: format!("file {n}.pdf"),
            url: Option::<String>::None,
            created_by_user_id: member.id,
        })
        .await?;
        create!(Media::factory() {
            model_type: PROJECT_RESOURCE_MEDIA,
            model_id: file.id,
            file_name: format!("file-{n}.pdf"),
        })
        .await?;
        // A member of the project of their own, and another team of the project.
        let teammate = create!(User::factory() {}).await?;
        join(&a.workspace, &teammate, "member").await?;
        create!(ProjectMember::factory() { project_id: project.id, user_id: teammate.id }).await?;
        let team = create!(Team::factory() { workspace: &a.workspace }).await?;
        a.door()
            .await?
            .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach(&[team.id])
            .await?;
        // Task 3.3: a label of the project (the label's team is on the project).
        a.door()
            .await?
            .pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
            .attach(&[label.id])
            .await?;
        for (kind, payload) in [
            ("lead_set", json!({ "user_id": member.id, "user_name": "x" })),
            (
                "label_added",
                json!({ "label_id": label.id, "label_name": "x", "label_color": "#fff" }),
            ),
            (
                "milestone_added",
                json!({ "milestone_id": milestone.id, "milestone_name": "x" }),
            ),
            // Task 3.3's kinds.
            ("member_added", json!({ "user_id": teammate.id, "user_name": "x" })),
            ("member_removed", json!({ "user_id": member.id, "user_name": "x" })),
            (
                "label_removed",
                json!({ "label_id": label.id, "label_name": "x", "label_color": "#fff" }),
            ),
            ("trashed", Value::Null),
            ("restored", Value::Null),
        ] {
            create!(ProjectActivity::factory() {
                project_id: project.id,
                actor_user_id: member.id,
                kind: kind,
                payload: payload,
            })
            .await?;
        }
    }
    Ok(())
}

#[laravel::test]
async fn the_number_of_queries_does_not_grow_with_the_rows(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let member = create!(User::factory() {}).await?;
    join(&a.workspace, &member, "member").await?;
    let project =
        create!(Project::factory() { workspace: &a.workspace, slug: "pages", lead_user_id: a.user.id }).await?;
    a.door()
        .await?
        .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "Main" }).await?;
    create!(Plan::factory() {
        planable_type: PROJECT_PLANABLE, planable_id: project.id, format: "html", is_current: true,
    })
    .await?;
    let show = "/projects/pages".to_owned();
    let page = format!("/projects/pages/milestones/{}", milestone.id);

    db::listen(|_| {
        QUERIES.fetch_add(1, Ordering::SeqCst);
    });

    grow_list(&a, &member, 0, 1).await?;
    grow_project(&a, &member, &project, &milestone, 0, 1).await?;
    let one = [
        queries_of(&app, &a.user, "/projects").await,
        queries_of(&app, &a.user, &show).await,
        queries_of(&app, &a.user, &page).await,
        queries_of(&app, &a.user, "/projects/pages/preview").await,
    ];
    grow_list(&a, &member, 1, 20).await?;
    grow_project(&a, &member, &project, &milestone, 1, 20).await?;
    let twenty_one = [
        queries_of(&app, &a.user, "/projects").await,
        queries_of(&app, &a.user, &show).await,
        queries_of(&app, &a.user, &page).await,
        queries_of(&app, &a.user, "/projects/pages/preview").await,
    ];

    assert_eq!(one, twenty_one, "the pages' queries depend on the number of rows");
    // Pinned: the list, the project page, the milestone page, the preview. The project page reads its
    // labels once there are any (task 3.3 attaches one), so 34 there.
    // The show page: 41 since task 5.10 (the GitHub panel: links, their sources and the picker).
    assert_eq!(one, [16, 41, 21, 7], "queries per page: list, show, milestone, preview");
    eprintln!("GET /projects, /projects/pages, milestone, preview: {one:?} queries");
    Ok(())
}
