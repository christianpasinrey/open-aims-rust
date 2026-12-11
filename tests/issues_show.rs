//! `GET /issues/{identifier}` (PHP's `IssueDetailController`) and `GET /issues/{identifier}/preview`
//! (`IssuePreviewController`), compared with the fixtures of `tools/reference/sections/p2-3-issues-show.php`.
//!
//! The dataset below is that section's, step by step and minute by minute: keep the two in sync.
//! PHP's web writes (`PATCH`, archive, resources) have no Rust route yet, so the same changes are
//! made with the door and the shared issues core (`activity`, `transitions`, `milestone`), which is
//! what the Rust handlers will call.

mod support;

use std::collections::HashMap;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Comment, Issue, IssueRelation, IssueResource};
use app::modules::issues::{activity, milestone, transitions};
use app::modules::media::models::Media;
use app::modules::plans::models::{ISSUE_PLANABLE, Plan};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use laravel::db;
use laravel::model::{Fill, create};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use laravel::validation::Sometimes;
use regex::Regex;
use serde_json::{Map, Value, json};
use support::{join, php_dump::php_dump_dataset};

/// The Inertia `name` prop is the app name; the PHP fixtures were captured with `APP_NAME=Dermolinear`.
fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

// ---------------------------------------------------------------------------------------------
// The dataset of the dump section

#[derive(Default, Fill)]
#[fills(Issue)]
struct Changes {
    title: Sometimes<String>,
    description: Sometimes<Option<String>>,
    workflow_state_id: Sometimes<u64>,
    priority: Sometimes<u8>,
    assignee_user_id: Sometimes<Option<u64>>,
    project_id: Sometimes<Option<u64>>,
    project_milestone_id: Sometimes<Option<u64>>,
    cycle_id: Sometimes<Option<u64>>,
    parent_issue_id: Sometimes<Option<u64>>,
    estimate: Sometimes<Option<f64>>,
    due_date: Sometimes<Option<Date>>,
    started_at: Sometimes<Option<Timestamp>>,
    completed_at: Sometimes<Option<Timestamp>>,
    canceled_at: Sometimes<Option<Timestamp>>,
    archived_at: Sometimes<Option<Timestamp>>,
}

#[derive(Fill)]
#[fills(Comment)]
struct EditComment {
    body: Sometimes<String>,
    edited_at: Sometimes<Option<Timestamp>>,
}

use Sometimes::Present;

struct Show {
    sam: User,
    mia: User,
    leo: User,
    workspace: Workspace,
    core: Team,
    states: Vec<WorkflowState>,
    labels: HashMap<&'static str, Label>,
    platform: Project,
    beta: ProjectMilestone,
    cycle1: Cycle,
    design: Team,
    design_states: Vec<WorkflowState>,
    issues: HashMap<u64, Issue>,
    design_issue: Option<Issue>,
}

const DEFAULT_STATES: [(&str, &str, &str); 6] = [
    ("Triage", "triage", "#94a3b8"),
    ("Backlog", "backlog", "#64748b"),
    ("Todo", "unstarted", "#475569"),
    ("In Progress", "started", "#facc15"),
    ("Done", "completed", "#10b981"),
    ("Canceled", "canceled", "#ef4444"),
];

fn base() -> Timestamp {
    "2026-02-02T09:00:00Z".parse().unwrap()
}

/// `$p23_at($minute)`.
fn at(app: &Application, minute: i64) {
    app.travel_to(base() + minute.minutes());
}

fn day(date: &str) -> Date {
    date.parse().unwrap()
}

impl Show {
    fn state(&self, name: &str) -> &WorkflowState {
        self.states.iter().find(|state| state.name == name).unwrap()
    }

    async fn door(&self, user: &User) -> laravel::Result<CurrentWorkspace> {
        Ok(CurrentWorkspace::for_member(self.workspace.clone(), user.id)
            .await?
            .expect("a member"))
    }

    /// The issue as stored now.
    async fn issue(&self, ws: &CurrentWorkspace, number: u64) -> laravel::Result<Issue> {
        let id = self.issues[&number].id;
        Ok(ws
            .query::<Issue>()
            .filter(Issue::id.eq(id))
            .first()
            .await?
            .expect("the issue"))
    }

    /// `IssueWriteController@update`: snapshot, stamps, milestone rule, write, labels, record.
    async fn patch(
        &self,
        actor: &User,
        number: u64,
        mut changes: Changes,
        labels: Option<Vec<u64>>,
    ) -> laravel::Result<()> {
        let ws = self.door(actor).await?;
        let issue = self.issue(&ws, number).await?;
        let before = activity::snapshot(&ws, &issue).await?;
        if let Present(state_id) = changes.workflow_state_id {
            let state = self.states.iter().find(|state| state.id == state_id).unwrap();
            let stamps = transitions::stamps(&state.kind, &issue);
            changes.started_at = stamps.started_at.map_or(Sometimes::Absent, |at| Present(Some(at)));
        }
        if let Present(project) = changes.project_id {
            let milestone = milestone::effective(&ws, Some(&issue), project, issue.project_milestone_id).await?;
            changes.project_milestone_id = Present(milestone);
        }
        db::transaction(async |_| {
            let after = ws.update(&issue, changes).await?;
            if let Some(ids) = &labels {
                ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                    .sync(ids)
                    .await?;
            }
            activity::record(&ws, &after, &before, Some(actor.id)).await
        })
        .await
    }

    async fn plan(&self, number: u64, content: &str, libs: Option<Value>, version: u32, current: bool) {
        create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE,
            planable_id: self.issues[&number].id,
            format: "html",
            content: content,
            libs: libs,
            version: version,
            is_current: current,
        })
        .await
        .unwrap();
    }

    async fn relate(&self, source: &Issue, target: &Issue, kind: &str) -> laravel::Result<()> {
        create!(IssueRelation::factory() {
            source_issue_id: source.id,
            target_issue_id: target.id,
            kind: kind,
            created_by_user_id: self.sam.id,
        })
        .await?;
        Ok(())
    }

    async fn plain_issue(&self, number: u64, title: &str, state: &str) -> laravel::Result<Issue> {
        Issue::factory()
            .in_team(&self.core, self.state(state), &self.sam)
            .create()
            .number(number)
            .title(title)
            .await
    }
}

/// Everything the dump section builds up to and including `$p23_dump('inertia-issues-show.json')`.
async fn show_dataset(app: &Application) -> laravel::Result<Show> {
    at(app, 1);
    let mut users = Vec::new();
    for (name, email) in [
        ("Sam Owner", "sam@show.test"),
        ("Mia Member", "mia@show.test"),
        ("Leo Leaver", "leo@show.test"),
    ] {
        users.push(
            create!(User::factory() {
                name: name,
                email: email,
                email_verified_at: laravel::now(),
            })
            .await?,
        );
    }
    let [sam, mia, leo]: [User; 3] = users.try_into().unwrap();

    at(app, 2);
    let workspace = create!(Workspace::factory() {
        name: "Show Lab",
        slug: "show-lab",
        owner: &sam,
        join_policy: "request",
    })
    .await?;
    for (user, role) in [(&sam, "owner"), (&mia, "member"), (&leo, "member")] {
        join(&workspace, user, role).await?;
    }

    at(app, 3);
    let mut teams = Vec::new();
    let mut team_states = Vec::new();
    for (name, key, color) in [("Core", "SHW", "#6366f1"), ("Design", "DSG", "#ec4899")] {
        let team = create!(Team::factory() {
            workspace: &workspace,
            name: name,
            key: key,
            color: color,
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
        teams.push(team);
        team_states.push(states);
    }
    let [core, design]: [Team; 2] = teams.try_into().unwrap();
    let design_states = team_states.pop().unwrap();
    let states = team_states.pop().unwrap();

    at(app, 4);
    let mut labels = HashMap::new();
    for (name, color) in [("bug", "#ef4444"), ("feature", "#22c55e"), ("docs", "#3b82f6")] {
        labels.insert(
            name,
            create!(Label::factory() { team: &core, name: name, color: color }).await?,
        );
    }
    create!(Label::factory() { team: &design, name: "ux", color: "#a855f7" }).await?;
    let platform = create!(Project::factory() {
        workspace: &workspace,
        name: "Platform",
        slug: "platform",
        creator_user_id: sam.id,
        color: "#0ea5e9",
        icon: "rocket",
    })
    .await?;
    create!(Project::factory() {
        workspace: &workspace,
        name: "Website",
        slug: "website",
        creator_user_id: sam.id,
        color: "#f97316",
        icon: "globe",
    })
    .await?;
    let beta = create!(ProjectMilestone::factory() { project: &platform, name: "Beta", sort_order: 0_u32 }).await?;
    let cycle1 = create!(Cycle::factory() {
        team: &core,
        name: "Sprint 1",
        number: 1_u32,
        starts_at: "2026-01-26T00:00:00Z".parse::<Timestamp>().unwrap(),
        ends_at: "2026-02-09T00:00:00Z".parse::<Timestamp>().unwrap(),
    })
    .await?;
    create!(Cycle::factory() {
        team: &core,
        name: "Sprint 2",
        number: 2_u32,
        starts_at: "2026-02-09T00:00:00Z".parse::<Timestamp>().unwrap(),
        ends_at: "2026-02-23T00:00:00Z".parse::<Timestamp>().unwrap(),
    })
    .await?;

    let mut show = Show {
        sam,
        mia,
        leo,
        workspace,
        core,
        states,
        labels,
        platform,
        beta,
        cycle1,
        design,
        design_states,
        issues: HashMap::new(),
        design_issue: None,
    };
    show.main_issue(app).await?;
    show.other_issues(app).await?;
    show.relations_comments_resources_plans(app).await?;
    Ok(show)
}

impl Show {
    /// SHW-1 through what the routes do: create, PATCH, the milestone (the MCP shape), PATCH.
    async fn main_issue(&mut self, app: &Application) -> laravel::Result<()> {
        let ws = self.door(&self.sam).await?;
        at(app, 10);
        let issue = Issue::factory()
            .in_team(&self.core, self.state("Triage"), &self.sam)
            .create()
            .number(1_u64)
            .title("Full issue")
            .priority(3_u8)
            .description("First line\n\nSecond paragraph with <b>markup</b> & ünïcode")
            .await?;
        activity::created(&ws, &issue, Some(self.sam.id)).await?;
        self.issues.insert(1, issue);

        at(app, 11);
        self.patch(
            &self.sam,
            1,
            Changes {
                workflow_state_id: Present(self.state("In Progress").id),
                priority: Present(2),
                assignee_user_id: Present(Some(self.mia.id)),
                project_id: Present(Some(self.platform.id)),
                cycle_id: Present(Some(self.cycle1.id)),
                estimate: Present(Some(3.0)),
                due_date: Present(Some(day("2026-03-01"))),
                ..Changes::default()
            },
            Some(vec![self.labels["bug"].id]),
        )
        .await?;

        at(app, 12);
        let issue = self.issue(&ws, 1).await?;
        let before = activity::snapshot(&ws, &issue).await?;
        let after = ws
            .update(
                &issue,
                Changes {
                    project_milestone_id: Present(Some(self.beta.id)),
                    ..Changes::default()
                },
            )
            .await?;
        activity::record(&ws, &after, &before, Some(self.sam.id)).await?;

        at(app, 13);
        self.patch(
            &self.mia,
            1,
            Changes {
                title: Present("Full issue, renamed".to_owned()),
                description: Present(Some("A new description".to_owned())),
                ..Changes::default()
            },
            Some(vec![self.labels["bug"].id, self.labels["feature"].id]),
        )
        .await
    }

    async fn other_issues(&mut self, app: &Application) -> laravel::Result<()> {
        let full = self.issues[&1].id;
        at(app, 14);
        let issue = self.plain_issue(2, "Parent issue", "Backlog").await?;
        self.issues.insert(2, issue);
        at(app, 15);
        let child = Issue::factory()
            .in_team(&self.core, self.state("Todo"), &self.sam)
            .create()
            .number(3_u64)
            .title("Child one")
            .parent_issue_id(full)
            .priority(1_u8)
            .assignee_user_id(self.mia.id)
            .await?;
        self.issues.insert(3, child);
        at(app, 16);
        let child = Issue::factory()
            .in_team(&self.core, self.state("Done"), &self.sam)
            .create()
            .number(4_u64)
            .title("Child two")
            .parent_issue_id(full)
            .await?;
        self.issues.insert(4, child);
        for (number, title) in [
            (5, "Blocker"),
            (6, "Downstream"),
            (7, "Related A"),
            (8, "Related B"),
            (9, "Original"),
            (10, "Trashed target"),
            (11, "Points at trashed"),
            (12, "Left author"),
            (13, "Big plan"),
        ] {
            at(app, 16 + number);
            let state = if number % 2 == 0 { "Todo" } else { "In Progress" };
            let issue = self.plain_issue(number, title, state).await?;
            self.issues.insert(number, issue);
        }
        at(app, 30);
        self.design_issue = Some(
            Issue::factory()
                .in_team(&self.design, &self.design_states[1], &self.sam)
                .create()
                .number(1_u64)
                .title("Design review")
                .await?,
        );
        // PHP: `$full->update(['parent_issue_id' => issue 2])`.
        let ws = self.door(&self.sam).await?;
        let issue = self.issue(&ws, 1).await?;
        ws.update(
            &issue,
            Changes {
                parent_issue_id: Present(Some(self.issues[&2].id)),
                ..Changes::default()
            },
        )
        .await?;
        Ok(())
    }

    async fn relations_comments_resources_plans(&mut self, app: &Application) -> laravel::Result<()> {
        let ws = self.door(&self.sam).await?;
        at(app, 31);
        let design = self.design_issue.clone().unwrap();
        let i = |number: u64| self.issues[&number].clone();
        self.relate(&i(1), &i(6), "blocks").await?;
        self.relate(&i(5), &i(1), "blocks").await?;
        self.relate(&i(1), &i(7), "related").await?;
        self.relate(&i(7), &i(1), "related").await?;
        self.relate(&i(8), &i(1), "related").await?;
        self.relate(&i(1), &i(9), "duplicate").await?;
        self.relate(&i(1), &design, "related").await?;

        let full = i(1);
        at(app, 32);
        let first = create!(Comment::factory() { issue_id: full.id, user_id: self.sam.id, body: "First comment" }).await?;
        at(app, 33);
        create!(Comment::factory() {
            issue_id: full.id,
            user_id: self.mia.id,
            body: "A reply",
            parent_comment_id: first.id,
        })
        .await?;
        at(app, 34);
        ws.update(
            &first,
            EditComment {
                body: Present("First comment (edited)".to_owned()),
                edited_at: Present(Some(laravel::now().into())),
            },
        )
        .await?;

        at(app, 35);
        let link = create!(IssueResource::factory() {
            issue_id: full.id,
            kind: "link",
            name: "Design doc",
            url: "https://example.com/design",
            created_by_user_id: self.sam.id,
        })
        .await?;
        activity::resource_added(&ws, &full, Some(self.sam.id), link.id, "link", "Design doc", Some("https://example.com/design"))
            .await?;
        at(app, 36);
        let file = create!(IssueResource::factory() {
            issue_id: full.id,
            kind: "file",
            name: "spec.pdf",
            url: Option::<String>::None,
            created_by_user_id: self.mia.id,
        })
        .await?;
        create!(Media::factory() {
            model_id: file.id,
            name: "spec",
            file_name: "hashed-name.pdf",
            mime_type: "application/x-empty",
            size: 0_u64,
        })
        .await?;
        activity::resource_added(&ws, &full, Some(self.mia.id), file.id, "file", "spec.pdf", None).await?;
        at(app, 37);
        create!(IssueResource::factory() {
            issue_id: full.id,
            kind: "link",
            is_plan: true,
            name: "Plan link",
            url: "https://example.com/plan",
        })
        .await?;
        at(app, 38);
        self.plan(1, "<h1>Plan v1</h1>", None, 1, false).await;
        at(app, 39);
        self.plan(
            1,
            "<h1>Plan v2</h1><p>Mermaid &amp; charts</p>",
            Some(json!(["mermaid", "chartjs"])),
            2,
            true,
        )
        .await;
        Ok(())
    }
}
