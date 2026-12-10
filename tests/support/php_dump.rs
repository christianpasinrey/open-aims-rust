//! The dataset `tools/reference/dump-contract.php` builds before it captures the PHP fixtures, row
//! for row and minute for minute, so a Rust page can be compared value-for-value with
//! `tests/fixtures/php/inertia-*.json`.
//!
//! Left out: the `project_teams` row (`$project->teams()->attach(..)`), which no ported page reads
//! yet and has no model.

use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::workspaces::models::Workspace;
use laravel::Application;
use laravel::model::create;
use laravel::time::{Timestamp, ToSpan};

/// The instant the dump starts its clock at; every object is created a whole number of minutes later.
pub fn dump_start() -> Timestamp {
    "2026-01-15T09:00:00Z".parse().unwrap()
}

/// When the dump makes its requests, after seeding.
pub fn dump_request_time() -> Timestamp {
    "2026-01-15T12:00:00Z".parse().unwrap()
}

pub struct DumpWorkspace {
    pub user: User,
    pub workspace: Workspace,
    pub team: Team,
    pub states: Vec<WorkflowState>,
    pub label: Label,
    pub project: Project,
    pub milestone: ProjectMilestone,
    pub cycle: Cycle,
    pub issues: Vec<Issue>,
}

impl DumpWorkspace {
    pub fn state(&self, name: &str) -> &WorkflowState {
        self.states
            .iter()
            .find(|state| state.name == name)
            .unwrap_or_else(|| panic!("no state {name}"))
    }
}

/// `user_a` (Ada, Alpha Lab, ENG) and `user_b` (Ben, Beta Works, OPS), with the clock left at
/// [`dump_request_time`].
pub async fn php_dump_dataset(app: &Application) -> laravel::Result<(DumpWorkspace, DumpWorkspace)> {
    let mut tick = 0;
    let a = seed_workspace(
        app,
        &mut tick,
        Seed {
            user_name: "Ada Example",
            email: "ada@example.test",
            workspace_name: "Alpha Lab",
            workspace_slug: "alpha-lab",
            team_name: "Engineering",
            team_key: "ENG",
            label_name: "backend",
            project_name: "Platform",
            project_slug: "platform",
            issue_titles: ["Set up CI pipeline", "Write onboarding guide", "Fix login redirect"],
        },
    )
    .await?;
    let b = seed_workspace(
        app,
        &mut tick,
        Seed {
            user_name: "Ben Example",
            email: "ben@example.test",
            workspace_name: "Beta Works",
            workspace_slug: "beta-works",
            team_name: "Operations",
            team_key: "OPS",
            label_name: "infra",
            project_name: "Rollout",
            project_slug: "rollout",
            issue_titles: [
                "Provision staging cluster",
                "Document runbooks",
                "Rotate API credentials",
            ],
        },
    )
    .await?;
    app.travel_to(dump_request_time());

    Ok((a, b))
}

struct Seed {
    user_name: &'static str,
    email: &'static str,
    workspace_name: &'static str,
    workspace_slug: &'static str,
    team_name: &'static str,
    team_key: &'static str,
    label_name: &'static str,
    project_name: &'static str,
    project_slug: &'static str,
    issue_titles: [&'static str; 3],
}

/// `TeamProvisioner::DEFAULT_STATES`.
const DEFAULT_STATES: [(&str, &str, &str); 6] = [
    ("Triage", "triage", "#94a3b8"),
    ("Backlog", "backlog", "#64748b"),
    ("Todo", "unstarted", "#475569"),
    ("In Progress", "started", "#facc15"),
    ("Done", "completed", "#10b981"),
    ("Canceled", "canceled", "#ef4444"),
];

async fn seed_workspace(app: &Application, tick: &mut i64, seed: Seed) -> laravel::Result<DumpWorkspace> {
    advance(app, tick);
    let user = create!(User::factory() {
        name: seed.user_name,
        email: seed.email,
        email_verified_at: laravel::now(),
    })
    .await?;
    let workspace = create!(Workspace::factory() {
        name: seed.workspace_name,
        slug: seed.workspace_slug,
        owner: &user,
        join_policy: "request",
    })
    .await?;
    super::join(&workspace, &user, "owner").await?;

    let team = create!(Team::factory() {
        workspace: &workspace,
        name: seed.team_name,
        key: seed.team_key,
        color: "#6366f1",
        issue_counter: 0_u64,
    })
    .await?;
    let mut states = Vec::new();
    for (position, (name, kind, color)) in (0_u16..).zip(DEFAULT_STATES) {
        states.push(
            create!(WorkflowState::factory() {
                team: &team,
                name: name,
                kind: kind,
                color: color,
                position: position,
            })
            .await?,
        );
    }
    let label = create!(Label::factory() {
        team: &team,
        name: seed.label_name,
        color: "#22c55e",
    })
    .await?;
    let project = create!(Project::factory() {
        workspace: &workspace,
        name: seed.project_name,
        slug: seed.project_slug,
        creator_user_id: user.id,
        color: "#0ea5e9",
        icon: "rocket",
    })
    .await?;
    let milestone = create!(ProjectMilestone::factory() {
        project: &project,
        name: "Alpha",
        sort_order: 0_u32,
    })
    .await?;
    let cycle = create!(Cycle::factory() {
        team: &team,
        name: "Cycle 1",
        number: 1_u32,
        starts_at: "2026-01-12T00:00:00Z".parse::<Timestamp>().unwrap(),
        ends_at: "2026-01-26T00:00:00Z".parse::<Timestamp>().unwrap(),
    })
    .await?;

    let definitions = [
        (1_u8, "In Progress", true),
        (3_u8, "Todo", false),
        (0_u8, "Backlog", false),
    ];
    let mut issues = Vec::new();
    for (number, ((priority, state, rich), title)) in (1_u64..).zip(definitions.into_iter().zip(seed.issue_titles)) {
        advance(app, tick);
        let state = states.iter().find(|s| s.name == state).unwrap();
        let mut draft = Issue::factory()
            .in_team(&team, state, &user)
            .create()
            .number(number)
            .title(title)
            .priority(priority);
        if rich {
            draft = draft
                .assignee_user_id(user.id)
                .project_id(project.id)
                .project_milestone_id(milestone.id)
                .cycle_id(cycle.id);
        }
        let issue = draft.await?;
        if rich {
            create!(IssueLabel::factory() {
                issue_id: issue.id,
                label_id: label.id,
            })
            .await?;
        }
        issues.push(issue);
    }
    let mut team = team;
    laravel::model::update!(team { issue_counter: 3_u64 }).await?;

    Ok(DumpWorkspace {
        user,
        workspace,
        team,
        states,
        label,
        project,
        milestone,
        cycle,
        issues,
    })
}

fn advance(app: &Application, tick: &mut i64) {
    *tick += 1;
    app.travel_to(dump_start() + tick.minutes());
}
