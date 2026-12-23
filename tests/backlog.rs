//! The product backlog of a project, from HaTRuM's fork (`ProductBacklogTest`).

mod support;

use app::modules::cycles::models::Cycle;
use app::modules::issues::models::Issue;
use app::modules::projects::models::Project;
use app::modules::teams::models::{IssueLabel, Label};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::{WsFixture, two_workspaces};

const TODO: usize = 2;
const DONE: usize = 4;

async fn project_of(a: &WsFixture, slug: &str) -> laravel::Result<Project> {
    create!(Project::factory() {
        workspace: &a.workspace,
        creator_user_id: a.user.id,
        slug: slug,
        name: slug,
    })
    .await
}

struct Work<'a> {
    a: &'a WsFixture,
    project: &'a Project,
}

impl Work<'_> {
    async fn issue(&self, number: u64, title: &str, state: usize, parent: Option<&Issue>) -> laravel::Result<Issue> {
        let mut issue = Issue::factory()
            .in_team(&self.a.team, &self.a.states[state], &self.a.user)
            .create()
            .number(number)
            .title(title)
            .await?;
        update!(issue {
            project_id: self.project.id,
            parent_issue_id: parent.map(|parent| parent.id),
        })
        .await?;
        Ok(issue)
    }
}

async fn page(app: &Application, a: &WsFixture, slug: &str) -> Value {
    let response = app.get(format!("/projects/{slug}/backlog")).acting_as(&a.user).await;
    response.assert_ok();
    let inertia = response.assert_inertia();
    assert_eq!(inertia.page().component, "projects/Backlog");
    Value::Object(inertia.page().props.clone())
}

fn titles(rows: &Value) -> Vec<&str> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect()
}

async fn reorder(app: &Application, a: &WsFixture, slug: &str, ids: Value) -> TestResponse {
    app.put(format!("/projects/{slug}/backlog/order"))
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "issue_ids": ids }))
        .await
}

async fn position(issue: &Issue) -> laravel::Result<u64> {
    Ok(Issue::query()
        .filter(Issue::id.eq(issue.id))
        .first_or_fail()
        .await?
        .sort_order)
}

#[laravel::test]
async fn open_work_is_grouped_by_epic_and_story(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let (web, other) = (project_of(&a, "web").await?, project_of(&a, "other").await?);
    let work = Work { a: &a, project: &web };

    let area = work.issue(10, "Area", TODO, None).await?;
    let story = work.issue(11, "Story", TODO, Some(&area)).await?;
    work.issue(12, "Task of the story", TODO, Some(&story)).await?;
    work.issue(13, "Finished task", DONE, Some(&story)).await?;
    work.issue(14, "Task of the area", TODO, Some(&area)).await?;
    work.issue(15, "Loose", TODO, None).await?;
    let empty = work.issue(16, "Empty story", TODO, None).await?;
    let label = create!(Label::factory() { team: &a.team, name: "Historia" }).await?;
    create!(IssueLabel::factory() { issue_id: empty.id, label_id: label.id }).await?;
    // Its epic is in another project: here it hangs from nothing.
    let elsewhere = Work { a: &a, project: &other };
    let foreign = elsewhere.issue(17, "Epic elsewhere", TODO, None).await?;
    work.issue(18, "Orphan here", TODO, Some(&foreign)).await?;

    let props = page(&app, &a, "web").await;
    assert_eq!(
        props["project"],
        json!({ "id": web.id, "slug": "web", "name": "web", "color": web.color })
    );
    let epics = &props["epics"];
    assert_eq!(titles(epics), ["Area", "Story", "Empty story"]);
    assert_eq!(titles(&epics[0]["children"]), ["Task of the area"]);
    assert_eq!(titles(&epics[1]["children"]), ["Task of the story"]);
    assert_eq!(
        (&epics[0]["is_area"], &epics[1]["is_area"], &epics[1]["area"]),
        (&json!(true), &json!(false), &json!("Area"))
    );
    assert_eq!(titles(&props["tasks"]), ["Loose", "Orphan here"]);
    assert_eq!(
        props["tasks"][0]["identifier"].as_str(),
        Some("AAA-15"),
        "{}",
        props["tasks"][0]
    );
    Ok(())
}

/// An epic only groups its own project's work: an issue under one of another project is a loose task.
#[laravel::test]
async fn an_epic_of_another_project_does_not_hide_its_issues(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let (web, shop) = (project_of(&a, "web").await?, project_of(&a, "shop").await?);
    let epic = Work { a: &a, project: &shop }.issue(10, "Epic", TODO, None).await?;
    let work = Work { a: &a, project: &web };
    work.issue(11, "Elsewhere", TODO, Some(&epic)).await?;

    let props = page(&app, &a, "web").await;
    assert_eq!(titles(&props["epics"]), [""; 0]);
    assert_eq!(titles(&props["tasks"]), ["Elsewhere"]);
    Ok(())
}

/// Older data can hold a loop of parents; nothing in it may vanish from the backlog.
#[laravel::test]
async fn a_loop_of_parents_is_still_listed(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let web = project_of(&a, "web").await?;
    let work = Work { a: &a, project: &web };
    let mut one = work.issue(10, "One", TODO, None).await?;
    let two = work.issue(11, "Two", TODO, Some(&one)).await?;
    update!(one {
        parent_issue_id: two.id
    })
    .await?;

    let props = page(&app, &a, "web").await;
    assert_eq!(titles(&props["epics"]), ["Two"]);
    assert_eq!(titles(&props["epics"][0]["children"]), ["One"]);
    Ok(())
}

/// Nothing limits how deep issues hang: sixty-five thousand levels must not overflow the server's stack.
#[laravel::test]
async fn a_very_deep_chain_is_listed(app: Application) -> laravel::Result<()> {
    const LEVELS: u64 = 65_536;
    let (a, _b) = two_workspaces(&app).await?;
    let web = project_of(&a, "web").await?;
    let work = Work { a: &a, project: &web };
    work.issue(100, "Deep", TODO, None).await?;
    let mut levels = 1_u64;
    while levels < LEVELS {
        db::query!(
            "INSERT INTO issues (workspace_id, team_id, project_id, number, title, workflow_state_id, creator_user_id)
             SELECT workspace_id, team_id, project_id, number + {levels}, title, workflow_state_id, creator_user_id
             FROM issues WHERE project_id = {web.id}"
        )
        .insert()
        .await?;
        levels *= 2;
    }
    db::query!(
        "UPDATE issues c JOIN issues p ON p.team_id = c.team_id AND p.number = c.number - 1
         SET c.parent_issue_id = p.id WHERE c.number > 100"
    )
    .update()
    .await?;

    let props = page(&app, &a, "web").await;
    let epics = props["epics"].as_array().unwrap();
    assert_eq!(epics.len() as u64, LEVELS - 1);
    assert_eq!(epics[0]["identifier"], "AAA-100");
    assert_eq!(
        epics.last().unwrap()["children"][0]["identifier"],
        format!("AAA-{}", 99 + LEVELS)
    );
    Ok(())
}

#[laravel::test]
async fn the_sprints_offered_are_the_open_ones(app: Application) -> laravel::Result<()> {
    let at = |day: &str| format!("{day}T00:00:00Z").parse::<Timestamp>().unwrap();
    app.travel_to("2026-12-16T10:00:00Z".parse::<Timestamp>().unwrap());
    let (a, _b) = two_workspaces(&app).await?;
    let web = project_of(&a, "web").await?;
    Work { a: &a, project: &web }.issue(10, "Task", TODO, None).await?;
    for (number, from, to) in [
        (1_u32, "2026-11-30", "2026-12-15"),
        (3, "2026-12-28", "2027-01-10"),
        (2, "2026-12-01", "2026-12-16"),
        (4, "2026-12-14", "2026-12-27"),
    ] {
        let mut cycle = create!(Cycle::factory() {
            team: &a.team,
            name: format!("Sprint {number}"),
            number: number,
            starts_at: at(from),
            ends_at: at(to),
        })
        .await?;
        if number == 4 {
            update!(cycle {
                completed_at: laravel::now().timestamp()
            })
            .await?;
        }
    }

    let props = page(&app, &a, "web").await;
    let names: Vec<_> = props["sprints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sprint| (sprint["name"].as_str().unwrap(), sprint["team_id"].as_u64().unwrap()))
        .collect();
    assert_eq!(names, [("Sprint 2", a.team.id), ("Sprint 3", a.team.id)]);
    Ok(())
}

#[laravel::test]
async fn the_order_sent_is_the_order_kept(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let (web, other) = (project_of(&a, "web").await?, project_of(&a, "other").await?);
    let work = Work { a: &a, project: &web };
    let one = work.issue(10, "One", TODO, None).await?;
    let two = work.issue(11, "Two", TODO, None).await?;
    let three = work.issue(12, "Three", TODO, None).await?;
    let outside = Work { a: &a, project: &other }.issue(13, "Outside", TODO, None).await?;
    let (outside_before, b_before) = (position(&outside).await?, position(&b.issues[0]).await?);

    let ids = json!([three.id, outside.id, b.issues[0].id, one.id, three.id, two.id]);
    reorder(&app, &a, "web", ids).await.assert_redirect();

    let props = page(&app, &a, "web").await;
    assert_eq!(titles(&props["tasks"]), ["Three", "One", "Two"]);
    assert_eq!(
        (position(&outside).await?, position(&b.issues[0]).await?),
        (outside_before, b_before),
        "issues of other projects and workspaces are ignored"
    );

    for body in [json!([]), json!("x"), json!(["x"])] {
        let refused = reorder(&app, &a, "web", body).await;
        assert_eq!(refused.status().as_u16(), 422, "{}", refused.text());
    }
    Ok(())
}

#[laravel::test]
async fn a_project_of_another_workspace_is_not_found(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    project_of(&b, "theirs").await?;
    let page = app.get("/projects/theirs/backlog").acting_as(&a.user).await;
    assert_eq!(page.status().as_u16(), 404);
    let order = reorder(&app, &a, "theirs", json!([b.issues[0].id])).await;
    assert_eq!(order.status().as_u16(), 404);
    Ok(())
}
