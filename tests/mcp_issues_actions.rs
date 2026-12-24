//! `issues-start`, `issues-archive`, `issues-delete`, `issues-comment` and `labels-ensure` beyond
//! what the PHP fixture pins (`mcp-calls-issues-actions.json`, replayed in `tests/mcp_tools.rs`):
//! PHP's own tests (`IssuesStartTest`, `IssuesLabelsTest`), what the writes leave in the database,
//! atomicity, the role matrix and the rows a delete hides.

mod support;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::issues::mcp::issues_start::{Start, write_start};
use app::modules::issues::mcp::labels_ensure::ensure_labels;
use app::modules::issues::models::{Comment, Issue, IssueActivity, IssueRelation};
use app::modules::teams::models::{Label, Team, WorkflowState};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call, call_tool, error_text, payload};
use support::{WsFixture, join, two_workspaces};

fn state<'a>(fixture: &'a WsFixture, name: &str) -> &'a WorkflowState {
    fixture
        .states
        .iter()
        .find(|state| state.name == name)
        .unwrap_or_else(|| panic!("no state {name}"))
}

/// Puts AAA-`number` (1 to 3) into `state_name` with a title and description.
async fn prepare(fixture: &WsFixture, number: usize, state_name: &str, extra: impl FnOnce(&mut Issue)) -> Issue {
    let mut issue = fixture.issues[number - 1].clone();
    update!(issue {
        workflow_state_id: state(fixture, state_name).id,
        title: "Fix login",
    })
    .await
    .unwrap();
    extra(&mut issue);
    issue
}

async fn reload(ws: &CurrentWorkspace, id: u64) -> laravel::Result<Issue> {
    // `query_with_trashed`: the tests read a deleted issue too.
    Ok(ws
        .query_with_trashed::<Issue>()
        .filter(Issue::id.eq(id))
        .first()
        .await?
        .expect("the issue exists"))
}

async fn activity_kinds(ws: &CurrentWorkspace, issue_id: u64) -> laravel::Result<Vec<String>> {
    ws.query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(issue_id))
        .order_by(IssueActivity::id)
        .pluck(IssueActivity::kind)
        .await
}

async fn activity_count(ws: &CurrentWorkspace) -> laravel::Result<usize> {
    Ok(ws.query::<IssueActivity>().get().await?.len())
}

// ---------------------------------------------------------------------------------------------
// issues-start: PHP's IssuesStartTest

#[laravel::test]
async fn starts_an_unstarted_issue(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = prepare(&a, 1, "Todo", |_| {}).await;
    let before = activity_kinds(&ws, issue.id).await?;

    let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    let started = state(&a, "In Progress");
    assert_eq!(body["changed"], true);
    assert_eq!(body["identifier"], "AAA-1");
    assert_eq!(
        body["state"],
        json!({ "id": started.id, "name": "In Progress", "type": "started", "color": started.color })
    );
    assert_eq!(body["assignee"], json!({ "id": a.user.id, "name": a.user.name }));
    assert!(body["url"].as_str().unwrap().ends_with("/issues/AAA-1"));
    let stored = reload(&ws, issue.id).await?;
    assert_eq!(stored.workflow_state_id, started.id);
    assert_eq!(stored.assignee_user_id, Some(a.user.id));
    assert!(stored.started_at.is_some());
    assert_eq!(
        activity_kinds(&ws, issue.id).await?[before.len()..],
        ["status_changed", "assigned"],
        "the move and the assignment are recorded, in PHP's order"
    );
    Ok(())
}

#[laravel::test]
async fn moves_to_the_started_state_with_the_lowest_position(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    create!(WorkflowState::factory() {
        team: &a.team, name: "In Review", kind: "started", color: "#38bdf8", position: 9_u16,
    })
    .await?;
    prepare(&a, 1, "Backlog", |_| {}).await;

    let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    assert_eq!(body["state"]["name"], "In Progress");
    Ok(())
}

#[laravel::test]
async fn stores_the_branch_name_when_the_issue_has_none(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = prepare(&a, 1, "Todo", |_| {}).await;

    let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    assert_eq!(body["branch"], "aaa-1-fix-login");
    assert_eq!(
        reload(&ws, issue.id).await?.git_branch_name.as_deref(),
        Some("aaa-1-fix-login")
    );
    Ok(())
}

#[laravel::test]
async fn never_overwrites_a_stored_branch(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mut issue = prepare(&a, 1, "Todo", |_| {}).await;
    update!(issue {
        git_branch_name: "feat/custom"
    })
    .await?;

    let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    assert_eq!(body["branch"], "feat/custom");
    assert_eq!(
        reload(&ws, issue.id).await?.git_branch_name.as_deref(),
        Some("feat/custom")
    );
    Ok(())
}

#[laravel::test]
async fn is_idempotent_on_an_issue_someone_else_already_started(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let colleague = User::factory().create().await?;
    join(&a.workspace, &colleague, "member").await?;
    let mut issue = prepare(&a, 1, "In Progress", |_| {}).await;
    update!(issue {
        assignee_user_id: colleague.id,
        started_at: laravel::now(),
    })
    .await?;
    let before = activity_kinds(&ws, issue.id).await?;

    let first = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);
    let second = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    assert_eq!(first["changed"], false);
    assert_eq!(first["assignee"], json!({ "id": colleague.id, "name": colleague.name }));
    assert_eq!(first["state"]["name"], "In Progress");
    assert_eq!(second["brief"], first["brief"]);
    assert_eq!(second["branch"], first["branch"]);
    assert_eq!(reload(&ws, issue.id).await?.assignee_user_id, Some(colleague.id));
    assert_eq!(activity_kinds(&ws, issue.id).await?, before, "no activity");
    Ok(())
}

#[laravel::test]
async fn does_not_reopen_a_completed_issue(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = prepare(&a, 1, "Done", |_| {}).await;

    let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    assert_eq!(body["changed"], false);
    assert_eq!(body["state"]["name"], "Done");
    assert_eq!(body["assignee"], Value::Null);
    assert_eq!(reload(&ws, issue.id).await?.workflow_state_id, state(&a, "Done").id);
    Ok(())
}

#[laravel::test]
async fn builds_the_brief_from_the_title_the_description_the_branch_and_the_url(
    app: Application,
) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let mut issue = prepare(&a, 1, "Todo", |_| {}).await;
    update!(issue {
        description: "Body\n\n## Acceptance criteria\n- Given a, When b, Then c\n"
    })
    .await?;

    let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await);

    assert_eq!(
        body["brief"],
        format!(
            "# AAA-1: Fix login\n\nBody\n\n## Acceptance criteria\n- Given a, When b, Then c\n\nBranch: aaa-1-fix-login\nIssue: {}",
            body["url"].as_str().unwrap()
        )
    );
    Ok(())
}

#[laravel::test]
async fn omits_the_description_block_when_there_is_none(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    for (index, description) in [None, Some(""), Some("  \n ")].into_iter().enumerate() {
        let number = index + 1;
        let mut issue = prepare(&a, number, "Todo", |_| {}).await;
        if let Some(description) = description {
            update!(issue {
                description: description
            })
            .await?;
        }
        let identifier = format!("AAA-{number}");

        let body = payload(&call_tool(&app, &a.user, "issues-start", json!({ "identifier": identifier })).await);

        assert_eq!(
            body["brief"],
            format!(
                "# {identifier}: Fix login\n\nBranch: aaa-{number}-fix-login\nIssue: {}",
                body["url"].as_str().unwrap()
            ),
            "{description:?}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn errors_when_the_team_has_no_started_state_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = prepare(&a, 1, "Todo", |_| {}).await;
    let started_id = state(&a, "In Progress").id;
    laravel::db::query!("DELETE FROM workflow_states WHERE id = {started_id}")
        .update()
        .await?;

    let result = call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await;

    assert_eq!(error_text(&result), "Team 'AAA' has no started state.");
    let stored = reload(&ws, issue.id).await?;
    assert_eq!(stored.workflow_state_id, state(&a, "Todo").id);
    assert_eq!((stored.assignee_user_id, stored.git_branch_name), (None, None));
    Ok(())
}

#[laravel::test]
async fn answers_not_found_for_another_workspaces_identifier_and_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws_b = b.door().await?;
    let foreign = prepare(&b, 1, "Todo", |_| {}).await;

    let result = call_tool(&app, &a.user, "issues-start", json!({ "identifier": "BBB-1" })).await;

    assert!(error_text(&result).starts_with("Team 'BBB' not found"), "{result}");
    let stored = reload(&ws_b, foreign.id).await?;
    assert_eq!(stored.workflow_state_id, state(&b, "Todo").id);
    assert_eq!((stored.assignee_user_id, stored.git_branch_name), (None, None));
    Ok(())
}

#[laravel::test]
async fn refuses_to_start_an_archived_issue_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mut issue = prepare(&a, 1, "Todo", |_| {}).await;
    update!(issue {
        archived_at: laravel::now()
    })
    .await?;

    let result = call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await;

    assert_eq!(
        error_text(&result),
        "AAA-1 is archived. Unarchive it before starting work."
    );
    let stored = reload(&ws, issue.id).await?;
    assert_eq!(stored.workflow_state_id, state(&a, "Todo").id);
    assert_eq!((stored.assignee_user_id, stored.git_branch_name), (None, None));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// issues-start: beyond PHP's tests

/// PHP's `started_at ??= now()`: a stamp the issue already has is kept when it is started again.
#[laravel::test]
async fn keeps_the_started_at_an_issue_already_has(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mut issue = prepare(&a, 1, "Todo", |_| {}).await;
    let earlier = "2025-12-01T08:00:00Z".parse::<laravel::time::Timestamp>().unwrap();
    update!(issue { started_at: earlier }).await?;

    call_tool(&app, &a.user, "issues-start", json!({ "identifier": "AAA-1" })).await;

    assert_eq!(reload(&ws, issue.id).await?.started_at, Some(earlier));
    Ok(())
}

/// The move, the assignment, the stamp, the branch and the activity are one transaction. The
/// activity cannot fail for a real caller, so the write is called with an actor who is not a member
/// of the workspace but is already the issue's (stale) assignee: the door does not re-check an
/// unchanged assignee, writes the move, and refuses the activity row for the non-member after it.
#[laravel::test]
async fn a_start_that_fails_after_the_write_leaves_nothing(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let stranger = User::factory().create().await?;
    let mut issue = prepare(&a, 1, "Todo", |_| {}).await;
    update!(issue {
        assignee_user_id: stranger.id
    })
    .await?;
    let before = (reload(&ws, issue.id).await?, activity_count(&ws).await?);

    let started = state(&a, "In Progress");
    let failed = write_start(&ws, &issue, Some(started), "AAA-1", stranger.id).await;

    assert!(failed.is_err(), "the activity row of a non-member is refused");
    let stored = reload(&ws, issue.id).await?;
    assert_eq!(
        stored.workflow_state_id, before.0.workflow_state_id,
        "the move is undone"
    );
    assert_eq!(stored.started_at, before.0.started_at, "the stamp is undone");
    assert_eq!(stored.git_branch_name, before.0.git_branch_name, "the branch is undone");
    assert_eq!(activity_count(&ws).await?, before.1);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// issues-archive and issues-delete

#[laravel::test]
async fn archive_and_unarchive_leave_their_trail(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let before = activity_count(&ws).await?;
    let id = a.issues[0].id;

    let archived = payload(&call_tool(&app, &a.user, "issues-archive", json!({ "identifier": "aaa-1" })).await);
    assert_eq!(
        (&archived["identifier"], &archived["archived"]),
        (&json!("AAA-1"), &json!(true))
    );
    assert!(reload(&ws, id).await?.archived_at.is_some());

    let back = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-archive",
            json!({ "identifier": "AAA-1", "unarchive": true }),
        )
        .await,
    );
    assert_eq!(
        (&back["identifier"], &back["archived"]),
        (&json!("AAA-1"), &json!(false))
    );
    assert_eq!(reload(&ws, id).await?.archived_at, None);

    assert_eq!(
        activity_count(&ws).await?,
        before + 2,
        "as the web route: PHP's tool records none (D14, changed by D138)"
    );
    Ok(())
}

#[laravel::test]
async fn delete_is_a_soft_delete_with_no_activity(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let before = activity_count(&ws).await?;
    let id = a.issues[0].id;

    let body = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-delete",
            json!({ "identifier": "aaa-1", "confirm": true }),
        )
        .await,
    );

    assert_eq!((&body["identifier"], &body["deleted"]), (&json!("AAA-1"), &json!(true)));
    assert!(reload(&ws, id).await?.deleted_at.is_some(), "the row stays, trashed");
    assert!(ws.query::<Issue>().filter(Issue::id.eq(id)).first().await?.is_none());
    assert_eq!(activity_count(&ws).await?, before);
    Ok(())
}

#[laravel::test]
async fn an_unconfirmed_delete_changes_nothing(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let id = a.issues[0].id;

    for confirm in [json!(false), json!(0), json!("true"), Value::Null] {
        let result = call_tool(
            &app,
            &a.user,
            "issues-delete",
            json!({ "identifier": "AAA-1", "confirm": confirm }),
        )
        .await;
        assert_eq!(result["isError"], true, "{confirm}");
        assert_eq!(reload(&ws, id).await?.deleted_at, None, "{confirm}");
    }
    let missing = call_tool(&app, &a.user, "issues-delete", json!({ "identifier": "AAA-1" })).await;
    assert!(error_text(&missing).starts_with("Nothing has been deleted. AAA-1"));
    assert_eq!(reload(&ws, id).await?.deleted_at, None);
    Ok(())
}

/// After a delete the door hides every row owned through the issue (addendum, door 2): its
/// comments and its relations, from either side. They stay in the table: `query_with_trashed` is
/// the explicit opt-in that still sees the issue, and `force_delete` would judge them.
#[laravel::test]
async fn a_deleted_issue_hides_its_comments_and_relations(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let (doomed, other) = (&a.issues[0], &a.issues[1]);
    create!(Comment::factory() { issue_id: doomed.id, user_id: a.user.id, body: "a note" }).await?;
    create!(Comment::factory() { issue_id: other.id, user_id: a.user.id, body: "kept" }).await?;
    create!(IssueRelation::factory() {
        source_issue_id: doomed.id,
        target_issue_id: other.id,
        kind: "blocks",
        created_by_user_id: a.user.id,
    })
    .await?;
    assert_eq!(ws.query::<Comment>().count().await?, 2);
    assert_eq!(ws.query::<IssueRelation>().count().await?, 1);

    call_tool(
        &app,
        &a.user,
        "issues-delete",
        json!({ "identifier": "AAA-1", "confirm": true }),
    )
    .await;

    let comments = ws.query::<Comment>().pluck(Comment::body).await?;
    assert_eq!(comments, ["kept"], "the comment of the trashed issue is out of reach");
    assert_eq!(
        ws.query::<IssueRelation>().count().await?,
        0,
        "a relation with a trashed end is hidden from either side"
    );
    // The explicit opt-in sees the rows the delete left in place.
    assert_eq!(ws.query_with_trashed::<Comment>().count().await?, 2);
    // And the issue answers like a nonexistent one to every tool.
    let comment = call_tool(
        &app,
        &a.user,
        "issues-comment",
        json!({ "identifier": "AAA-1", "body": "late" }),
    )
    .await;
    assert_eq!(error_text(&comment), "Issue AAA-1 not found.");
    assert_eq!(
        ws.query_with_trashed::<Comment>().count().await?,
        2,
        "nothing was written"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// issues-comment

#[laravel::test]
async fn a_comment_is_stored_exactly_as_sent(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let before = activity_count(&ws).await?;
    // Markdown, markup and a mention: PHP sanitises, trims and resolves none of them.
    let body = "  # Title\n\n<script>alert(1)</script> <b>raw</b> @someone\n";

    let result = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-comment",
            json!({ "identifier": "aaa-2", "body": body }),
        )
        .await,
    );

    assert_eq!(result["identifier"], "AAA-2");
    let comments = ws.query::<Comment>().get().await?;
    assert_eq!(comments.len(), 1);
    let comment = &comments[0];
    assert_eq!(comment.id, result["comment_id"].as_u64().unwrap());
    assert_eq!(comment.body, body);
    assert_eq!(
        (comment.issue_id, comment.user_id, comment.parent_comment_id),
        (a.issues[1].id, a.user.id, None)
    );
    assert_eq!(activity_count(&ws).await?, before, "PHP's tool records no activity");
    Ok(())
}

#[laravel::test]
async fn a_comment_on_another_workspaces_issue_creates_nothing(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let (ws_a, ws_b) = (a.door().await?, b.door().await?);

    let foreign = call_tool(
        &app,
        &a.user,
        "issues-comment",
        json!({ "identifier": "BBB-1", "body": "hi" }),
    )
    .await;
    let unknown = call_tool(
        &app,
        &a.user,
        "issues-comment",
        json!({ "identifier": "ZZZ-1", "body": "hi" }),
    )
    .await;

    assert_eq!(error_text(&foreign).replace("BBB", "ZZZ"), error_text(&unknown));
    assert_eq!(ws_a.query::<Comment>().count().await?, 0);
    assert_eq!(ws_b.query::<Comment>().count().await?, 0);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// labels-ensure: PHP's IssuesLabelsTest

async fn labels_of(ws: &CurrentWorkspace, team: &Team) -> laravel::Result<Vec<Label>> {
    ws.query::<Label>()
        .filter(Label::team_id.eq(team.id))
        .order_by(Label::id)
        .get()
        .await
}

#[laravel::test]
async fn creates_only_the_missing_labels_with_labels_ensure(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    create!(Label::factory() { team: &a.team, name: "Bug", color: "#ef4444" }).await?;

    let body = payload(
        &call_tool(
            &app,
            &a.user,
            "labels-ensure",
            json!({ "team_key": "AAA", "labels": ["bug", "chore", "spike"], "color": "#22c55e" }),
        )
        .await,
    );

    assert_eq!(body["created"], json!(["chore", "spike"]));
    assert_eq!(body["existing"], json!(["Bug"]));
    let labels = labels_of(&ws, &a.team).await?;
    assert_eq!(labels.len(), 3);
    let chore = labels.iter().find(|label| label.name == "chore").unwrap();
    assert_eq!(chore.color, "#22c55e");
    let bug = labels.iter().find(|label| label.name == "Bug").unwrap();
    assert_eq!(bug.color, "#ef4444", "an existing label keeps its colour");
    Ok(())
}

#[laravel::test]
async fn is_idempotent_when_labels_ensure_runs_twice(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let ensure = || {
        call_tool(
            &app,
            &a.user,
            "labels-ensure",
            json!({ "team_key": "AAA", "labels": ["docs"] }),
        )
    };

    ensure().await;
    let body = payload(&ensure().await);

    assert_eq!(body["created"], json!([]));
    assert_eq!(body["existing"], json!(["docs"]));
    assert_eq!(labels_of(&ws, &a.team).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn issues_create_matches_existing_labels_case_insensitively(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let mut team = a.team.clone();
    update!(team { issue_counter: 3_u64 }).await?;
    create!(Label::factory() { team: &a.team, name: "Bug", color: "#ef4444" }).await?;

    let body = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-create",
            json!({
                "team_key": "AAA",
                "title": "case",
                "labels": ["BUG"],
                "acceptance_criteria": ["Given a signed-in user, When they submit the form, Then the issue is created."],
                "skip_plan": true,
            }),
        )
        .await,
    );

    assert_eq!(body["labels_applied"], json!(["Bug"]));
    assert_eq!(body["labels_unknown"], json!([]));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// labels-ensure: beyond PHP's tests

/// The unique key `labels_team_id_name_unique` is over `utf8mb4_unicode_ci`, which ignores accents;
/// PHP's matching does not. `Cafe` after `Café` is one label to the database: PHP's insert would be
/// a 500, the port reports the stored one as existing and creates nothing.
#[laravel::test]
async fn a_name_the_collation_calls_the_same_is_an_existing_label(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    call_tool(
        &app,
        &a.user,
        "labels-ensure",
        json!({ "team_key": "AAA", "labels": ["Café"] }),
    )
    .await;

    let body = payload(
        &call_tool(
            &app,
            &a.user,
            "labels-ensure",
            json!({ "team_key": "AAA", "labels": ["Cafe", "CAFÉ", "cafe "] }),
        )
        .await,
    );

    assert_eq!(body, json!({ "team_key": "AAA", "created": [], "existing": ["Café"] }));
    assert_eq!(labels_of(&ws, &a.team).await?.len(), 1);
    Ok(())
}

/// A name PHP's rule calls different from the other team's is created per team: the same name on
/// two teams of one workspace is two labels.
#[laravel::test]
async fn labels_are_per_team(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let other = create!(Team::factory() { workspace: &a.workspace, key: "ZED", name: "Other" }).await?;
    create!(Label::factory() { team: &a.team, name: "shared" }).await?;

    let body = payload(
        &call_tool(
            &app,
            &a.user,
            "labels-ensure",
            json!({ "team_key": "zed", "labels": ["Shared"] }),
        )
        .await,
    );

    assert_eq!(
        body,
        json!({ "team_key": "ZED", "created": ["Shared"], "existing": [] })
    );
    assert_eq!(labels_of(&ws, &other).await?.len(), 1);
    assert_eq!(labels_of(&ws, &a.team).await?.len(), 1);
    Ok(())
}

/// PHP has no transaction here: a failure at the third label leaves the first two. The port's
/// find-or-create is one transaction (deviation): a name the column refuses, after two that fit,
/// leaves no label at all. The tool validates 64 characters, so the write is called directly with
/// a name over the `varchar(255)` column.
#[laravel::test]
async fn a_labels_ensure_that_fails_midway_creates_none(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    let names = ["first".to_owned(), "second".to_owned(), "x".repeat(300)];
    let failed = ensure_labels(&ws, &a.team, &names, "#64748b").await;

    assert!(failed.is_err());
    assert_eq!(labels_of(&ws, &a.team).await?.len(), 0, "nothing was created");
    Ok(())
}

/// Two identical calls at once create one label (D18: the team row is locked before the lookup,
/// and the unique key is the backstop). The test harness pins every query of a test to one
/// connection, so the calls interleave here but cannot block each other on the row lock; the
/// cross-connection part is InnoDB's `SELECT .. FOR UPDATE`, which `ws.lock` issues (rule 7).
#[laravel::test]
async fn two_identical_calls_create_one_label(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let arguments = json!({ "team_key": "AAA", "labels": ["Race", "race", "Other"] });

    let (first, second) = tokio::join!(
        call_tool(&app, &a.user, "labels-ensure", arguments.clone()),
        call_tool(&app, &a.user, "labels-ensure", arguments.clone()),
    );

    let (first, second) = (payload(&first), payload(&second));
    let mut created: Vec<&Value> = [&first, &second]
        .iter()
        .flat_map(|body| body["created"].as_array().unwrap())
        .collect();
    created.sort_by_key(|name| name.as_str().unwrap().to_owned());
    assert_eq!(created, [&json!("Other"), &json!("Race")], "each label is created once");
    assert_eq!(labels_of(&ws, &a.team).await?.len(), 2);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Roles: PHP lets any member, a guest included, call all five tools (decision D1)

#[laravel::test]
async fn every_role_may_call_the_five_tools(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mut next = 10_u64;

    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            a.user.clone()
        } else {
            let user = User::factory().create().await?;
            join(&a.workspace, &user, role).await?;
            user
        };
        let mut numbers = Vec::new();
        for _ in 0..2 {
            next += 1;
            let issue = Issue::factory()
                .in_team(&a.team, state(&a, "Todo"), &a.user)
                .create()
                .number(next)
                .title(format!("{role} {next}"))
                .await?;
            numbers.push((issue.id, format!("AAA-{next}")));
        }
        let (live, doomed) = (&numbers[0], &numbers[1]);

        let started = call_tool(&app, &user, "issues-start", json!({ "identifier": live.1 })).await;
        assert_eq!(payload(&started)["assignee"]["id"], user.id, "{role}");
        let commented = call_tool(
            &app,
            &user,
            "issues-comment",
            json!({ "identifier": live.1, "body": role }),
        )
        .await;
        assert!(payload(&commented)["comment_id"].is_u64(), "{role}: {commented}");
        let archived = call_tool(&app, &user, "issues-archive", json!({ "identifier": live.1 })).await;
        assert_eq!(payload(&archived)["archived"], true, "{role}");
        let ensured = call_tool(
            &app,
            &user,
            "labels-ensure",
            json!({ "team_key": "AAA", "labels": [format!("by-{role}")] }),
        )
        .await;
        assert_eq!(payload(&ensured)["created"], json!([format!("by-{role}")]), "{role}");
        let deleted = call_tool(
            &app,
            &user,
            "issues-delete",
            json!({ "identifier": doomed.1, "confirm": true }),
        )
        .await;
        if role == "guest" {
            assert_eq!(error_text(&deleted), "Los invitados no pueden hacer esto.");
        } else {
            assert_eq!(payload(&deleted)["deleted"], true, "{role}");
        }

        assert!(reload(&ws, live.0).await?.archived_at.is_some(), "{role}");
        assert_eq!(
            reload(&ws, doomed.0).await?.deleted_at.is_some(),
            role != "guest",
            "{role}"
        );
    }
    Ok(())
}

/// A call as a user who belongs to no workspace gets the tools' fixed texts, and writes nothing.
#[laravel::test]
async fn a_caller_without_a_workspace_writes_nothing(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let loner = User::factory().create().await?;

    for (tool, arguments, answer) in [
        (
            "issues-start",
            json!({ "identifier": "AAA-1" }),
            "You do not belong to any workspace.",
        ),
        (
            "issues-archive",
            json!({ "identifier": "AAA-1" }),
            "You do not belong to any workspace.",
        ),
        (
            "issues-delete",
            json!({ "identifier": "AAA-1", "confirm": true }),
            "You do not belong to any workspace.",
        ),
        (
            "issues-comment",
            json!({ "identifier": "AAA-1", "body": "x" }),
            "You do not belong to any workspace.",
        ),
        (
            "labels-ensure",
            json!({ "team_key": "AAA", "labels": ["x"] }),
            "You do not belong to any workspace.",
        ),
    ] {
        let reply = call(&app, &loner, tool, arguments).await;
        assert_eq!(error_text(&reply["result"]), answer, "{tool}");
    }
    let issue = reload(&ws, a.issues[0].id).await?;
    assert_eq!((issue.archived_at, issue.deleted_at), (None, None));
    assert_eq!(ws.query::<Comment>().count().await?, 0);
    assert_eq!(ws.query::<Label>().count().await?, 0);
    Ok(())
}

/// Two starts at once: both decided "startable" from the row they read before the lock, and the
/// loser's lock returns the row the winner wrote. The write re-checks on the locked row, so the loser
/// does what a sequential second call does: no move, no takeover of the assignee, no second activity
/// row, `changed: false`. The single-connection harness cannot interleave two requests, so the
/// loser is simulated by calling the write with the row read before the winner's commit (`stale`).
#[laravel::test]
async fn a_start_that_lost_a_race_to_another_start_changes_nothing(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let colleague = User::factory().create().await?;
    join(&a.workspace, &colleague, "member").await?;
    let stale = prepare(&a, 1, "Todo", |_| {}).await;
    let started = state(&a, "In Progress");
    // The winner: the caller's own call, through the tool.
    let mut winner = stale.clone();
    update!(winner {
        workflow_state_id: started.id,
        assignee_user_id: colleague.id,
        started_at: laravel::now(),
    })
    .await?;
    let before = (reload(&ws, stale.id).await?, activity_kinds(&ws, stale.id).await?);

    let outcome = write_start(&ws, &stale, Some(started), "AAA-1", a.user.id).await?;

    let Start::Written { issue, changed } = outcome else {
        panic!("a start that is still allowed is not refused");
    };
    assert!(!changed, "what a sequential second call answers");
    assert_eq!(issue.assignee_user_id, Some(colleague.id), "no takeover");
    let stored = reload(&ws, stale.id).await?;
    assert_eq!(stored.assignee_user_id, Some(colleague.id));
    assert_eq!(stored.started_at, before.0.started_at);
    assert_eq!(activity_kinds(&ws, stale.id).await?, before.1, "no second activity row");
    Ok(())
}

/// A start that loses to an archive answers as the start of an archived issue does, and writes nothing.
#[laravel::test]
async fn a_start_that_lost_a_race_to_an_archive_is_refused(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let stale = prepare(&a, 1, "Todo", |_| {}).await;
    let mut archiving = stale.clone();
    update!(archiving {
        archived_at: laravel::now()
    })
    .await?;
    let before = (reload(&ws, stale.id).await?, activity_kinds(&ws, stale.id).await?);

    let outcome = write_start(&ws, &stale, Some(state(&a, "In Progress")), "AAA-1", a.user.id).await?;

    assert!(matches!(outcome, Start::Archived));
    let stored = reload(&ws, stale.id).await?;
    assert_eq!(stored.workflow_state_id, before.0.workflow_state_id);
    assert_eq!(stored.assignee_user_id, None);
    assert_eq!(stored.git_branch_name, None, "not even the branch");
    assert_eq!(activity_kinds(&ws, stale.id).await?, before.1);
    Ok(())
}

/// The URL in the answer and the brief is the configured `APP_URL`, never the request's `Host`.
#[laravel::test]
async fn the_start_url_comes_from_the_configuration_not_the_host(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    prepare(&a, 1, "Todo", |_| {}).await;
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "issues-start", "arguments": { "identifier": "AAA-1" } },
    });

    let response = app
        .post("/mcp")
        .acting_as(&a.user)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .header("host", "evil.test")
        .body(body.to_string())
        .await;

    let reply: Value = response.json();
    let answer = payload(&reply["result"]);
    let configured = laravel::config().app.url.trim_end_matches('/').to_owned();
    let expected = format!("{configured}/issues/AAA-1");
    assert_eq!(answer["url"], expected);
    assert!(
        answer["brief"]
            .as_str()
            .unwrap()
            .ends_with(&format!("Issue: {expected}"))
    );
    assert!(!reply.to_string().contains("evil.test"), "{reply}");
    Ok(())
}
