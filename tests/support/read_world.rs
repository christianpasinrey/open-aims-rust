//! The world `tools/reference/sections/p2-6-mcp-read.php` dumped `mcp-calls-issues-read.json` from:
//! the dump's two workspaces (with `p26-` emails and slugs, since the PHP database already held the
//! core's users) plus a member, a non-member, labels, projects, cycles, issues, relations,
//! comments and plans. Same steps, same minutes as the section; keep the two in step.

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Comment, Issue, IssueRelation};
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::projects::models::Project;
use app::modules::teams::models::{IssueLabel, Label, Team};
use laravel::Application;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::json;

use super::join;
use super::php_dataset::PhpDataset;
use super::php_dump::php_dump_dataset;

/// The fixture file this world belongs to.
pub const ISSUES_READ_FILE: &str = "mcp-calls-issues-read.json";

fn at(app: &Application, time: &str) {
    app.travel_to(format!("2026-01-15T{time}Z").parse::<Timestamp>().unwrap());
}

/// `user_a` (Ada), `user_b` (Ben) and `user_c` (Cleo, a member of Ada's workspace). Leaves the
/// clock at the dump's request time.
pub async fn issues_read_world(app: &Application) -> laravel::Result<PhpDataset> {
    let (mut a, mut b) = php_dump_dataset(app).await?;

    // The PHP database held the core's users and slugs already: the section's own carry `p26-`.
    for (side, email, slug) in [
        (&mut a, "p26-ada@example.test", "p26-alpha-lab"),
        (&mut b, "p26-ben@example.test", "p26-beta-works"),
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
        email: "p26-cleo@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;
    join(&a.workspace, &cleo, "member").await?;
    let eve = create!(User::factory() {
        name: "Eve Example",
        email: "p26-eve@example.test",
        email_verified_at: laravel::now(),
    })
    .await?;

    at(app, "10:01:00");
    let frontend =
        create!(Label::factory() { team: &a.team, name: "frontend", color: "#ef4444", description: "UI work" }).await?;
    let bug = create!(Label::factory() { team: &a.team, name: "bug", color: "#f59e0b" }).await?;

    at(app, "10:02:00");
    let mut platform = a.project.clone();
    update!(platform {
        description: "Core 100% platform work"
    })
    .await?;

    at(app, "10:03:00");
    create!(Project::factory() {
        workspace: &a.workspace,
        name: "Mobile_app",
        slug: "mobile",
        creator_user_id: a.user.id,
        color: "#a855f7",
        icon: "phone",
    })
    .await?;

    at(app, "10:04:00");
    let cycle2 = create!(Cycle::factory() {
        team: &a.team,
        name: "Sprint _two",
        number: 2_u32,
        description: "second sprint",
        starts_at: "2026-01-26T00:00:00Z".parse::<Timestamp>().unwrap(),
        ends_at: "2026-02-09T00:00:00Z".parse::<Timestamp>().unwrap(),
    })
    .await?;

    at(app, "10:05:00");
    create!(Team::factory() {
        workspace: &a.workspace,
        name: "Empty",
        key: "EMP",
        color: "#6366f1",
        issue_counter: 0_u64,
    })
    .await?;

    at(app, "10:10:00");
    let mut eng1 = a.issues[0].clone();
    update!(eng1 {
        description: "Línea con acentos é y más texto.\n".repeat(130),
        estimate: 3.0_f64,
        due_date: "2026-02-01".parse::<Date>().unwrap(),
        started_at: "2026-01-15T09:30:00Z".parse::<Timestamp>().unwrap(),
    })
    .await?;
    create!(IssueLabel::factory() { issue_id: eng1.id, label_id: frontend.id }).await?;
    at(app, "10:11:00");
    let mut eng2 = a.issues[1].clone();
    update!(eng2 {
        description: "Cover 50%",
        git_branch_name: "  eng-2/onboarding-guide  ",
    })
    .await?;
    let eng3 = a.issues[2].clone();

    let state = |name: &str| a.states.iter().find(|state| state.name == name).unwrap().clone();
    let new_issue = |number: u64, state_name: &str| {
        Issue::factory()
            .in_team(&a.team, &state(state_name), &a.user)
            .create()
            .number(number)
    };
    at(app, "10:12:00");
    let eng4 = new_issue(4, "Done")
        .title("Archived 100% scratch")
        .priority(2_u8)
        .assignee_user_id(eve.id)
        .archived_at(laravel::now())
        .await?;
    at(app, "10:13:00");
    let eng5 = new_issue(5, "Todo")
        .title("Child: 100% coverage")
        .priority(2_u8)
        .assignee_user_id(cleo.id)
        .parent_issue_id(eng1.id)
        .project_id(platform.id)
        .cycle_id(cycle2.id)
        .await?;
    create!(IssueLabel::factory() { issue_id: eng5.id, label_id: bug.id }).await?;
    at(app, "10:14:00");
    let eng6 = new_issue(6, "Backlog")
        .title("snake_case rename! Refactor the naming across every UI service module")
        .priority(4_u8)
        .await?;
    at(app, "10:15:00");
    let eng7 = new_issue(7, "In Progress")
        .title("Café menu review")
        .description("Menú del día")
        .priority(2_u8)
        .assignee_user_id(a.user.id)
        .await?;
    at(app, "10:16:00");
    let mut eng8 = new_issue(8, "Todo")
        .title("Deleted child")
        .parent_issue_id(eng1.id)
        .await?;
    update!(eng8 {
        deleted_at: laravel::now()
    })
    .await?;
    let mut team = a.team.clone();
    update!(team { issue_counter: 8_u64 }).await?;

    at(app, "10:17:00");
    for (source, target, kind) in [
        (&eng1, &eng2, "blocks"),
        (&eng6, &eng1, "blocks"),
        (&eng1, &eng3, "related"),
        (&eng3, &eng1, "related"),
        (&eng7, &eng1, "related"),
        (&eng1, &eng5, "duplicate"),
        (&eng1, &eng8, "blocks"),
        (&eng1, &eng4, "blocks"),
    ] {
        create!(IssueRelation::factory() {
            source_issue_id: source.id,
            target_issue_id: target.id,
            kind: kind,
            created_by_user_id: a.user.id,
        })
        .await?;
    }

    let comment = |issue: &Issue, user: &User, body: String| create!(Comment::factory() { issue_id: issue.id, user_id: user.id, body: body });
    at(app, "10:20:00");
    comment(&eng1, &a.user, "First note".to_owned()).await?;
    at(app, "10:21:00");
    comment(
        &eng1,
        &cleo,
        "Looks <b>good</b> to me, see <a href=\"https://x.test\">the doc</a>".to_owned(),
    )
    .await?;
    at(app, "10:22:00");
    comment(&eng5, &a.user, "Please take this".to_owned()).await?;
    at(app, "10:23:00");
    comment(&eng7, &cleo, format!("<p>{}</p>", "palabra ".repeat(60))).await?;

    at(app, "10:30:00");
    plan(&eng1, &a.user, 1, false, "<p>Old plan</p>".to_owned()).await?;
    at(app, "10:31:00");
    plan(
        &eng1,
        &a.user,
        2,
        true,
        format!("<h1>Plan</h1>{}", "<p>Step line</p>\n".repeat(60)),
    )
    .await?;

    at(app, "12:00:00");
    Ok(PhpDataset { a, b, c: Some(cleo) })
}

async fn plan(issue: &Issue, user: &User, version: u32, current: bool, content: String) -> laravel::Result<Plan> {
    create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE,
        planable_id: issue.id,
        format: "html",
        content: content,
        libs: json!(["mermaid", "chart"]),
        version: version,
        is_current: current,
        created_by_user_id: user.id,
    })
    .await
}
