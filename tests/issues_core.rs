//! The shared issue rules the web handlers and the MCP tools both call: identifier resolution
//! (PHP's `resolveIssue`), `Issue::saving`'s milestone rule and the state-type timestamps; and
//! (task 3.1) the seams projects and cycles reuse, pinned before the duplicated helpers were merged:
//! number encoding, priority names, member lookups, the MCP issue lookup texts, uploads and plan
//! versions. Each of those tests names every caller of one helper.

mod support;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::issues::identifier::{IssueNotFound, resolve};
use app::modules::issues::milestone;
use app::modules::issues::models::{Issue, IssueActivity, IssueResource};
use app::modules::issues::transitions::{StateStamps, stamps};
use app::modules::media::files::{self, Mediable, path_of};
use app::modules::media::models::{ISSUE_RESOURCE_MEDIA, Media};
use app::modules::plans::attach::{PlanDraft, Planable, attach_issue_plan, attach_plan, current_plan};
use app::modules::plans::models::{ISSUE_PLANABLE, PROJECT_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label};
use app::modules::workspaces::models::WorkspaceMember;
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, payload};
use support::{WsFixture, join, two_workspaces};

// ---------------------------------------------------------------------------------------------
// Identifier

#[laravel::test]
async fn identifier_resolves_case_insensitively_to_team_and_issue(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    for identifier in ["AAA-2", "aaa-2", "aAa-2", "AAA-2\n"] {
        let (team, issue) = resolve(&ws, identifier).await?.expect(identifier);
        assert_eq!((team.id, issue.id), (a.team.id, a.issues[1].id), "{identifier}");
    }
    Ok(())
}

#[laravel::test]
async fn identifier_failures_carry_php_messages(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    for (identifier, expected, message) in [
        ("nonsense", IssueNotFound::Invalid, "Invalid issue identifier."),
        ("AAA", IssueNotFound::Invalid, "Invalid issue identifier."),
        ("AAA-1-2", IssueNotFound::Invalid, "Invalid issue identifier."),
        ("ZZZ-1", IssueNotFound::Team, "Team not found."),
        ("AAA-99", IssueNotFound::Issue, "Issue not found."),
        ("AAA-99999999999999999999", IssueNotFound::Issue, "Issue not found."),
    ] {
        let error = resolve(&ws, identifier).await?.unwrap_err();
        assert_eq!(error, expected, "{identifier}");
        assert_eq!(error.to_string(), message);
    }
    Ok(())
}

#[laravel::test]
async fn a_trashed_issue_is_not_found(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    ws.trash(&a.issues[0]).await?;

    assert_eq!(resolve(&ws, "AAA-1").await?.unwrap_err(), IssueNotFound::Issue);
    assert!(resolve(&ws, "AAA-2").await?.is_ok());
    Ok(())
}

#[laravel::test]
async fn leak_identifier_of_another_workspace_is_an_unknown_team(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws = a.door().await?;

    let foreign = resolve(&ws, "BBB-1").await?.unwrap_err();
    let unknown = resolve(&ws, "QQQ-1").await?.unwrap_err();

    assert_eq!(foreign, unknown);
    assert_eq!(foreign, IssueNotFound::Team);
    assert!(
        resolve(&b.door().await?, "BBB-1").await?.is_ok(),
        "B still resolves its own"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// `Issue::saving`: a milestone belongs to the issue's project

struct Projects {
    p1: Project,
    m1: ProjectMilestone,
    p2: Project,
    m2: ProjectMilestone,
}

async fn projects(a: &support::WsFixture) -> laravel::Result<Projects> {
    let p1 = create!(Project::factory() { workspace: &a.workspace }).await?;
    let m1 = create!(ProjectMilestone::factory() { project: &p1 }).await?;
    let p2 = create!(Project::factory() { workspace: &a.workspace }).await?;
    let m2 = create!(ProjectMilestone::factory() { project: &p2 }).await?;
    Ok(Projects { p1, m1, p2, m2 })
}

/// The five cases of PHP's rule, on create (`previous: None`) and on update.
#[laravel::test]
async fn milestone_rule_five_cases(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let p = projects(&a).await?;
    let issue = &a.issues[0];

    // no milestone: nothing to check
    assert_eq!(milestone::effective(&ws, None, Some(p.p1.id), None).await?, None);
    // the milestone of the project: kept
    assert_eq!(
        milestone::effective(&ws, None, Some(p.p1.id), Some(p.m1.id)).await?,
        Some(p.m1.id)
    );
    // a milestone of another project: nulled
    assert_eq!(
        milestone::effective(&ws, None, Some(p.p1.id), Some(p.m2.id)).await?,
        None
    );
    // no project at all: nulled
    assert_eq!(milestone::effective(&ws, None, None, Some(p.m1.id)).await?, None);
    // unchanged pair (`isDirty` false): left alone, even when it is stale
    let mut stale = issue.clone();
    stale.project_id = Some(p.p1.id);
    stale.project_milestone_id = Some(p.m2.id);
    assert_eq!(
        milestone::effective(&ws, Some(&stale), Some(p.p1.id), Some(p.m2.id)).await?,
        Some(p.m2.id)
    );
    Ok(())
}

#[laravel::test]
async fn milestone_rule_on_update_follows_the_new_project(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let p = projects(&a).await?;
    let mut issue = a.issues[0].clone();
    issue.project_id = Some(p.p1.id);
    issue.project_milestone_id = Some(p.m1.id);

    // moving to another project drops the milestone it does not belong to
    assert_eq!(
        milestone::effective(&ws, Some(&issue), Some(p.p2.id), Some(p.m1.id)).await?,
        None
    );
    // moving the milestone along with the project keeps it
    assert_eq!(
        milestone::effective(&ws, Some(&issue), Some(p.p2.id), Some(p.m2.id)).await?,
        Some(p.m2.id)
    );
    // clearing the project drops it
    assert_eq!(
        milestone::effective(&ws, Some(&issue), None, Some(p.m1.id)).await?,
        None
    );
    // clearing the milestone stays cleared
    assert_eq!(
        milestone::effective(&ws, Some(&issue), Some(p.p1.id), None).await?,
        None
    );
    Ok(())
}

#[laravel::test]
async fn leak_milestone_of_another_workspace_is_nulled(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let a_project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project }).await?;

    assert_eq!(
        milestone::effective(&ws, None, Some(a_project.id), Some(b_milestone.id)).await?,
        None
    );
    assert_eq!(
        milestone::effective(&ws, None, Some(b_project.id), Some(b_milestone.id)).await?,
        None,
        "not even with B's project"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// State-type timestamps

#[laravel::test]
async fn state_types_stamp_their_timestamp(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let fresh = a.issues[0].clone();
    let mut started = fresh.clone();
    started.started_at = Some(laravel::now().into());

    let on_start = stamps("started", &fresh);
    assert!(on_start.started_at.is_some() && on_start.completed_at.is_none() && on_start.canceled_at.is_none());
    assert_eq!(
        stamps("started", &started),
        StateStamps::default(),
        "started_at is set once"
    );

    let done = stamps("completed", &started);
    assert!(done.completed_at.is_some() && done.started_at.is_none() && done.canceled_at.is_none());
    let canceled = stamps("canceled", &fresh);
    assert!(canceled.canceled_at.is_some() && canceled.started_at.is_none() && canceled.completed_at.is_none());

    for other in ["triage", "backlog", "unstarted", "anything"] {
        assert_eq!(stamps(other, &fresh), StateStamps::default(), "{other}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Task 3.1: the shared core's seams

async fn props_of(app: &Application, user: &User, uri: &str) -> Value {
    let response = app.get(uri).acting_as(user).await;
    response.assert_ok();
    Value::Object(response.assert_inertia().page().props.clone())
}

async fn issue_numbered(a: &WsFixture, number: u64) -> laravel::Result<Issue> {
    Issue::factory()
        .in_team(&a.team, &a.states[1], &a.user)
        .create()
        .number(number)
        .title(format!("AAA-{number}"))
        .await
}

// ---------------------------------------------------------------------------------------------
// php_number: the issue page and `issues-get`

#[laravel::test]
async fn whole_estimates_are_encoded_like_php_on_the_page_and_in_issues_get(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let cases: [(u64, f64); 3] = [(10, 3.0), (11, 2e15), (12, 9_007_199_254_740_993_f64)];
    for (number, estimate) in cases {
        Issue::factory()
            .in_team(&a.team, &a.states[1], &a.user)
            .create()
            .number(number)
            .title(format!("AAA-{number}"))
            .estimate(estimate)
            .await?;
    }

    let page = |number: u64| {
        let app = &app;
        let user = &a.user;
        async move { props_of(app, user, &format!("/issues/AAA-{number}")).await["issue"]["estimate"].clone() }
    };
    let tool = |number: u64| {
        let app = &app;
        let user = &a.user;
        async move {
            payload(
                &call_tool(
                    app,
                    user,
                    "issues-get",
                    json!({ "identifier": format!("AAA-{number}") }),
                )
                .await,
            )["estimate"]
                .clone()
        }
    };

    assert_eq!(page(10).await, json!(3_i64));
    assert_eq!(tool(10).await, json!(3_i64));
    // One rule since D56: a whole float below 1e17 is an integer on both.
    assert_eq!(page(11).await, json!(2_000_000_000_000_000_i64));
    assert_eq!(tool(11).await, json!(2_000_000_000_000_000_i64));
    assert_eq!(page(12).await, json!(9_007_199_254_740_992_i64));
    assert_eq!(tool(12).await, json!(9_007_199_254_740_992_i64));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Priority names: one table, each caller with PHP's own fallback

#[laravel::test]
async fn an_unknown_stored_priority_keeps_each_callers_php_fallback(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    Issue::factory()
        .in_team(&a.team, &a.states[1], &a.user)
        .create()
        .number(10_u64)
        .title("odd priority")
        .priority(7_u8)
        .await?;

    // The issue page and its preview: "No priority".
    let props = props_of(&app, &a.user, "/issues/AAA-10").await;
    assert_eq!(props["issue"]["priority_label"], "No priority");
    let preview = app
        .get("/issues/AAA-10/preview")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .await;
    preview.assert_ok();
    assert_eq!(preview.json()["priority_label"], "No priority");

    // The board shape (`board-issue`) and `issues-get`: no label.
    let board = payload(&call_tool(&app, &a.user, "board-issue", json!({ "identifier": "AAA-10" })).await);
    assert_eq!(board["priority"], json!({ "value": 7, "label": null }));
    let got = payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": "AAA-10" })).await);
    assert_eq!(got["priority"], Value::Null);

    // The activity row of a change away from it: "—".
    app.patch("/issues/AAA-10")
        .acting_as(&a.user)
        .form([("priority", "1")])
        .await
        .assert_redirect();
    let row = IssueActivity::query()
        .filter(IssueActivity::kind.eq("priority_changed"))
        .first()
        .await?
        .expect("a priority_changed row");
    assert_eq!(
        row.payload,
        Some(json!({ "from": 7, "from_label": "—", "to": 1, "to_label": "Urgent" }))
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Member lookups: a user who left is shown by none of them

#[laravel::test]
async fn a_member_who_left_is_null_on_every_page_and_tool(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let leaver = User::factory().create().await?;
    join(&a.workspace, &leaver, "member").await?;
    // Assigned to the leaver, so the issue lists and pages name them; created by the leaver and
    // assigned to the owner, so the owner's inbox names them (the feed reads the activity).
    Issue::factory()
        .in_team(&a.team, &a.states[1], &a.user)
        .create()
        .number(10_u64)
        .title("assigned to the leaver")
        .assignee_user_id(leaver.id)
        .await?;
    Issue::factory()
        .in_team(&a.team, &a.states[1], &leaver)
        .create()
        .number(11_u64)
        .title("created by the leaver")
        .assignee_user_id(a.user.id)
        .await?;
    let created = Issue::query()
        .filter(Issue::title.eq("created by the leaver"))
        .first_or_fail()
        .await?;
    create!(IssueActivity::factory() { issue_id: created.id, kind: "created", actor_user_id: leaver.id }).await?;

    // While a member, every loader shows them; once gone, none does.
    let before = shown_people(&app, &a.user).await;
    for (place, person) in &before {
        assert!(!person.is_null(), "{place} shows the member: {person}");
    }

    WorkspaceMember::query()
        .filter(WorkspaceMember::workspace_id.eq(a.workspace.id) & WorkspaceMember::user_id.eq(leaver.id))
        .delete()
        .await?;

    for (place, person) in shown_people(&app, &a.user).await {
        assert_eq!(person, Value::Null, "{place}");
    }
    Ok(())
}

/// Where each member loader shows the leaver: `detail::members_by_id` (page, preview),
/// `inbox::members` (feed), `board::member_users` (issue list, `board-issue`, `issues-get`).
async fn shown_people(app: &Application, user: &User) -> Vec<(&'static str, Value)> {
    let page = props_of(app, user, "/issues/AAA-10").await;
    let created = props_of(app, user, "/issues/AAA-11").await;
    let preview = app
        .get("/issues/AAA-10/preview")
        .acting_as(user)
        .header("accept", "application/json")
        .await
        .json();
    let inbox = props_of(app, user, "/inbox").await;
    let assigned = inbox["feed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["issue"]["identifier"] == "AAA-11")
        .expect("the entry of the leaver's issue")["actor"]
        .clone();
    let index = props_of(app, user, "/issues").await;
    let row = index["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["identifier"] == "AAA-10")
        .expect("AAA-10 is listed")["assignee"]
        .clone();
    let board = payload(&call_tool(app, user, "board-issue", json!({ "identifier": "AAA-10" })).await);
    let got = payload(&call_tool(app, user, "issues-get", json!({ "identifier": "AAA-10" })).await);
    vec![
        ("page assignee", page["issue"]["assignee"].clone()),
        ("page creator", created["issue"]["creator"].clone()),
        ("preview assignee", preview["assignee"].clone()),
        ("inbox actor", assigned),
        ("index assignee", row),
        ("board-issue assignee", board["assignee"].clone()),
        ("issues-get assignee", got["assignee"].clone()),
    ]
}

// ---------------------------------------------------------------------------------------------
// The MCP issue lookup texts

#[laravel::test]
async fn the_issue_tools_name_an_unknown_team_and_issue_the_same_way(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let cases = [
        ("issues-get", json!({})),
        ("issues-update", json!({ "skip_plan": true, "title": "x" })),
        ("issues-transition", json!({ "to": "Todo" })),
    ];
    for (tool, extra) in cases {
        let with = |identifier: &str| {
            let mut arguments = extra.clone();
            arguments["identifier"] = json!(identifier);
            arguments
        };
        // Another workspace's key answers like an unknown one.
        for (identifier, expected) in [
            ("ZZZ-1", "Team 'ZZZ' not found."),
            ("bbb-1", "Team 'BBB' not found."),
            ("aaa-99", "Issue aaa-99 not found."),
            ("AAA-0099", "Issue AAA-0099 not found."),
        ] {
            let result = call_tool(&app, &a.user, tool, with(identifier)).await;
            assert_eq!(error_text(&result), expected, "{tool} {identifier}");
        }
    }
    let _ = b;

    // `issues-transition` looks the state up between the team and the issue, as PHP does.
    let result = call_tool(
        &app,
        &a.user,
        "issues-transition",
        json!({ "identifier": "AAA-99", "to": "Nope" }),
    )
    .await;
    assert!(
        error_text(&result).starts_with("State 'Nope' not found. Available: "),
        "{result}"
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Uploads and plans

#[laravel::test]
async fn an_upload_is_stored_under_its_media_id_with_a_generated_name(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (a, _b) = two_workspaces(&app).await?;
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89".to_vec();
    app.post("/issues/AAA-1/resources")
        .acting_as(&a.user)
        .attach("file", Attachment::from_data(png, "diagram.png"))
        .form([("type", "file")])
        .header("accept", "application/json")
        .await
        .assert_redirect();

    let resource = IssueResource::query().first().await?.expect("a resource");
    assert_eq!(
        (resource.kind.as_str(), resource.name.as_str()),
        ("file", "diagram.png")
    );
    let media = Media::query().first().await?.expect("a media row");
    assert_eq!(media.model_type, ISSUE_RESOURCE_MEDIA);
    assert_eq!(media.model_id, resource.id);
    assert_eq!(
        (media.collection_name.as_str(), media.disk.as_str(), media.order_column),
        ("attachment", "local", Some(1))
    );
    assert_eq!(media.name, "diagram.png");
    assert_eq!(media.mime_type.as_deref(), Some("image/png"));
    let (stem, extension) = media.file_name.split_once('.').expect("an extension");
    assert!(
        stem.len() == 40 && stem.chars().all(|c| c.is_ascii_alphanumeric()),
        "{}",
        media.file_name
    );
    assert_eq!(extension, "png");
    assert_eq!(path_of(&media), format!("{}/{}", media.id, media.file_name));
    disk.assert_exists(&path_of(&media)).await;
    Ok(())
}

async fn attach(ws: &CurrentWorkspace, issue: &Issue, content: &str, format: &str) -> laravel::Result<Plan> {
    db::transaction(async |_| {
        ws.lock(issue).await?;
        attach_issue_plan(
            ws,
            issue,
            PlanDraft {
                content: content.to_owned(),
                format: format.to_owned(),
                libs: Vec::new(),
                created_by_user_id: Some(ws.user_id()),
            },
        )
        .await
    })
    .await
}

#[laravel::test]
async fn attaching_plans_counts_versions_and_keeps_one_current(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let issue = issue_numbered(&a, 10).await?;

    let first = attach(&ws, &issue, "one", "html").await?;
    let second = attach(&ws, &issue, "two", "markdown").await?;
    assert_eq!(
        (first.version, first.format.as_str(), first.libs.clone()),
        (1, "html", None)
    );
    assert_eq!((second.version, second.format.as_str()), (2, "md"));

    let plans = Plan::query()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(issue.id))
        .order_by(Plan::version)
        .get()
        .await?;
    assert_eq!(
        plans
            .iter()
            .map(|plan| (plan.version, plan.is_current, plan.content.as_str()))
            .collect::<Vec<_>>(),
        [(1, false, "one"), (2, true, "two")]
    );
    // Another issue starts at 1.
    let other = issue_numbered(&a, 11).await?;
    assert_eq!(attach(&ws, &other, "x", "md").await?.version, 1);
    Ok(())
}

#[laravel::test]
async fn a_project_gets_its_own_plan_versions_and_current_plan(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let issue = issue_numbered(&a, 10).await?;
    let draft = |content: &str| PlanDraft {
        content: content.to_owned(),
        format: "md".to_owned(),
        libs: vec!["mermaid".to_owned()],
        created_by_user_id: Some(a.user.id),
    };
    for content in ["one", "two"] {
        db::transaction(async |_| {
            ws.lock(&project).await?;
            attach_plan(&ws, Planable::Project(&project), draft(content)).await
        })
        .await?;
    }
    attach(&ws, &issue, "issue plan", "md").await?;

    let current = current_plan(&ws, Planable::Project(&project))
        .await?
        .expect("a current plan");
    assert_eq!(
        (
            current.planable_type.as_str(),
            current.version,
            current.content.as_str()
        ),
        (PROJECT_PLANABLE, 2, "two")
    );
    assert_eq!(current.libs, Some(json!(["mermaid"])));
    let issue_plan = current_plan(&ws, Planable::Issue(&issue)).await?.expect("the issue's");
    assert_eq!((issue_plan.version, issue_plan.content.as_str()), (1, "issue plan"));
    assert_eq!(
        Plan::query()
            .filter(Plan::planable_type.eq(PROJECT_PLANABLE) & Plan::is_current.eq(true))
            .count()
            .await?,
        1
    );
    Ok(())
}

/// Decision D56: PHP writes a stored estimate the same way on the issue page and in `issues-get`
/// (`p3-1-core-numbers.json`, raw tokens): both Rust outputs must parse to the same JSON value.
#[laravel::test]
async fn estimates_replay_phps_tokens_on_the_page_and_in_issues_get(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let cases = support::mcp::fixture("p3-1-core-numbers.json");
    let cases = cases.as_array().expect("a list of cases");
    assert!(cases.len() >= 8, "every recorded estimate");
    for (number, case) in (10_u64..).zip(cases) {
        let token = |key: &str| case[key].as_str().expect("a raw token").to_owned();
        assert_eq!(token("page"), token("issues_get"), "PHP writes both alike: {case}");
        let expected: Value = serde_json::from_str(&token("page")).expect("a JSON number");
        Issue::factory()
            .in_team(&a.team, &a.states[1], &a.user)
            .create()
            .number(number)
            .title(format!("AAA-{number}"))
            .estimate(expected.as_f64().expect("a number"))
            .await?;
        let identifier = format!("AAA-{number}");

        let page = props_of(&app, &a.user, &format!("/issues/{identifier}")).await;
        assert_eq!(page["issue"]["estimate"], expected, "page, {case}");
        let got = payload(&call_tool(&app, &a.user, "issues-get", json!({ "identifier": identifier })).await);
        assert_eq!(got["estimate"], expected, "issues-get, {case}");
    }
    Ok(())
}

/// Decision D57 (whole-phase M8): `issues-create` links labels through `ws.pivot(..).attach`, which
/// stamps the join rows like every other writer, and stores its plan through `attach_issue_plan`.
#[laravel::test]
async fn issues_create_writes_label_links_through_the_pivot(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let backend = create!(Label::factory() { team: &a.team, name: "backend" }).await?;
    let frontend = create!(Label::factory() { team: &a.team, name: "frontend" }).await?;
    // The fixture's issues 1..3 were made by the factory, which leaves the counter at 0.
    let mut team = a.team.clone();
    laravel::model::update!(team { issue_counter: 3_u64 }).await?;

    let created = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-create",
            json!({
                "team_key": "AAA",
                "title": "Linked",
                "labels": ["frontend", "backend", "FRONTEND"],
                "skip_scrum": true,
                "plan_content": "<p>plan</p>",
                "plan_format": "html",
            }),
        )
        .await,
    );
    assert_eq!(created["labels_applied"], json!(["frontend", "backend"]));
    assert_eq!(created["plan"]["version"], 1);

    let issue = Issue::query()
        .filter(Issue::title.eq("Linked"))
        .first()
        .await?
        .expect("the new issue");
    let links = IssueLabel::query()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .order_by(IssueLabel::id)
        .get()
        .await?;
    assert_eq!(
        links.iter().map(|link| link.label_id).collect::<Vec<_>>(),
        [frontend.id, backend.id]
    );
    for link in &links {
        assert!(
            link.created_at.is_some() && link.updated_at.is_some(),
            "a stamped join row: {link:?}"
        );
    }

    let plans = Plan::query()
        .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(issue.id))
        .get()
        .await?;
    assert_eq!(
        plans
            .iter()
            .map(|plan| (plan.version, plan.is_current, plan.format.as_str()))
            .collect::<Vec<_>>(),
        [(1, true, "html")]
    );
    Ok(())
}

/// Review 3.1, M5: a `Mediable` whose class `Media::in_workspace` does not list would find none of
/// its rows through the door and leave them (and their public files) behind. Both helpers refuse it.
struct Unlisted(u64);

impl Mediable for Unlisted {
    const MORPH_CLASS: &'static str = r"App\Modules\Nowhere\Models\Thing";

    fn media_owner_id(&self) -> u64 {
        self.0
    }
}

#[laravel::test]
async fn media_of_an_unlisted_class_is_an_error_not_silence(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let refused = files::delete_media_of(&ws, &Unlisted(1)).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|error| error.to_string().contains("Media::in_workspace")),
        "{refused:?}"
    );

    // A listed class still deletes its rows.
    let resource = create!(IssueResource::factory() {
        issue_id: a.issues[0].id,
        kind: "file",
        url: Option::<String>::None,
        created_by_user_id: a.user.id,
    })
    .await?;
    create!(Media::factory() { model_id: resource.id }).await?;
    assert_eq!(files::delete_media_of(&ws, &resource).await?.len(), 1);
    assert_eq!(Media::query().filter(Media::model_id.eq(resource.id)).count().await?, 0);
    Ok(())
}

/// Review 3.1, M6: `issues-create` answers with the estimate as PHP writes it
/// (`p3-1-core-create-numbers.json`): `3`, not `3.0`.
#[laravel::test]
async fn issues_create_answers_the_estimate_like_php(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let mut team = a.team.clone();
    laravel::model::update!(team { issue_counter: 3_u64 }).await?;
    let sent = |label: &str| -> Value {
        match label {
            "3" => json!(3),
            "2.5" => json!(2.5),
            "2e15" => json!(2e15),
            "\"4\"" => json!("4"),
            other => panic!("a case this test does not know: {other}"),
        }
    };
    let cases = support::mcp::fixture("p3-1-core-create-numbers.json");
    for case in cases.as_array().expect("a list of cases") {
        let label = case["estimate"].as_str().expect("a label");
        let expected: Value =
            serde_json::from_str(case["issues_create"].as_str().expect("a raw token")).expect("a JSON number");
        let created = payload(
            &call_tool(
                &app,
                &a.user,
                "issues-create",
                json!({ "team_key": "AAA", "title": format!("estimate {label}"), "estimate": sent(label),
                        "skip_plan": true, "skip_scrum": true }),
            )
            .await,
        );
        assert_eq!(created["estimate"], expected, "{case}");
    }
    Ok(())
}

/// Review 3.1, M4: the issue page re-encodes an `estimate_changed` payload with the same rule
/// (PHP decodes the stored JSON and `json_encode`s it again): a whole value below 1e17 is an
/// integer, from 1e17 up and fractions stay floats (`p3-1-core-numbers.json`'s tokens).
#[laravel::test]
async fn estimate_changed_payloads_follow_phps_number_rule(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = issue_numbered(&a, 10).await?;
    for (from, to) in [(9_007_199_254_741_000.0_f64, 3.0_f64), (1e17, 2.5)] {
        create!(IssueActivity::factory() {
            issue_id: issue.id,
            actor_user_id: a.user.id,
            kind: "estimate_changed",
            payload: json!({ "from": from, "to": to }),
        })
        .await?;
    }

    let props = props_of(&app, &a.user, "/issues/AAA-10").await;
    let mut payloads: Vec<Value> = props["activities"]
        .as_array()
        .expect("activities")
        .iter()
        .filter(|activity| activity["kind"] == "estimate_changed")
        .map(|activity| activity["payload"].clone())
        .collect();
    payloads.sort_by_key(Value::to_string);
    assert_eq!(
        payloads,
        [
            json!({ "from": 1e17, "to": 2.5 }),
            json!({ "from": 9_007_199_254_741_000_i64, "to": 3 }),
        ]
    );
    Ok(())
}

/// Re-review 3.1, R1: the owner classes `media::files` accepts (`MEDIA_OWNERS`) are exactly the ones
/// `Media::in_workspace` scopes, in both directions: one accepted but not scoped would delete nothing;
/// one scoped but not accepted would be refused although the door can see its rows. (Here, not in
/// `src/`: the architecture test refuses any call of `in_workspace` outside the door.)
#[test]
fn the_accepted_media_owner_classes_are_the_ones_the_door_scopes() {
    use std::collections::BTreeSet;

    use app::core::workspace::WorkspaceOwned;
    use app::modules::media::models::MEDIA_OWNERS;

    let condition = format!("{:?}", Media::in_workspace(1));
    let class = regex::Regex::new(r#""(App(?:\\\\[A-Za-z]+)+)""#).expect("a valid pattern");
    let scoped: BTreeSet<String> = class
        .captures_iter(&condition)
        .map(|found| found[1].replace(r"\\", r"\"))
        .collect();
    assert!(!scoped.is_empty(), "no class found in {condition}");
    let accepted: BTreeSet<String> = MEDIA_OWNERS.iter().map(|class| (*class).to_owned()).collect();
    assert_eq!(accepted, scoped);
}
