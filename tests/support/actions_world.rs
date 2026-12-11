//! The world `tools/reference/sections/p2-8-mcp-actions.php` dumped `mcp-calls-issues-actions.json`
//! from: the dump's two workspaces (with `p28-` emails and slugs, since the PHP database already
//! held the core's users), a member (Cleo), a team whose only state is a backlog (`NOS`) and the ENG
//! issues the cases point at. Same steps, same minutes as the section; keep the two in step.

use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::teams::models::{Label, Team, WorkflowState};
use laravel::Application;
use laravel::model::{create, update};
use laravel::time::Timestamp;

use super::join;
use super::php_dataset::PhpDataset;
use super::php_dump::php_dump_dataset;

/// The fixture file this world belongs to.
pub const ISSUES_ACTIONS_FILE: &str = "mcp-calls-issues-actions.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

/// `user_a` (Ada), `user_b` (Ben) and `user_c` (Cleo, a member of Ada's workspace). Leaves the
/// clock at the dump's request time.
pub async fn issues_actions_world(app: &Application) -> laravel::Result<PhpDataset> {
    let (mut a, mut b) = php_dump_dataset(app).await?;

    for (side, email, slug) in [
        (&mut a, "p28-ada@example.test", "p28-alpha-lab"),
        (&mut b, "p28-ben@example.test", "p28-beta-works"),
    ] {
        let (user_id, workspace_id) = (side.user.id, side.workspace.id);
        laravel::db::query!("UPDATE users SET email = {email} WHERE id = {user_id}")
            .update()
            .await?;
        laravel::db::query!("UPDATE workspaces SET slug = {slug} WHERE id = {workspace_id}")
            .update()
            .await?;
        side.user.email = email.to_owned();
        side.workspace.slug = slug.to_owned();
    }

    at(app, "10:00:00");
    let cleo = create!(User::factory() {
        name: "Cleo Example",
        email: "p28-cleo@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &cleo, "member").await?;

    at(app, "10:01:00");
    create!(Label::factory() {
        team: &a.team,
        name: "Bug",
        color: "#ef4444",
        description: "Broken things",
    })
    .await?;

    at(app, "10:02:00");
    let nos = create!(Team::factory() {
        workspace: &a.workspace,
        name: "No started",
        key: "NOS",
        color: "#6366f1",
        issue_counter: 0_u64,
    })
    .await?;
    let backlog = create!(WorkflowState::factory() {
        team: &nos,
        name: "Backlog",
        kind: "backlog",
        color: "#64748b",
        position: 0_u16,
    })
    .await?;

    at(app, "10:03:00");
    Issue::factory()
        .in_team(&nos, &backlog, &a.user)
        .create()
        .number(1)
        .title("Nowhere to start")
        .await?;
    let mut nos = nos;
    update!(nos { issue_counter: 1_u64 }).await?;

    let team = a.team.clone();
    let state = |name: &str| a.state(name).clone();
    let new_issue = |number: u64, state_name: &str, title: String| {
        Issue::factory()
            .in_team(&team, &state(state_name), &a.user)
            .create()
            .number(number)
            .title(title)
    };
    new_issue(4, "Triage", "Triage me".to_owned()).await?;
    new_issue(5, "Done", "Already done".to_owned())
        .completed_at(laravel::now())
        .await?;
    new_issue(6, "Todo", "Archived scratch".to_owned())
        .archived_at(laravel::now())
        .await?;
    let mut deleted = new_issue(7, "Todo", "Deleted scratch".to_owned()).await?;
    update!(deleted {
        deleted_at: laravel::now()
    })
    .await?;
    new_issue(
        8,
        "Todo",
        "Refactor the naming across every UI service module and keep going well past the cut".to_owned(),
    )
    .await?;
    new_issue(9, "Todo", "Stored branch".to_owned())
        .git_branch_name("custom/keep-me")
        .await?;
    for number in 10..=16 {
        new_issue(number, "Todo", format!("Spare {number}")).await?;
    }
    let mut team = a.team.clone();
    update!(team { issue_counter: 16_u64 }).await?;

    at(app, "12:00:00");
    Ok(PhpDataset { a, b, c: Some(cleo) })
}
