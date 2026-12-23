//! The issue and project mails (Phase 5, Task 5.1): PHP's `IssueObserver` / `ProjectObserver`
//! notifications, sent by the after-commit listeners on `Created<IssueActivity>` and
//! `Created<ProjectActivity>` (`issues::notify`, `projects::notify`). PHP's
//! `tests/Feature/Notifications/EmailNotificationsTest.php` cases keep their names; the rendered
//! mails are compared byte for byte with `tests/fixtures/php/mail-*.json`
//! (`tools/reference/sections/p5-1-mails.php`).

mod support;

use app::models::User;
use app::modules::issues::mails::{IssueAssignedMail, IssueStatusChangedMail};
use app::modules::issues::models::{Issue, IssueActivity};
use app::modules::projects::mails::{NewProjectMail, ProjectStatusChangedMail};
use app::modules::projects::models::Project;
use app::modules::teams::models::Team;
use app::modules::workspaces::models::WorkspaceMember;
use laravel::mail::{self, Email, Mailable};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mail::{normalized, php_mail};
use support::mcp::call_tool;
use support::{WsFixture, join, two_workspaces};

/// Workspace A with its owner (`a.user`, creator of A's issues), two members and a guest, and B.
struct World {
    a: WsFixture,
    b: WsFixture,
    member_a: User,
    member_b: User,
    guest: User,
}

impl World {
    async fn new(app: &Application) -> laravel::Result<Self> {
        let (a, b) = two_workspaces(app).await?;
        let member_a = User::factory().create().await?;
        let member_b = User::factory().create().await?;
        let guest = User::factory().create().await?;
        join(&a.workspace, &member_a, "member").await?;
        join(&a.workspace, &member_b, "member").await?;
        join(&a.workspace, &guest, "guest").await?;
        let door = a.door().await?;
        for _ in 0..a.issues.len() {
            door.increment(&a.team, Team::issue_counter).await?;
        }
        Ok(Self {
            a,
            b,
            member_a,
            member_b,
            guest,
        })
    }
}

/// The recipients of every queued mail of type `M`, in order.
fn recipients<M: Mailable>(mail: &laravel::mail::MailFake) -> Vec<String> {
    mail.queued::<M>()
        .iter()
        .flat_map(|queued| {
            queued
                .to()
                .iter()
                .map(|address| address.email().to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A tool call that must succeed (plans skipped where the tool asks for one).
async fn tool(app: &Application, user: &User, name: &str, mut arguments: Value) -> Value {
    if matches!(
        name,
        "issues-create" | "issues-update" | "projects-create" | "projects-update"
    ) {
        arguments["skip_plan"] = json!(true);
    }
    let result = call_tool(app, user, name, arguments).await;
    assert_ne!(result["isError"], true, "{name}: {result}");
    result
}

fn ok(response: &laravel::testing::TestResponse) {
    let status = response.status().as_u16();
    assert!((200..400).contains(&status), "status {status}: {}", response.text());
}

// ---------------------------------------------------------------------------------------------
// PHP's EmailNotificationsTest, case by case.
// ---------------------------------------------------------------------------------------------

/// `new project › notifies every workspace member except the creator` (guests included, as PHP).
#[laravel::test]
async fn new_project_notifies_every_workspace_member_except_the_creator(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .post("/projects")
        .acting_as(&world.a.user)
        .json(json!({ "name": "Launch", "team_keys": ["AAA"] }))
        .await;
    ok(&response);

    let mut sent = recipients::<NewProjectMail>(&mail);
    sent.sort();
    let mut expected = vec![
        world.member_a.email.clone(),
        world.member_b.email.clone(),
        world.guest.email.clone(),
    ];
    expected.sort();
    assert_eq!(
        sent, expected,
        "every other member, the guest too; never the creator nor B"
    );
    Ok(())
}

/// `issue assigned › notifies the assignee on creation`.
#[laravel::test]
async fn issue_assigned_notifies_the_assignee_on_creation(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .post("/issues")
        .acting_as(&world.a.user)
        .json(json!({ "title": "Bug", "team_key": "AAA", "assignee_user_id": world.member_a.id }))
        .await;
    ok(&response);
    assert_eq!(
        recipients::<IssueAssignedMail>(&mail),
        vec![world.member_a.email.clone()]
    );
    Ok(())
}

/// `issue assigned › does not notify when you assign the issue to yourself`.
#[laravel::test]
async fn does_not_notify_when_you_assign_the_issue_to_yourself(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .post("/issues")
        .acting_as(&world.a.user)
        .json(json!({ "title": "Mine", "team_key": "AAA", "assignee_user_id": world.a.user.id }))
        .await;
    ok(&response);
    assert!(recipients::<IssueAssignedMail>(&mail).is_empty());
    Ok(())
}

/// `issue assigned › notifies the new assignee on update`.
#[laravel::test]
async fn notifies_the_new_assignee_on_update(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .patch("/issues/AAA-1")
        .acting_as(&world.a.user)
        .json(json!({ "assignee_user_id": world.member_b.id }))
        .await;
    ok(&response);
    assert_eq!(
        recipients::<IssueAssignedMail>(&mail),
        vec![world.member_b.email.clone()]
    );
    Ok(())
}

/// `issue status change › notifies the creator when someone else changes the status`.
#[laravel::test]
async fn notifies_the_creator_when_someone_else_changes_the_status(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .patch("/issues/AAA-1")
        .acting_as(&world.member_a)
        .json(json!({ "workflow_state_id": world.a.states[3].id }))
        .await;
    ok(&response);
    assert_eq!(
        recipients::<IssueStatusChangedMail>(&mail),
        vec![world.a.user.email.clone()]
    );
    let queued = &mail.queued::<IssueStatusChangedMail>()[0];
    assert_eq!(queued.mailable().from_state.as_deref(), Some("Backlog"));
    assert_eq!(queued.mailable().to_state.as_deref(), Some("In Progress"));
    assert_eq!(
        queued.mailable().actor_name.as_deref(),
        Some(world.member_a.name.as_str())
    );
    Ok(())
}

/// `issue status change › does not notify the creator when the creator changes the status`.
#[laravel::test]
async fn does_not_notify_the_creator_when_the_creator_changes_the_status(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .patch("/issues/AAA-1")
        .acting_as(&world.a.user)
        .json(json!({ "workflow_state_id": world.a.states[3].id }))
        .await;
    ok(&response);
    assert!(recipients::<IssueStatusChangedMail>(&mail).is_empty());
    Ok(())
}

/// `project status change › notifies the creator when the state changes`.
#[laravel::test]
async fn notifies_the_creator_when_the_state_changes(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let project = create!(Project::factory() {
        workspace: &world.a.workspace,
        state: "started",
        creator_user_id: world.a.user.id,
    })
    .await?;
    let mail = mail::fake();
    let response = app
        .patch(format!("/projects/{}", project.slug))
        .acting_as(&world.member_a)
        .json(json!({ "state": "completed" }))
        .await;
    ok(&response);
    assert_eq!(
        recipients::<ProjectStatusChangedMail>(&mail),
        vec![world.a.user.email.clone()]
    );
    let queued = &mail.queued::<ProjectStatusChangedMail>()[0];
    assert_eq!(queued.mailable().from_state.as_deref(), Some("started"));
    assert_eq!(queued.mailable().to_state.as_deref(), Some("completed"));
    Ok(())
}

/// `mcp / direct-save path › fires the assignee notification even without going through the
/// controller`. PHP saves the model directly; the port's MCP `issues-create` writes the `created`
/// activity the listener hangs on, so the case is the MCP tool.
#[laravel::test]
async fn fires_the_assignee_notification_even_without_going_through_the_controller(
    app: Application,
) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    tool(
        &app,
        &world.a.user,
        "issues-create",
        json!({
            "team_key": "AAA",
            "title": "From MCP",
            "assignee": world.member_a.email,
            "acceptance_criteria": ["Given an assignee, When the issue is created, Then they get a mail."],
        }),
    )
    .await;
    assert_eq!(
        recipients::<IssueAssignedMail>(&mail),
        vec![world.member_a.email.clone()]
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Every write path sends exactly once; who never gets a mail.
// ---------------------------------------------------------------------------------------------

#[laravel::test]
async fn every_mcp_write_path_sends_exactly_once(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();

    // issues-update: a new assignee.
    tool(
        &app,
        &world.a.user,
        "issues-update",
        json!({ "identifier": "AAA-1", "assignee": world.member_a.email }),
    )
    .await;
    assert_eq!(
        recipients::<IssueAssignedMail>(&mail),
        vec![world.member_a.email.clone()]
    );

    // issues-transition by a member: the creator hears of it.
    tool(
        &app,
        &world.member_a,
        "issues-transition",
        json!({ "identifier": "AAA-2", "to": "Done" }),
    )
    .await;
    assert_eq!(
        recipients::<IssueStatusChangedMail>(&mail),
        vec![world.a.user.email.clone()]
    );

    // issues-start by a member: the creator hears of the state; the member assigned themselves.
    tool(&app, &world.member_b, "issues-start", json!({ "identifier": "AAA-3" })).await;
    assert_eq!(
        recipients::<IssueStatusChangedMail>(&mail),
        [world.a.user.email.clone(), world.a.user.email.clone()]
    );
    assert_eq!(recipients::<IssueAssignedMail>(&mail).len(), 1, "no mail to oneself");

    // issues-update with a state: one status mail.
    tool(
        &app,
        &world.member_b,
        "issues-update",
        json!({ "identifier": "AAA-1", "state": "Todo" }),
    )
    .await;
    assert_eq!(recipients::<IssueStatusChangedMail>(&mail).len(), 3);

    // projects-create, then projects-update of its state by another member.
    let created = tool(
        &app,
        &world.a.user,
        "projects-create",
        json!({ "name": "Through MCP", "team_keys": ["AAA"], "skip_scrum": true }),
    )
    .await;
    assert_eq!(recipients::<NewProjectMail>(&mail).len(), 3, "members and the guest");
    let slug = support::mcp::payload(&created)["slug"]
        .as_str()
        .expect("a slug")
        .to_owned();
    tool(
        &app,
        &world.member_a,
        "projects-update",
        json!({ "slug": slug, "state": "paused" }),
    )
    .await;
    assert_eq!(
        recipients::<ProjectStatusChangedMail>(&mail),
        vec![world.a.user.email.clone()]
    );
    Ok(())
}

#[laravel::test]
async fn an_assignee_cleared_gets_nothing(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    app.patch("/issues/AAA-1")
        .acting_as(&world.a.user)
        .json(json!({ "assignee_user_id": world.member_a.id }))
        .await;
    let mail = mail::fake();
    let response = app
        .patch("/issues/AAA-1")
        .acting_as(&world.member_b)
        .json(json!({ "assignee_user_id": null }))
        .await;
    ok(&response);
    assert!(recipients::<IssueAssignedMail>(&mail).is_empty());
    Ok(())
}

/// D95: a recipient who is no longer a member gets nothing; the guest gets the new project mail
/// (`new_project_notifies_every_workspace_member_except_the_creator`).
#[laravel::test]
async fn a_former_member_gets_nothing(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let issue = Issue::factory()
        .in_team(&world.a.team, &world.a.states[1], &world.member_a)
        .create()
        .number(50)
        .await?;
    WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(world.member_a.id))
        .delete()
        .await?;
    let mail = mail::fake();

    // The creator left: a status change mails nobody.
    let response = app
        .patch(format!("/issues/AAA-{}", issue.number))
        .acting_as(&world.a.user)
        .json(json!({ "workflow_state_id": world.a.states[3].id }))
        .await;
    ok(&response);
    // An assignment recorded for someone who has left (the row a write left behind): nothing.
    create!(IssueActivity::factory() {
        issue_id: world.a.issues[0].id,
        actor_user_id: world.a.user.id,
        kind: "assigned",
        payload: json!({ "user_id": world.member_a.id, "user_name": null }),
    })
    .await?;
    assert!(recipients::<IssueStatusChangedMail>(&mail).is_empty());
    assert!(recipients::<IssueAssignedMail>(&mail).is_empty());
    Ok(())
}

/// An activity of workspace A never mails a member of B only, whatever its payload names.
#[laravel::test]
async fn leak_an_activity_of_one_workspace_never_mails_another_workspaces_member(
    app: Application,
) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    create!(IssueActivity::factory() {
        issue_id: world.a.issues[0].id,
        actor_user_id: world.a.user.id,
        kind: "assigned",
        payload: json!({ "user_id": world.b.user.id, "user_name": null }),
    })
    .await?;
    let theirs = Issue::factory()
        .in_team(&world.a.team, &world.a.states[1], &world.b.user)
        .create()
        .number(60)
        .await?;
    create!(IssueActivity::factory() {
        issue_id: theirs.id,
        actor_user_id: world.a.user.id,
        kind: "status_changed",
        payload: json!({ "from": null, "to": null }),
    })
    .await?;
    assert!(recipients::<IssueAssignedMail>(&mail).is_empty());
    assert!(recipients::<IssueStatusChangedMail>(&mail).is_empty());
    Ok(())
}

/// Quirk 11 / Task 5.6: a `status_changed` with no actor (the auto-transition on a merged pull
/// request) mails the creator, without `Cambiado por`.
#[laravel::test]
async fn a_status_change_without_an_actor_mails_the_creator(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    create!(IssueActivity::factory() {
        issue_id: world.a.issues[0].id,
        kind: "status_changed",
        payload: json!({ "from": { "name": "In Progress" }, "to": { "name": "Done" }, "auto": true, "reason": "pr_merged" }),
    })
    .await?;
    assert_eq!(
        recipients::<IssueStatusChangedMail>(&mail),
        vec![world.a.user.email.clone()]
    );
    let queued = &mail.queued::<IssueStatusChangedMail>()[0];
    assert_eq!(queued.mailable().actor_name, None);
    assert!(!queued.html().unwrap_or_default().contains("Cambiado por"));
    Ok(())
}

/// Subjects on one line; titles and names escaped in the body as Blade does.
#[laravel::test]
async fn a_hostile_title_stays_on_one_line_and_is_escaped(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let response = app
        .post("/issues")
        .acting_as(&world.a.user)
        .json(json!({
            "title": "Line one\nLine two <script>alert('x')</script>",
            "team_key": "AAA",
            "assignee_user_id": world.member_a.id,
        }))
        .await;
    ok(&response);
    let queued = &mail.queued::<IssueAssignedMail>()[0];
    let subject = queued.subject();
    assert!(!subject.contains('\n') && !subject.contains('\r'), "{subject:?}");
    assert!(subject.contains("Line oneLine two <script>"));
    let html = queued.html().unwrap_or_default();
    assert!(html.contains("Line one\nLine two &lt;script&gt;alert(&#039;x&#039;)&lt;/script&gt;"));
    assert!(!html.contains("<script>"));
    Ok(())
}

fn failing_queue() -> Application {
    app::testing::configure()
        .with_envs([
            ("QUEUE_CONNECTION", "database"),
            ("DB_QUEUE_TABLE", "no_such_jobs_table"),
        ])
        .create()
}

/// A listener that fails (here, queueing the mail) neither fails nor undoes the write.
#[laravel::test(app = failing_queue)]
async fn a_failing_mail_does_not_fail_the_write(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    // The control: queueing a mail fails in this application.
    let control = mail::to("someone@example.test")
        .queue(IssueAssignedMail {
            identifier: "AAA-1".into(),
            title: "t".into(),
            actor_name: None,
            state_name: None,
        })
        .await;
    assert!(control.is_err(), "the queue must fail for this test to mean anything");

    let response = app
        .patch("/issues/AAA-1")
        .acting_as(&world.a.user)
        .json(json!({ "assignee_user_id": world.member_a.id }))
        .await;
    ok(&response);
    app.assert_database_has(
        "issues",
        json!({ "id": world.a.issues[0].id, "assignee_user_id": world.member_a.id }),
    )
    .await;
    app.assert_database_has(
        "issue_activities",
        json!({ "issue_id": world.a.issues[0].id, "kind": "assigned" }),
    )
    .await;

    let response = app
        .post("/projects")
        .acting_as(&world.a.user)
        .json(json!({ "name": "Still saved", "team_keys": ["AAA"] }))
        .await;
    ok(&response);
    app.assert_database_has("projects", json!({ "name": "Still saved" }))
        .await;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Byte equality with the PHP fixtures.
// ---------------------------------------------------------------------------------------------

/// `email` (to the fixture's recipient) against the fixture, every field byte for byte.
fn assert_mail_is(email: &Email, fixture: &str) {
    let rust = normalized(email, 0);
    let php = php_mail(fixture);
    let config = laravel::config();
    let authority = config
        .app
        .url
        .split("://")
        .nth(1)
        .unwrap_or_default()
        .trim_end_matches('/');
    let placeholders = |value: &str| {
        value
            .replace(&format!("//{authority}"), "//<host>")
            .replace(&config.app.name, "<app_name>")
    };
    assert_eq!(
        placeholders(email.subject()),
        support::normalize::in_our_words(php["subject"].as_str().unwrap()),
        "{fixture}: subject"
    );
    for field in ["from", "to", "text"] {
        assert_eq!(rust[field], php[field], "{fixture}: {field}");
    }
    assert_eq!(
        placeholders(email.html().unwrap_or_default()),
        support::normalize::in_our_words(php["html"].as_str().unwrap()),
        "{fixture}: html, byte for byte"
    );
}

async fn rendered<M: Mailable + Clone + 'static>(mailable: M) -> Email {
    let mail = mail::fake();
    mail::to("rita@mails.test").queue(mailable).await.expect("queued");
    let queued = mail.queued::<M>();
    assert_eq!(queued.len(), 1);
    Email::clone(&queued[0])
}

#[laravel::test]
async fn the_mails_match_the_php_fixtures(_app: Application) -> laravel::Result<()> {
    let issue = |actor: Option<&str>, title: &str| IssueAssignedMail {
        identifier: "MAI-1".into(),
        title: title.into(),
        actor_name: actor.map(Into::into),
        state_name: Some("In Progress".into()),
    };
    let status = |from: Option<&str>, to: &str, actor: Option<&str>| IssueStatusChangedMail {
        identifier: "MAI-1".into(),
        title: "Ship the mail port".into(),
        from_state: from.map(Into::into),
        to_state: Some(to.into()),
        actor_name: actor.map(Into::into),
    };
    let project = |actor: Option<&str>, name: &str| NewProjectMail {
        slug: "mail-port".into(),
        name: name.into(),
        state: Some("started".into()),
        actor_name: actor.map(Into::into),
    };
    let project_state = |from: &str, to: &str, actor: Option<&str>| ProjectStatusChangedMail {
        slug: "mail-port".into(),
        name: "Mail Port".into(),
        from_state: Some(from.into()),
        to_state: Some(to.into()),
        actor_name: actor.map(Into::into),
    };
    let hostile_actor = Some("O'Brien <i>x</i>");
    let cases: Vec<(&str, Email)> = vec![
        (
            "mail-issue-assigned.json",
            rendered(issue(Some("Abel Actor"), "Ship the mail port")).await,
        ),
        (
            "mail-issue-assigned-no-actor.json",
            rendered(issue(None, "Ship the mail port")).await,
        ),
        (
            "mail-issue-assigned-escaped.json",
            rendered(issue(hostile_actor, "Fix <b>bold</b> & 'single' \"double\"")).await,
        ),
        (
            "mail-issue-status-changed.json",
            rendered(status(Some("Todo"), "In Progress", Some("Abel Actor"))).await,
        ),
        (
            "mail-issue-status-changed-no-actor.json",
            rendered(status(Some("In Progress"), "Done", None)).await,
        ),
        (
            "mail-issue-status-changed-unknown-from.json",
            rendered(status(None, "Done", Some("Abel Actor"))).await,
        ),
        (
            "mail-project-created.json",
            rendered(project(Some("Abel Actor"), "Mail Port")).await,
        ),
        (
            "mail-project-created-no-actor.json",
            rendered(project(None, "Mail Port")).await,
        ),
        (
            "mail-project-created-escaped.json",
            rendered(project(hostile_actor, "Port <script>alert('x')</script> & co")).await,
        ),
        (
            "mail-project-state-changed.json",
            rendered(project_state("started", "completed", Some("Abel Actor"))).await,
        ),
        (
            "mail-project-state-changed-no-actor.json",
            rendered(project_state("paused", "nonsense", None)).await,
        ),
    ];
    for (fixture, email) in &cases {
        assert_mail_is(email, fixture);
    }
    Ok(())
}

/// The same rows as the dump section, written through the real paths: what the listeners read
/// and pass is what PHP's observers would.
#[laravel::test]
async fn the_listeners_fill_the_mails_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let rita = create!(User::factory() { name: "Rita Recipient", email: "rita@mails.test" }).await?;
    let abel = create!(User::factory() { name: "Abel Actor", email: "abel@mails.test" }).await?;
    let team = create!(app::modules::teams::models::Team::factory() {
        workspace: &world.a.workspace,
        key: "MAI",
        name: "Mailroom",
    })
    .await?;
    join(&world.a.workspace, &rita, "member").await?;
    join(&world.a.workspace, &abel, "member").await?;
    let mut states = Vec::new();
    for (position, (name, kind)) in
        (0_u16..).zip([("Todo", "unstarted"), ("In Progress", "started"), ("Done", "completed")])
    {
        states.push(
            create!(app::modules::teams::models::WorkflowState::factory() {
                team: &team,
                name: name,
                kind: kind,
                position: position,
            })
            .await?,
        );
    }
    let issue = Issue::factory()
        .in_team(&team, &states[0], &rita)
        .create()
        .number(1)
        .title("Ship the mail port")
        .await?;
    let project = create!(Project::factory() {
        workspace: &world.a.workspace,
        name: "Mail Port",
        slug: "mail-port",
        state: "started",
        creator_user_id: rita.id,
    })
    .await?;
    let mail = mail::fake();
    let patch = |uri: &str, body: Value| app.patch(uri).acting_as(&abel).json(body);

    ok(&patch("/issues/MAI-1", json!({ "workflow_state_id": states[1].id })).await);
    ok(&patch("/issues/MAI-1", json!({ "assignee_user_id": rita.id })).await);
    ok(&patch("/projects/mail-port", json!({ "state": "completed" })).await);
    create!(IssueActivity::factory() {
        issue_id: issue.id,
        kind: "status_changed",
        payload: json!({ "from": { "name": "In Progress" }, "to": { "name": "Done" } }),
    })
    .await?;

    let status = mail.queued::<IssueStatusChangedMail>();
    assert_mail_is(&status[0], "mail-issue-status-changed.json");
    assert_mail_is(&status[1], "mail-issue-status-changed-no-actor.json");
    assert_mail_is(&mail.queued::<IssueAssignedMail>()[0], "mail-issue-assigned.json");
    assert_mail_is(
        &mail.queued::<ProjectStatusChangedMail>()[0],
        "mail-project-state-changed.json",
    );
    let _ = project;
    Ok(())
}
