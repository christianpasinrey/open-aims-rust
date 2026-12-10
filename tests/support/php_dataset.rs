//! The dataset `tools/reference/dump-contract.php` builds before it records the MCP fixtures, with
//! the same clock: objects are created one minute apart from 2026-01-15 09:01 UTC, and the calls
//! run at 12:00.

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::Issue;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::workspaces::models::Workspace;
use laravel::Application;
use laravel::model::create;
use laravel::time::{Timestamp, ToSpan};

use super::join;

pub struct PhpDataset {
    pub a: Seeded,
    pub b: Seeded,
}

impl PhpDataset {
    /// The user a fixture case runs `as` (`user_a` or `user_b`).
    pub fn user(&self, name: &str) -> &User {
        match name {
            "user_a" => &self.a.user,
            "user_b" => &self.b.user,
            other => panic!("unknown fixture user {other}"),
        }
    }
}

pub struct Seeded {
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

impl Seeded {
    /// The door the seeded user opens into their workspace.
    pub async fn door(&self) -> laravel::Result<CurrentWorkspace> {
        Ok(CurrentWorkspace::for_member(self.workspace.clone(), self.user.id)
            .await?
            .expect("the seeded user is a member"))
    }

    pub fn state(&self, name: &str) -> &WorkflowState {
        self.states
            .iter()
            .find(|state| state.name == name)
            .unwrap_or_else(|| panic!("no state {name}"))
    }
}

/// `TeamProvisioner::DEFAULT_STATES`.
const STATES: [(&str, &str, &str); 6] = [
    ("Triage", "triage", "#94a3b8"),
    ("Backlog", "backlog", "#64748b"),
    ("Todo", "unstarted", "#475569"),
    ("In Progress", "started", "#facc15"),
    ("Done", "completed", "#10b981"),
    ("Canceled", "canceled", "#ef4444"),
];

pub fn at(time: &str) -> Timestamp {
    time.parse().expect("a UTC timestamp")
}

pub async fn php_dataset(app: &Application) -> laravel::Result<PhpDataset> {
    let mut clock = Clock { app, tick: 0 };
    let a = seed(
        &mut clock,
        Names {
            user: ("Ada Example", "ada@example.test"),
            workspace: ("Alpha Lab", "alpha-lab"),
            team: ("Engineering", "ENG"),
            label: "backend",
            project: ("Platform", "platform"),
            issues: ["Set up CI pipeline", "Write onboarding guide", "Fix login redirect"],
        },
    )
    .await?;
    let b = seed(
        &mut clock,
        Names {
            user: ("Ben Example", "ben@example.test"),
            workspace: ("Beta Works", "beta-works"),
            team: ("Operations", "OPS"),
            label: "infra",
            project: ("Rollout", "rollout"),
            issues: [
                "Provision staging cluster",
                "Document runbooks",
                "Rotate API credentials",
            ],
        },
    )
    .await?;
    app.travel_to(at("2026-01-15T12:00:00Z"));

    Ok(PhpDataset { a, b })
}

struct Clock<'a> {
    app: &'a Application,
    tick: i64,
}

impl Clock<'_> {
    fn advance(&mut self) {
        self.tick += 1;
        self.app.travel_to(at("2026-01-15T09:00:00Z") + self.tick.minutes());
    }
}

struct Names {
    user: (&'static str, &'static str),
    workspace: (&'static str, &'static str),
    team: (&'static str, &'static str),
    label: &'static str,
    project: (&'static str, &'static str),
    issues: [&'static str; 3],
}

async fn seed(clock: &mut Clock<'_>, names: Names) -> laravel::Result<Seeded> {
    clock.advance();
    let user = create!(User::factory() {
        name: names.user.0,
        email: names.user.1,
    })
    .await?;
    let workspace = create!(Workspace::factory() {
        name: names.workspace.0,
        slug: names.workspace.1,
        owner: &user,
        join_policy: "request",
    })
    .await?;
    join(&workspace, &user, "owner").await?;
    let team = create!(Team::factory() {
        workspace: &workspace,
        name: names.team.0,
        key: names.team.1,
        color: "#6366f1",
        issue_counter: 3_u64,
    })
    .await?;
    let mut states = Vec::new();
    for (position, (name, kind, color)) in (0_u16..).zip(STATES) {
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
        name: names.label,
        color: "#22c55e",
    })
    .await?;
    let project = create!(Project::factory() {
        workspace: &workspace,
        name: names.project.0,
        slug: names.project.1,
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
        starts_at: at("2026-01-12T00:00:00Z"),
        ends_at: at("2026-01-26T00:00:00Z"),
    })
    .await?;

    let mut seeded = Seeded {
        user,
        workspace,
        team,
        states,
        label,
        project,
        milestone,
        cycle,
        issues: Vec::new(),
    };
    let definitions = [(1_u8, "In Progress", true), (3, "Todo", false), (0, "Backlog", false)];
    for (number, (title, (priority, state, rich))) in (1_u64..).zip(names.issues.into_iter().zip(definitions)) {
        clock.advance();
        let mut issue = Issue::factory()
            .in_team(&seeded.team, seeded.state(state), &seeded.user)
            .create()
            .number(number)
            .title(title)
            .priority(priority);
        if rich {
            issue = issue
                .assignee_user_id(seeded.user.id)
                .project_id(seeded.project.id)
                .project_milestone_id(seeded.milestone.id)
                .cycle_id(seeded.cycle.id);
        }
        let issue = issue.await?;
        if rich {
            create!(IssueLabel::factory() {
                issue_id: issue.id,
                label_id: seeded.label.id,
            })
            .await?;
        }
        seeded.issues.push(issue);
    }

    Ok(seeded)
}
