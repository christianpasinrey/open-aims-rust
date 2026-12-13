//! The MCP write tools `issues-update`, `issues-transition` and `issues-link` beyond what the PHP
//! fixture pins (`mcp-calls-issues-write.json`, replayed in `tests/mcp_tools.rs`): PHP's own tests of
//! them, who may call them, and concurrency (atomicity: `tests/mcp_issues_write_atomic.rs`).

mod support;

use app::models::User;
use app::modules::issues::models::{Issue, IssueActivity, IssueRelation};
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::IssueLabel;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::join;
use support::mcp::{call_tool, error_text, payload, text};
use support::php_dataset::{PhpDataset, php_dataset};

async fn issue(data: &PhpDataset, number: u64) -> laravel::Result<Issue> {
    let ws = data.a.door().await?;
    Ok(ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(data.a.team.id) & Issue::number.eq(number))
        .first()
        .await?
        .expect("the dump's issue"))
}

// ---- ported from PHP: IssuesLinkTest ----

#[laravel::test]
async fn link_creates_a_blocks_edge_in_the_stated_direction(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let linked = payload(
        &call_tool(
            &app,
            &data.a.user,
            "issues-link",
            json!({ "from": "ENG-1", "to": "ENG-2", "type": "blocks" }),
        )
        .await,
    );
    assert_eq!(linked["action"], "created");
    assert_eq!(linked["relations"]["blocks"][0]["identifier"], "ENG-2");

    let (one, two) = (issue(&data, 1).await?, issue(&data, 2).await?);
    let row = IssueRelation::query().first().await?.expect("one row");
    assert_eq!(
        (
            row.source_issue_id,
            row.target_issue_id,
            row.kind.as_str(),
            row.created_by_user_id
        ),
        (one.id, two.id, "blocks", Some(data.a.user.id))
    );

    let from_b = payload(&call_tool(&app, &data.a.user, "issues-get", json!({ "identifier": "ENG-2" })).await);
    assert_eq!(from_b["blocked_by"][0]["identifier"], "ENG-1");
    Ok(())
}

#[laravel::test]
async fn link_removes_an_edge_and_a_related_edge_from_either_side(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let link = |from: &str, to: &str, kind: &str, remove: bool| json!({ "from": from, "to": to, "type": kind, "remove": remove });
    call_tool(
        &app,
        &data.a.user,
        "issues-link",
        link("ENG-1", "ENG-2", "blocks", false),
    )
    .await;
    let removed = payload(
        &call_tool(
            &app,
            &data.a.user,
            "issues-link",
            link("ENG-1", "ENG-2", "blocks", true),
        )
        .await,
    );
    assert_eq!(removed["action"], "removed");
    assert_eq!(removed["relations"]["blocks"], json!([]));
    assert_eq!(IssueRelation::query().count().await?, 0);

    call_tool(
        &app,
        &data.a.user,
        "issues-link",
        link("ENG-1", "ENG-2", "related", false),
    )
    .await;
    let far = call_tool(
        &app,
        &data.a.user,
        "issues-link",
        link("ENG-2", "ENG-1", "related", true),
    )
    .await;
    assert_eq!(payload(&far)["action"], "removed");
    assert_eq!(IssueRelation::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn link_refuses_a_self_link_a_duplicate_a_reverse_related_and_a_missing_removal(
    app: Application,
) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let call_link = async |from: &str, to: &str, kind: &str, remove: bool| {
        call_tool(
            &app,
            &data.a.user,
            "issues-link",
            json!({ "from": from, "to": to, "type": kind, "remove": remove }),
        )
        .await
    };

    assert!(error_text(&call_link("ENG-1", "ENG-1", "blocks", false).await).contains("Cannot link an issue to itself"));
    call_link("ENG-1", "ENG-2", "blocks", false).await;
    assert!(error_text(&call_link("ENG-1", "ENG-2", "blocks", false).await).contains("already exists"));
    call_link("ENG-1", "ENG-3", "related", false).await;
    assert!(error_text(&call_link("ENG-3", "ENG-1", "related", false).await).contains("already exists"));
    assert!(error_text(&call_link("ENG-2", "ENG-3", "blocks", true).await).starts_with("No "));
    assert_eq!(IssueRelation::query().count().await?, 2);
    Ok(())
}

// ---- ported from PHP: IssueMilestonesTest, IssuesScrumFieldsTest, PlanAttachmentTest, IssuesLabelsTest ----

async fn project_with_milestones(
    data: &PhpDataset,
    names: &[&str],
) -> laravel::Result<(Project, Vec<ProjectMilestone>)> {
    let project =
        create!(Project::factory() { workspace: &data.a.workspace, name: "Roadmap", slug: "roadmap" }).await?;
    let mut milestones = Vec::new();
    for name in names {
        milestones.push(create!(ProjectMilestone::factory() { project: &project, name: *name }).await?);
    }
    Ok((project, milestones))
}

#[laravel::test]
async fn update_links_a_milestone_by_name_or_id_and_records_it(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let (project, milestones) = project_with_milestones(&data, &["Alpha", "Beta"]).await?;
    let mut target = issue(&data, 3).await?;
    update!(target { project_id: project.id }).await?;

    let by_name = call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "milestone": "alpha", "skip_plan": true }),
    )
    .await;
    assert_eq!(payload(&by_name)["updated_fields"], json!(["project_milestone_id"]));
    assert_eq!(issue(&data, 3).await?.project_milestone_id, Some(milestones[0].id));
    let shown = payload(&call_tool(&app, &data.a.user, "issues-get", json!({ "identifier": "ENG-3" })).await);
    assert_eq!(shown["milestone"]["name"], "Alpha");

    call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "milestone": milestones[1].id.to_string(), "skip_plan": true }),
    )
    .await;
    assert_eq!(issue(&data, 3).await?.project_milestone_id, Some(milestones[1].id));

    call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "milestone": null, "skip_plan": true }),
    )
    .await;
    assert_eq!(issue(&data, 3).await?.project_milestone_id, None);

    let ws = data.a.door().await?;
    let kinds: Vec<String> = ws
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(target.id))
        .order_by(IssueActivity::id)
        .pluck(IssueActivity::kind)
        .await?;
    assert_eq!(kinds, ["milestone_set", "milestone_set", "milestone_unset"]);
    Ok(())
}

#[laravel::test]
async fn update_refuses_a_milestone_of_another_project_and_saves_nothing(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let (roadmap, _) = project_with_milestones(&data, &["Alpha"]).await?;
    let other = create!(Project::factory() { workspace: &data.a.workspace, name: "Other", slug: "other" }).await?;
    create!(ProjectMilestone::factory() { project: &other, name: "Gamma" }).await?;
    let mut target = issue(&data, 3).await?;
    update!(target { project_id: roadmap.id }).await?;

    let reply = call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "milestone": "Gamma", "title": "should not be saved", "skip_plan": true }),
    )
    .await;
    let message = error_text(&reply);
    assert!(message.contains("Milestone 'Gamma' not found in project 'Roadmap'") && message.contains("Alpha"));
    let after = issue(&data, 3).await?;
    assert_eq!(
        (after.project_milestone_id, after.title.as_str()),
        (None, "Fix login redirect")
    );

    let no_project = call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-2", "milestone": "Alpha", "skip_plan": true }),
    )
    .await;
    assert!(error_text(&no_project).contains("has no project"));
    Ok(())
}

#[laravel::test]
async fn update_moves_a_project_dropping_or_taking_the_milestone(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let (roadmap, roadmap_milestones) = project_with_milestones(&data, &["Alpha"]).await?;
    let other = create!(Project::factory() { workspace: &data.a.workspace, name: "Other", slug: "other" }).await?;
    let gamma = create!(ProjectMilestone::factory() { project: &other, name: "Gamma" }).await?;
    let mut target = issue(&data, 3).await?;
    update!(target {
        project_id: roadmap.id,
        project_milestone_id: roadmap_milestones[0].id
    })
    .await?;

    call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "project_slug": "other", "skip_plan": true }),
    )
    .await;
    let moved = issue(&data, 3).await?;
    assert_eq!((moved.project_id, moved.project_milestone_id), (Some(other.id), None));

    call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "project_slug": "roadmap", "skip_plan": true }),
    )
    .await;
    call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "project_slug": "other", "milestone": "Gamma", "skip_plan": true }),
    )
    .await;
    let both = issue(&data, 3).await?;
    assert_eq!(
        (both.project_id, both.project_milestone_id),
        (Some(other.id), Some(gamma.id))
    );
    Ok(())
}

#[laravel::test]
async fn update_refuses_an_ambiguous_milestone_name(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let (project, _) = project_with_milestones(&data, &["Alpha", "alpha"]).await?;
    let mut target = issue(&data, 3).await?;
    update!(target { project_id: project.id }).await?;
    let reply = call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-3", "milestone": "Alpha", "skip_plan": true }),
    )
    .await;
    assert!(error_text(&reply).contains("ambiguous"));
    Ok(())
}

#[laravel::test]
async fn update_attaches_and_detaches_a_parent_and_refuses_itself(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let epic = issue(&data, 1).await?;
    let set = |parent: Value| json!({ "identifier": "ENG-2", "parent": parent, "skip_plan": true });

    call_tool(&app, &data.a.user, "issues-update", set(json!("ENG-1"))).await;
    assert_eq!(issue(&data, 2).await?.parent_issue_id, Some(epic.id));
    call_tool(&app, &data.a.user, "issues-update", set(Value::Null)).await;
    assert_eq!(issue(&data, 2).await?.parent_issue_id, None);

    let itself = call_tool(&app, &data.a.user, "issues-update", set(json!("ENG-2"))).await;
    assert!(error_text(&itself).contains("its own parent"));
    Ok(())
}

#[laravel::test]
async fn update_demotes_the_previous_plan_and_counts_versions(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let target = issue(&data, 1).await?;
    let attach = async |content: &str| {
        payload(
            &call_tool(
                &app,
                &data.a.user,
                "issues-update",
                json!({ "identifier": "ENG-1", "plan_content": content, "plan_format": "md" }),
            )
            .await,
        )
    };
    assert_eq!(attach("v1").await["plan"]["version"], 1);
    assert_eq!(attach("v2").await["plan"]["version"], 2);

    let plans = Plan::query()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(target.id))
        .order_by(Plan::version)
        .get()
        .await?;
    let shape: Vec<(u32, bool, &str)> = plans
        .iter()
        .map(|plan| (plan.version, plan.is_current, plan.content.as_str()))
        .collect();
    assert_eq!(shape, [(1, false, "v1"), (2, true, "v2")]);
    Ok(())
}

#[laravel::test]
async fn update_reports_unknown_labels_and_refuses_a_non_member_assignee(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let reply = payload(
        &call_tool(
            &app,
            &data.a.user,
            "issues-update",
            json!({ "identifier": "ENG-2", "labels": ["backend", "typo-label"], "skip_plan": true }),
        )
        .await,
    );
    assert_eq!(reply["labels_applied"], json!(["backend"]));
    assert_eq!(reply["labels_unknown"], json!(["typo-label"]));
    assert_eq!(
        IssueLabel::query()
            .filter(IssueLabel::issue_id.eq(issue(&data, 2).await?.id))
            .count()
            .await?,
        1
    );

    let outsider = create!(User::factory() { email: "outsider@example.test" }).await?;
    let refused = call_tool(
        &app,
        &data.a.user,
        "issues-update",
        json!({ "identifier": "ENG-2", "assignee": outsider.id.to_string(), "skip_plan": true }),
    )
    .await;
    assert!(error_text(&refused).contains("is not a member of workspace"));
    assert_eq!(issue(&data, 2).await?.assignee_user_id, None);
    Ok(())
}

// ---- who may call them ----

/// Any member may write, a guest too (PHP checks no role in these tools): decision D1.
#[laravel::test]
async fn the_write_tools_by_role_follow_php(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let slug = data.a.workspace.slug.clone();
    for (index, role) in ["owner", "admin", "member", "guest"].into_iter().enumerate() {
        let user = create!(User::factory() { email: format!("{role}-{index}@example.test") }).await?;
        join(&data.a.workspace, &user, role).await?;
        let state = ["Todo", "In Progress", "Done", "Canceled"][index];
        let kind = ["blocks", "related", "duplicate", "blocks"][index];

        for (tool, arguments) in [
            (
                "issues-update",
                json!({ "identifier": "ENG-2", "title": format!("by {role}"), "skip_plan": true, "workspace_slug": slug }),
            ),
            (
                "issues-transition",
                json!({ "identifier": "ENG-3", "to": state, "workspace_slug": slug }),
            ),
            (
                "issues-link",
                json!({ "from": "ENG-1", "to": "ENG-3", "type": kind, "remove": index == 3, "workspace_slug": slug }),
            ),
        ] {
            let reply = call_tool(&app, &user, tool, arguments).await;
            // The fourth link removes the first one's edge: a guest may remove too.
            assert_eq!(reply["isError"], false, "{role} calling {tool}: {reply}");
        }
    }
    assert_eq!(issue(&data, 2).await?.title, "by guest");

    // Someone who belongs to no workspace of the dump's A, naming it, or naming nothing.
    let stranger = &data.b.user;
    for (tool, arguments, expected) in [
        (
            "issues-update",
            json!({ "identifier": "ENG-2", "title": "x", "skip_plan": true, "workspace_slug": slug }),
            format!("Workspace '{slug}' not found or you are not a member. Available: beta-works."),
        ),
        (
            "issues-link",
            json!({ "from": "ENG-1", "to": "ENG-2", "type": "blocks", "workspace_slug": slug }),
            format!("Workspace '{slug}' not found or you are not a member. Available: beta-works."),
        ),
        (
            "issues-transition",
            json!({ "identifier": "ENG-2", "to": "Done", "workspace_slug": slug }),
            "No active workspace.".to_owned(),
        ),
    ] {
        let reply = call_tool(&app, stranger, tool, arguments).await;
        assert_eq!(error_text(&reply), expected, "{tool}");
    }
    assert_eq!(issue(&data, 2).await?.title, "by guest");
    Ok(())
}

// ---- concurrency ----

/// Two identical calls, and a `related` pair in opposite directions, at the same moment: one row.
/// The lock on both issues, taken in id order, makes the second call wait and find the first's row;
/// the unique key `(source, target, type)` would stop the same-direction pair even without it.
///
/// A test runs in one uncommitted transaction on one connection, so these joins are serialized by
/// the connection and the test cannot show the lock missing (removing it leaves it green): it pins
/// the outcome. The real-server race is task 2.9's.
#[laravel::test]
async fn concurrent_links_of_one_edge_create_one_row(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let link = |from: &'static str, to: &'static str, kind: &'static str, remove: bool| {
        let (app, user) = (&app, &data.a.user);
        async move {
            call_tool(
                app,
                user,
                "issues-link",
                json!({ "from": from, "to": to, "type": kind, "remove": remove }),
            )
            .await
        }
    };

    for round in 0..10 {
        let (first, second) = tokio::join!(
            link("ENG-1", "ENG-2", "blocks", false),
            link("ENG-1", "ENG-2", "blocks", false)
        );
        let outcomes = [
            first["isError"].as_bool().unwrap(),
            second["isError"].as_bool().unwrap(),
        ];
        assert_eq!(
            outcomes.iter().filter(|failed| **failed).count(),
            1,
            "round {round}: {outcomes:?}"
        );
        let failed = if outcomes[0] { &first } else { &second };
        assert!(text(failed).ends_with("already exists."), "{}", text(failed));
        assert_eq!(IssueRelation::query().count().await?, 1);
        link("ENG-1", "ENG-2", "blocks", true).await;

        let (first, second) = tokio::join!(
            link("ENG-1", "ENG-3", "related", false),
            link("ENG-3", "ENG-1", "related", false)
        );
        let outcomes = [
            first["isError"].as_bool().unwrap(),
            second["isError"].as_bool().unwrap(),
        ];
        assert_eq!(
            outcomes.iter().filter(|failed| **failed).count(),
            1,
            "round {round}: {outcomes:?}"
        );
        assert_eq!(IssueRelation::query().count().await?, 1, "a related pair is one row");
        link("ENG-1", "ENG-3", "related", true).await;
        assert_eq!(IssueRelation::query().count().await?, 0);
    }
    Ok(())
}

/// Two plans attached at once: one current plan, versions 1 and 2 (serialized by the test's one
/// connection, as above).
#[laravel::test]
async fn concurrent_plan_updates_leave_one_current_plan(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let attach = |content: &'static str| {
        let (app, user) = (&app, &data.a.user);
        async move {
            call_tool(
                app,
                user,
                "issues-update",
                json!({ "identifier": "ENG-1", "plan_content": content }),
            )
            .await
        }
    };
    let (first, second) = tokio::join!(attach("one"), attach("two"));
    assert_eq!(
        (first["isError"].clone(), second["isError"].clone()),
        (json!(false), json!(false))
    );

    let target = issue(&data, 1).await?;
    let plans = Plan::query()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(target.id))
        .order_by(Plan::version)
        .get()
        .await?;
    assert_eq!(plans.iter().map(|plan| plan.version).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(plans.iter().filter(|plan| plan.is_current).count(), 1);
    assert!(plans[1].is_current, "the later version is the current one");
    Ok(())
}

// ---- carried PHP quirk: parent cycles ----

/// PHP only refuses an issue as its own parent: A under B and then B under A is accepted, and the
/// chain loops. Nothing here walks the chain today (the pages and tools read one level), so nothing
/// hangs; a future ancestry walker needs its own guard.
#[laravel::test]
async fn update_accepts_a_parent_cycle_as_php_does(app: Application) -> laravel::Result<()> {
    let data = php_dataset(&app).await?;
    let set = |identifier: &str, parent: &str| json!({ "identifier": identifier, "parent": parent, "skip_plan": true });
    let first = call_tool(&app, &data.a.user, "issues-update", set("ENG-1", "ENG-2")).await;
    let second = call_tool(&app, &data.a.user, "issues-update", set("ENG-2", "ENG-1")).await;
    assert_eq!(
        (first["isError"].clone(), second["isError"].clone()),
        (json!(false), json!(false))
    );

    let (one, two) = (issue(&data, 1).await?, issue(&data, 2).await?);
    assert_eq!((one.parent_issue_id, two.parent_issue_id), (Some(two.id), Some(one.id)));
    // Reading either side still answers.
    let shown = payload(&call_tool(&app, &data.a.user, "issues-get", json!({ "identifier": "ENG-1" })).await);
    assert_eq!(shown["parent"], "ENG-2");
    Ok(())
}

// ---- Phase 3 task 11 ----

/// Review M11: `issues-update` resolves `milestone` against the project it READ; a concurrent edit
/// can move the issue to another project before `save_edit` locks it. `save_edit` then sees, on the
/// locked row, that the milestone it was asked for is not in the issue's project: it writes nothing
/// (no title, no activity) and says why, so the tool can answer its "not found" text instead of
/// reporting a milestone it did not store. The stale read is the `Issue` passed in.
#[laravel::test]
async fn save_edit_refuses_a_milestone_the_locked_rows_project_lacks(app: Application) -> laravel::Result<()> {
    use app::modules::issues::write::{IssueEdit, save_edit};
    use laravel::validation::Sometimes;

    let data = php_dataset(&app).await?;
    let (roadmap, milestones) = project_with_milestones(&data, &["Alpha"]).await?;
    let other = create!(Project::factory() { workspace: &data.a.workspace, name: "Other", slug: "other" }).await?;
    let mut target = issue(&data, 3).await?;
    update!(target { project_id: roadmap.id }).await?;
    let read = issue(&data, 3).await?;
    let mut moved = issue(&data, 3).await?;
    update!(moved { project_id: other.id }).await?;

    let ws = data.a.door().await?;
    let edit = IssueEdit {
        project_milestone_id: Sometimes::Present(Some(milestones[0].id)),
        title: Sometimes::Present("should not be saved".to_owned()),
        ..IssueEdit::default()
    };
    let saved = save_edit(&ws, &read, edit, None, None, None).await;

    let after = issue(&data, 3).await?;
    let activities = ws
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(read.id))
        .count()
        .await?;
    assert_eq!(
        (
            saved.is_err(),
            after.project_id,
            after.project_milestone_id,
            after.title.as_str(),
            activities
        ),
        (true, Some(other.id), None, "Fix login redirect", 0),
        "nothing written: {:?}",
        saved.as_ref().err()
    );
    let refused = saved.expect_err("refused");
    let refused = refused
        .downcast_ref::<app::modules::issues::write::MilestoneNotInProject>()
        .expect("the milestone refusal");
    assert_eq!(refused.project_id, Some(other.id), "the locked row's project");
    Ok(())
}

/// Task 3.12 review r1, closed at the Phase 3 close-out: `issues-update` resolves `parent` through
/// the door before the transaction, so a parent the pair lock no longer finds was trashed or
/// deleted since (a project trash takes it). `save_edit` writes nothing and says so
/// (`ParentGone`), and the tool answers the lookup's "Parent issue: ENG-n not found." instead of
/// the door's refusal (`-32603`). The stale read is the parent id passed in.
#[laravel::test]
async fn save_edit_answers_parent_gone_for_a_parent_trashed_since_read(app: Application) -> laravel::Result<()> {
    use app::modules::issues::write::{IssueEdit, ParentGone, save_edit};
    use laravel::validation::Sometimes;

    let data = php_dataset(&app).await?;
    let child = issue(&data, 3).await?;
    let mut parent = issue(&data, 2).await?;
    let ws = data.a.door().await?;
    // Trashed after the tool resolved it.
    update!(parent {
        deleted_at: Some(laravel::now())
    })
    .await?;

    let edit = IssueEdit {
        parent_issue_id: Sometimes::Present(Some(parent.id)),
        title: Sometimes::Present("should not be saved".to_owned()),
        ..IssueEdit::default()
    };
    let error = save_edit(&ws, &child, edit, None, None, None)
        .await
        .expect_err("refused");
    assert!(
        error.downcast_ref::<ParentGone>().is_some(),
        "the parent is gone, not a door refusal: {error}"
    );
    let after = issue(&data, 3).await?;
    assert_eq!(
        (after.title.as_str(), after.parent_issue_id),
        (child.title.as_str(), child.parent_issue_id),
        "nothing written"
    );
    let activities = ws
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(child.id))
        .count()
        .await?;
    assert_eq!(activities, 0);
    Ok(())
}

// ---- Task 4.2: ruling D79 ----

/// Ruling D79 (deviation, like `team_keys`): every tool that takes an array of label names takes at
/// most 100 (PHP: no cap), with linear deduplication. Past the cap the call is Laravel's `max` message
/// and nothing is written; at the cap it goes through. Closes "an issue with more than 100 labels
/// cannot be edited on the web" (the web `labels` are capped at 100 too).
#[laravel::test]
async fn every_label_array_of_the_tools_takes_at_most_100_names(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let names = |count: usize| (0..count).map(|n| format!("cap-{n}")).collect::<Vec<_>>();
    let identifier = format!("AAA-{}", a.issues[0].number);
    let calls = |labels: Vec<String>| {
        [
            ("labels-ensure", json!({ "team_key": "AAA", "labels": labels })),
            (
                "issues-create",
                json!({ "team_key": "AAA", "title": "Capped", "skip_plan": true, "skip_scrum": true, "labels": labels }),
            ),
            (
                "issues-update",
                json!({ "identifier": identifier, "skip_plan": true, "skip_scrum": true, "labels": labels }),
            ),
            ("issues-list", json!({ "team": "AAA", "labels": labels })),
            ("board-issues", json!({ "team": "AAA", "labels": labels })),
        ]
    };
    let ws = a.door().await?;
    let labels = || ws.query::<app::modules::teams::models::Label>().count();
    let labels_before = labels().await?;
    let issues_before = Issue::query().count().await?;
    for (tool, arguments) in calls(names(101)) {
        let answer = call_tool(&app, &a.user, tool, arguments).await;
        assert_eq!(
            error_text(&answer),
            "The labels field must not have more than 100 items.",
            "{tool}"
        );
    }
    assert_eq!(labels().await?, labels_before, "labels-ensure wrote nothing");
    assert_eq!(
        Issue::query().count().await?,
        issues_before,
        "issues-create wrote nothing"
    );
    // The fixture's issues do not move the team's counter: start the new issue's number past them.
    laravel::db::query!("UPDATE teams SET issue_counter = 1000 WHERE id = {a.team.id}")
        .statement()
        .await?;
    for (tool, arguments) in calls(names(100)) {
        let answer = call_tool(&app, &a.user, tool, arguments).await;
        assert_eq!(answer["isError"], false, "{tool}: {answer}");
    }
    Ok(())
}

/// Every array argument has a cap (Task 4.3, controller item C; PHP has none): `acceptance_criteria`
/// of `issues-create` and `plan_libs` of `issues-create`, `issues-update` and `projects-create` take at
/// most 100 items, with the `max` message the other capped arrays answer, and nothing is written.
#[laravel::test]
async fn criteria_and_plan_library_arrays_take_at_most_100_items(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let identifier = format!("AAA-{}", a.issues[0].number);
    let criteria: Vec<String> = (0..101)
        .map(|n| format!("Given step {n}, When it runs, Then it passes"))
        .collect();
    let libs = vec!["mermaid"; 101];
    let plan = |arguments: Value| {
        let mut arguments = arguments;
        arguments["plan_content"] = json!("<p>plan</p>");
        arguments["plan_format"] = json!("html");
        arguments["plan_libs"] = json!(libs);
        arguments
    };
    let cases = [
        (
            "issues-create",
            json!({ "team_key": "AAA", "title": "Capped", "skip_plan": true, "acceptance_criteria": criteria }),
            "The acceptance criteria field must not have more than 100 items.",
        ),
        (
            "issues-create",
            plan(json!({ "team_key": "AAA", "title": "Capped", "skip_scrum": true })),
            "The plan libs field must not have more than 100 items.",
        ),
        (
            "issues-update",
            plan(json!({ "identifier": identifier, "skip_scrum": true })),
            "The plan libs field must not have more than 100 items.",
        ),
        (
            "projects-create",
            plan(json!({ "name": "Capped", "team_keys": ["AAA"], "goal": "g", "scope": "s" })),
            "The plan libs field must not have more than 100 items.",
        ),
    ];
    let issues_before = Issue::query().count().await?;
    for (tool, arguments, expected) in cases {
        let answer = call_tool(&app, &a.user, tool, arguments).await;
        assert_eq!(error_text(&answer), expected, "{tool}");
    }
    assert_eq!(Issue::query().count().await?, issues_before, "nothing written");
    assert_eq!(
        app::modules::projects::models::Project::query()
            .filter(app::modules::projects::models::Project::name.eq("Capped"))
            .count()
            .await?,
        0
    );
    Ok(())
}
