//! Hanging an issue from an epic or a story, from HaTRuM's fork (`IssueParentTest`).

mod support;

use app::models::User;
use app::modules::issues::models::Issue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::two_workspaces;

async fn set_parent(app: &Application, user: &User, identifier: &str, parent: Value) -> TestResponse {
    app.patch(format!("/issues/{identifier}"))
        .acting_as(user)
        .header("accept", "application/json")
        .json(json!({ "parent_issue_id": parent }))
        .await
}

async fn parent_of(issue: &Issue) -> laravel::Result<Option<u64>> {
    Ok(Issue::query()
        .filter(Issue::id.eq(issue.id))
        .first_or_fail()
        .await?
        .parent_issue_id)
}

#[laravel::test]
async fn a_task_goes_under_an_epic_and_out_of_it(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let [epic, task, _] = &a.issues[..] else {
        panic!("three issues")
    };

    set_parent(&app, &a.user, "AAA-2", json!(epic.id))
        .await
        .assert_redirect();
    assert_eq!(parent_of(task).await?, Some(epic.id));

    // An edit of something else leaves it where it is.
    app.patch("/issues/AAA-2")
        .acting_as(&a.user)
        .json(json!({ "title": "Renamed" }))
        .await
        .assert_redirect();
    assert_eq!(parent_of(task).await?, Some(epic.id));

    set_parent(&app, &a.user, "AAA-2", Value::Null).await.assert_redirect();
    assert_eq!(parent_of(task).await?, None);
    Ok(())
}

#[laravel::test]
async fn an_issue_never_hangs_from_itself_or_from_what_hangs_from_it(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let [epic, story, task] = &a.issues[..] else {
        panic!("three issues")
    };
    set_parent(&app, &a.user, "AAA-2", json!(epic.id))
        .await
        .assert_redirect();
    set_parent(&app, &a.user, "AAA-3", json!(story.id))
        .await
        .assert_redirect();

    for (parent, text) in [
        (epic.id, "An issue cannot be its own epic."),
        (
            story.id,
            "That issue already hangs from this one; it cannot be its epic.",
        ),
        (
            task.id,
            "That issue already hangs from this one; it cannot be its epic.",
        ),
    ] {
        let refused = set_parent(&app, &a.user, "AAA-1", json!(parent)).await;
        assert_eq!(refused.status().as_u16(), 422);
        assert_eq!(refused.json()["errors"]["parent_issue_id"], json!([text]));
    }
    assert_eq!(parent_of(epic).await?, None);
    Ok(())
}

#[laravel::test]
async fn an_epic_of_another_workspace_or_in_the_bin_does_not_exist(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    a.door().await?.trash(&a.issues[1]).await?;

    for parent in [b.issues[0].id, a.issues[1].id, 999_999] {
        let refused = set_parent(&app, &a.user, "AAA-1", json!(parent)).await;
        assert_eq!(refused.status().as_u16(), 422);
        assert_eq!(
            refused.json()["errors"]["parent_issue_id"],
            json!(["That epic does not exist in this workspace."])
        );
    }
    assert_eq!(parent_of(&a.issues[0]).await?, None);
    Ok(())
}

#[laravel::test]
async fn the_page_offers_the_open_issues_of_the_team_as_epics(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mut numbered = Vec::new();
    // Done, canceled, archived and one more that is open.
    for (number, state) in [(4_u64, 4), (5, 5), (6, 2), (7, 2)] {
        numbered.push(
            Issue::factory()
                .in_team(&a.team, &a.states[state], &a.user)
                .create()
                .number(number)
                .title(format!("AAA-{number}"))
                .await?,
        );
    }
    app.post("/issues/AAA-6/archive")
        .acting_as(&a.user)
        .await
        .assert_redirect();
    set_parent(&app, &a.user, "AAA-2", json!(a.issues[0].id))
        .await
        .assert_redirect();

    let props = async |uri: &'static str| {
        let page = app.get(uri).acting_as(&a.user).await;
        page.assert_inertia().page().props.clone()
    };
    let epic = props("/issues/AAA-1").await;
    assert_eq!(
        epic["parent_candidates"],
        json!([
            { "id": numbered[3].id, "identifier": "AAA-7", "title": "AAA-7" },
            { "id": a.issues[2].id, "identifier": "AAA-3", "title": "AAA-3" },
        ]),
        "newest first; neither itself nor its children"
    );
    assert_eq!(epic["issue"]["children"].as_array().unwrap().len(), 1);
    assert_eq!(
        props("/issues/AAA-2").await["issue"]["parent"]["id"],
        json!(a.issues[0].id)
    );
    Ok(())
}
