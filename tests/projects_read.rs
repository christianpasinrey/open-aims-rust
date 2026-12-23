//! The project read routes (PHP's `ProjectListController`, `ProjectDetailController`,
//! `ProjectPreviewController`, `ProjectMilestoneDetailController`), compared with the fixtures of
//! `tools/reference/sections/p3-4-projects-read.php`, plus PHP's own tests for them.
//!
//! The dataset below is that section's, step by step and minute by minute: keep the two in sync.
//! A member who left the workspace is shown by PHP and hidden by the port (D46, D47): those pages
//! are compared with the page as it was before the member left, with the user taken out.

mod support;

use std::collections::HashMap;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::issues::models::Issue;
use app::modules::media::models::{Media, PROJECT_RESOURCE_MEDIA};
use app::modules::plans::models::{PROJECT_PLANABLE, Plan};
use app::modules::projects::counts::{Archived, issue_counts};
use app::modules::projects::models::{
    Project, ProjectActivity, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};
use regex::Regex;
use serde_json::{Value, json};
use support::normalize::normalize as normalize_ids;
use support::{join, two_workspaces};

/// The Inertia `name` prop is the app name; the PHP fixtures were captured with `APP_NAME=Dermolinear`.
fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

fn base() -> Timestamp {
    "2026-03-02T09:00:00Z".parse().unwrap()
}

/// `$p34_at($minute)`.
fn at(app: &Application, minute: i64) {
    app.travel_to(base() + minute.minutes());
}

fn day(date: &str) -> Date {
    date.parse().unwrap()
}

fn instant(text: &str) -> Timestamp {
    text.parse().unwrap()
}

const DEFAULT_STATES: [(&str, &str, &str); 6] = [
    ("Triage", "triage", "#94a3b8"),
    ("Backlog", "backlog", "#64748b"),
    ("Todo", "unstarted", "#475569"),
    ("In Progress", "started", "#facc15"),
    ("Done", "completed", "#10b981"),
    ("Canceled", "canceled", "#ef4444"),
];

// ---------------------------------------------------------------------------------------------
// The dataset of the dump section

#[allow(dead_code)]
struct Proj {
    sam: User,
    mia: User,
    leo: User,
    dan: User,
    workspace: Workspace,
    core: Team,
    design: Team,
    states: Vec<WorkflowState>,
    design_states: Vec<WorkflowState>,
    platform: Project,
    website: Project,
    legacy: Project,
    minimal: Project,
    bigplan: Project,
    gone: Project,
    milestones: HashMap<&'static str, ProjectMilestone>,
    issues: HashMap<&'static str, Issue>,
}

impl Proj {
    async fn door(&self, user: &User) -> laravel::Result<CurrentWorkspace> {
        Ok(CurrentWorkspace::for_member(self.workspace.clone(), user.id)
            .await?
            .expect("a member"))
    }

    /// The member `leo` leaves the workspace: PHP has no route for it, the row is deleted.
    async fn leo_leaves(&self) -> laravel::Result<()> {
        WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.eq(self.workspace.id) & WorkspaceMember::user_id.eq(self.leo.id))
            .delete()
            .await?;
        Ok(())
    }
}

async fn make_user(name: &str, email: &str) -> laravel::Result<User> {
    create!(User::factory() { name: name, email: email, email_verified_at: laravel::now() }).await
}

/// Everything the dump section builds, up to the clock of its requests.
async fn proj_dataset(app: &Application) -> laravel::Result<Proj> {
    at(app, 1);
    let sam = make_user("Sam Owner", "sam@proj.test").await?;
    let mia = make_user("Mia Member", "mia@proj.test").await?;
    let leo = make_user("Leo Leaver", "leo@proj.test").await?;
    let dan = make_user("Dan Dev", "dan@proj.test").await?;

    at(app, 2);
    let workspace = create!(Workspace::factory() {
        name: "Proj Lab",
        slug: "p34-proj-lab",
        owner: &sam,
        join_policy: "request",
    })
    .await?;
    for (user, role) in [(&sam, "owner"), (&mia, "member"), (&leo, "member"), (&dan, "member")] {
        join(&workspace, user, role).await?;
    }

    at(app, 3);
    let mut teams = Vec::new();
    let mut team_states = Vec::new();
    for (name, key, color) in [("Core", "PRJ", "#6366f1"), ("Design", "DSG", "#ec4899")] {
        let team = create!(Team::factory() { workspace: &workspace, name: name, key: key, color: color }).await?;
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
    let mut labels: HashMap<&str, Label> = HashMap::new();
    for (name, color) in [("bug", "#ef4444"), ("feature", "#22c55e")] {
        labels.insert(
            name,
            create!(Label::factory() { team: &core, name: name, color: color }).await?,
        );
    }
    labels.insert(
        "ux",
        create!(Label::factory() { team: &design, name: "ux", color: "#a855f7" }).await?,
    );

    at(app, 5);
    let long = format!(
        "The platform rebuild, <b>phase one</b>: {}The end of it.",
        "a long description that goes on and on. ".repeat(8)
    );
    let platform = create!(Project::factory() {
        workspace: &workspace,
        name: "Platform",
        slug: "platform-core",
        description: long,
        state: "started",
        priority: 2_u8,
        lead_user_id: sam.id,
        creator_user_id: sam.id,
        start_date: day("2026-02-01"),
        target_date: day("2026-04-01"),
        color: "#0ea5e9",
        icon: "rocket",
    })
    .await?;
    let website = create!(Project::factory() {
        workspace: &workspace,
        name: "Website",
        slug: "website",
        state: "planned",
        lead_user_id: mia.id,
        creator_user_id: sam.id,
        target_date: day("2026-03-01"),
        color: "#f97316",
        icon: "globe",
    })
    .await?;
    let legacy = create!(Project::factory() {
        workspace: &workspace,
        name: "Legacy",
        slug: "legacy",
        description: "Wrap it up",
        state: "completed",
        lead_user_id: leo.id,
        creator_user_id: sam.id,
        start_date: day("2026-01-05"),
        target_date: day("2026-02-20"),
        completed_at: instant("2026-02-20T10:00:00Z"),
        color: "#64748b",
    })
    .await?;
    let ideas = create!(Project::factory() {
        workspace: &workspace,
        name: "Ideas",
        slug: "ideas",
        description: "Short and sweet",
        state: "backlog",
        creator_user_id: sam.id,
        color: "#a855f7",
    })
    .await?;
    let _ = ideas;
    let minimal = create!(Project::factory() {
        workspace: &workspace,
        name: "Minimal",
        slug: "minimal",
        creator_user_id: sam.id,
    })
    .await?;
    let bigplan = create!(Project::factory() {
        workspace: &workspace,
        name: "Big plan",
        slug: "bigplan",
        state: "paused",
        creator_user_id: sam.id,
    })
    .await?;
    let gone = create!(Project::factory() {
        workspace: &workspace,
        name: "Gone",
        slug: "gone",
        state: "started",
        creator_user_id: sam.id,
    })
    .await?;

    let ws = CurrentWorkspace::for_member(workspace.clone(), sam.id)
        .await?
        .expect("a member");
    ws.pivot(ProjectTeam::project_id, platform.id, ProjectTeam::team_id)
        .attach(&[core.id])
        .await?;
    ws.pivot(ProjectTeam::project_id, website.id, ProjectTeam::team_id)
        .attach(&[design.id])
        .await?;
    ws.pivot(ProjectTeam::project_id, legacy.id, ProjectTeam::team_id)
        .attach(&[core.id])
        .await?;
    ws.pivot(
        app::modules::projects::models::ProjectLabel::project_id,
        platform.id,
        app::modules::projects::models::ProjectLabel::label_id,
    )
    .attach(&[labels["bug"].id])
    .await?;
    for (project, user, role) in [
        (&platform, &sam, "lead"),
        (&platform, &mia, "contributor"),
        (&platform, &leo, "contributor"),
        (&legacy, &leo, "lead"),
        (&website, &mia, "lead"),
    ] {
        create!(ProjectMember::factory() { project_id: project.id, user_id: user.id, role: role }).await?;
    }

    let milestone = async |project: &Project,
                           name: &str,
                           order: u32,
                           target: Option<&str>,
                           completed: Option<&str>,
                           description: Option<&str>| {
        create!(ProjectMilestone::factory() {
            project: project,
            name: name,
            sort_order: order,
            target_date: target.map(day),
            completed_at: completed.map(instant),
            description: description.map(str::to_owned),
        })
        .await
    };
    let mut milestones = HashMap::new();
    milestones.insert(
        "alpha",
        milestone(
            &platform,
            "Alpha",
            0,
            Some("2026-02-15"),
            Some("2026-02-20T09:00:00Z"),
            Some("First cut"),
        )
        .await?,
    );
    milestones.insert(
        "beta",
        milestone(&platform, "Beta", 1, Some("2026-03-25"), None, Some("Public beta")).await?,
    );
    milestones.insert(
        "pilot",
        milestone(&platform, "Pilot", 2, Some("2026-03-05"), None, None).await?,
    );
    milestones.insert(
        "launch",
        milestone(&platform, "Launch", 3, Some("2026-03-20"), None, None).await?,
    );
    milestones.insert("someday", milestone(&platform, "Someday", 4, None, None, None).await?);
    let dropped = milestone(&platform, "Dropped", 5, Some("2026-03-30"), None, None).await?;
    ws.trash(&dropped).await?;
    milestone(&gone, "Gone milestone", 0, Some("2026-03-01"), None, None).await?;

    // ---- issues
    struct Spec {
        minute: i64,
        key: &'static str,
        team: u8,
        number: u64,
        title: &'static str,
        state: &'static str,
        project: Option<&'static str>,
        priority: u8,
        assignee: Option<&'static str>,
        milestone: Option<&'static str>,
        completed: Option<&'static str>,
        archived: Option<&'static str>,
        trashed: bool,
    }
    let spec = |minute,
                key,
                team,
                number,
                title,
                state,
                project,
                priority,
                assignee,
                milestone,
                completed,
                archived,
                trashed| Spec {
        minute,
        key,
        team,
        number,
        title,
        state,
        project,
        priority,
        assignee,
        milestone,
        completed,
        archived,
        trashed,
    };
    let specs = [
        spec(
            20,
            "1",
            0,
            1,
            "Ship API",
            "In Progress",
            Some("platform"),
            1,
            Some("mia"),
            Some("beta"),
            None,
            None,
            false,
        ),
        spec(
            21,
            "2",
            0,
            2,
            "Write docs",
            "Todo",
            Some("platform"),
            0,
            None,
            Some("beta"),
            None,
            None,
            false,
        ),
        spec(
            22,
            "3",
            0,
            3,
            "Fix auth",
            "Done",
            Some("platform"),
            2,
            Some("mia"),
            Some("beta"),
            Some("2026-03-01T10:00:00Z"),
            None,
            false,
        ),
        spec(
            23,
            "4",
            0,
            4,
            "Old task",
            "Done",
            Some("platform"),
            3,
            Some("leo"),
            Some("launch"),
            Some("2026-03-02T10:00:00Z"),
            None,
            false,
        ),
        spec(
            24,
            "5",
            0,
            5,
            "Another done",
            "Done",
            Some("platform"),
            4,
            Some("sam"),
            Some("launch"),
            None,
            None,
            false,
        ),
        spec(
            25,
            "6",
            0,
            6,
            "Overdue work",
            "Todo",
            Some("platform"),
            3,
            Some("sam"),
            Some("pilot"),
            None,
            None,
            false,
        ),
        spec(
            26,
            "7",
            0,
            7,
            "Archived one",
            "Done",
            Some("platform"),
            0,
            None,
            Some("beta"),
            Some("2026-03-02T11:00:00Z"),
            Some("2026-03-03T09:00:00Z"),
            false,
        ),
        spec(
            27,
            "8",
            0,
            8,
            "Trashed one",
            "Todo",
            Some("platform"),
            0,
            None,
            Some("beta"),
            None,
            None,
            true,
        ),
        spec(
            28,
            "9",
            1,
            1,
            "Design pass",
            "Backlog",
            Some("platform"),
            2,
            Some("sam"),
            None,
            None,
            None,
            false,
        ),
        spec(
            29,
            "10",
            1,
            2,
            "Design done",
            "Done",
            Some("platform"),
            1,
            None,
            Some("pilot"),
            Some("2026-03-04T10:00:00Z"),
            None,
            false,
        ),
        spec(
            30,
            "11",
            0,
            9,
            "Legacy cleanup",
            "Done",
            Some("legacy"),
            0,
            Some("leo"),
            None,
            Some("2026-02-19T10:00:00Z"),
            None,
            false,
        ),
    ];
    let mut issues = HashMap::new();
    for spec in specs {
        at(app, spec.minute);
        let (team, states) = if spec.team == 0 {
            (&core, &states)
        } else {
            (&design, &design_states)
        };
        let state = states.iter().find(|state| state.name == spec.state).unwrap();
        let project = spec
            .project
            .map(|slug| if slug == "platform" { &platform } else { &legacy });
        let user_of = |name: &str| match name {
            "mia" => mia.id,
            "leo" => leo.id,
            _ => sam.id,
        };
        let mut draft = Issue::factory()
            .in_team(team, state, &sam)
            .create()
            .number(spec.number)
            .title(spec.title)
            .priority(spec.priority);
        if let Some(project) = project {
            draft = draft.project_id(project.id);
        }
        if let Some(assignee) = spec.assignee {
            draft = draft.assignee_user_id(user_of(assignee));
        }
        if let Some(name) = spec.milestone {
            draft = draft.project_milestone_id(milestones[name].id);
        }
        if let Some(completed) = spec.completed {
            draft = draft.completed_at(instant(completed));
        }
        if let Some(archived) = spec.archived {
            draft = draft.archived_at(instant(archived));
        }
        let issue = draft.await?;
        if spec.trashed {
            ws.trash(&issue).await?;
        }
        issues.insert(spec.key, issue);
    }
    for (key, label) in [("1", "bug"), ("1", "feature"), ("9", "ux")] {
        create!(IssueLabel::factory() { issue_id: issues[key].id, label_id: labels[label].id }).await?;
    }

    // ---- the project's history
    let mut core = core;
    laravel::model::update!(core { issue_counter: 9_u64 }).await?;
    let mut design = design;
    laravel::model::update!(design { issue_counter: 2_u64 }).await?;

    let activity = async |app: &Application, minute: i64, kind: &str, actor: Option<&User>, payload: Option<Value>| {
        at(app, minute);
        create!(ProjectActivity::factory() {
            project_id: platform.id,
            actor_user_id: actor.map(|user| user.id),
            kind: kind,
            payload: payload,
            occurred_at: laravel::now(),
        })
        .await
    };
    let ms = |name: &str| json!({ "milestone_id": milestones[name].id, "milestone_name": milestones[name].name });
    activity(app, 40, "created", Some(&sam), None).await?;
    activity(app, 41, "milestone_added", Some(&sam), Some(ms("alpha"))).await?;
    let mut updated = ms("beta");
    updated["fields"] = json!(["name", "target_date"]);
    activity(app, 42, "milestone_updated", Some(&mia), Some(updated)).await?;
    activity(app, 43, "milestone_completed", Some(&sam), Some(ms("alpha"))).await?;
    activity(app, 44, "milestone_reopened", Some(&sam), Some(ms("alpha"))).await?;
    activity(
        app,
        45,
        "name_changed",
        Some(&sam),
        Some(json!({ "from": "Platform v0", "to": "Platform" })),
    )
    .await?;
    activity(app, 46, "description_changed", Some(&sam), None).await?;
    activity(
        app,
        47,
        "state_changed",
        Some(&mia),
        Some(json!({ "from": "planned", "to": "started" })),
    )
    .await?;
    activity(
        app,
        48,
        "priority_changed",
        Some(&mia),
        Some(json!({ "from": 0, "from_label": "No priority", "to": 2, "to_label": "High" })),
    )
    .await?;
    activity(
        app,
        49,
        "lead_set",
        Some(&sam),
        Some(json!({ "user_id": mia.id, "user_name": "Mia Member" })),
    )
    .await?;
    activity(app, 50, "lead_unset", Some(&sam), None).await?;
    activity(
        app,
        51,
        "lead_set",
        Some(&sam),
        Some(json!({ "user_id": sam.id, "user_name": "Sam Owner" })),
    )
    .await?;
    activity(
        app,
        52,
        "start_date_changed",
        Some(&sam),
        Some(json!({ "from": null, "to": "2026-02-01" })),
    )
    .await?;
    activity(
        app,
        53,
        "target_date_changed",
        Some(&sam),
        Some(json!({ "from": "2026-03-01", "to": "2026-04-01" })),
    )
    .await?;
    activity(
        app,
        54,
        "member_added",
        Some(&sam),
        Some(json!({ "user_id": leo.id, "user_name": "Leo Leaver" })),
    )
    .await?;
    activity(
        app,
        55,
        "member_removed",
        Some(&sam),
        Some(json!({ "user_id": mia.id, "user_name": "Mia Member" })),
    )
    .await?;
    activity(
        app,
        56,
        "label_added",
        Some(&sam),
        Some(json!({ "label_id": labels["bug"].id, "label_name": "bug", "label_color": "#ef4444" })),
    )
    .await?;
    activity(
        app,
        57,
        "label_removed",
        Some(&mia),
        Some(json!({ "label_id": labels["feature"].id, "label_name": "feature", "label_color": "#22c55e" })),
    )
    .await?;
    activity(app, 58, "trashed", Some(&leo), None).await?;
    activity(app, 59, "restored", Some(&sam), None).await?;
    activity(app, 60, "mystery", None, Some(json!({ "note": "unknown kind" }))).await?;

    // ---- resources: PHP writes each with its activity through the real routes
    let resource = async |app: &Application, minute: i64, kind: &str, name: &str, url: Option<&str>, by: &User| {
        at(app, minute);
        let resource = create!(ProjectResource::factory() {
            project_id: platform.id,
            kind: kind,
            name: name,
            url: url.map(str::to_owned),
            created_by_user_id: by.id,
        })
        .await?;
        let payload = match (kind, url) {
            ("link", Some(url)) => json!({
                "resource_id": resource.id, "resource_type": "link", "resource_name": name, "resource_url": url,
            }),
            _ => json!({ "resource_id": resource.id, "resource_type": kind, "resource_name": name }),
        };
        create!(ProjectActivity::factory() {
            project_id: platform.id,
            actor_user_id: by.id,
            kind: "resource_added",
            payload: payload,
            occurred_at: laravel::now(),
        })
        .await?;
        Ok::<_, laravel::Error>(resource)
    };
    resource(app, 61, "link", "Design doc", Some("https://example.com/design"), &sam).await?;
    let file = resource(app, 62, "file", "spec.pdf", None, &mia).await?;
    create!(Media::factory() {
        model_type: PROJECT_RESOURCE_MEDIA,
        model_id: file.id,
        name: "spec",
        file_name: "hashed-name.pdf",
        mime_type: "application/x-empty",
        size: 0_u64,
    })
    .await?;
    resource(app, 63, "link", "Old notes", Some("https://example.com/notes"), &leo).await?;
    let temp = resource(app, 64, "link", "Temp", Some("https://example.com/temp"), &sam).await?;
    at(app, 65);
    ws.force_delete(&temp).await?;
    create!(ProjectActivity::factory() {
        project_id: platform.id,
        actor_user_id: sam.id,
        kind: "resource_removed",
        payload: json!({ "resource_type": "link", "resource_name": "Temp" }),
        occurred_at: laravel::now(),
    })
    .await?;

    // ---- plans
    let plan = async |app: &Application,
                      minute: i64,
                      project: &Project,
                      content: String,
                      libs: Option<Value>,
                      version: u32,
                      current: bool| {
        at(app, minute);
        create!(Plan::factory() {
            planable_type: PROJECT_PLANABLE,
            planable_id: project.id,
            format: "html",
            content: content,
            libs: libs,
            version: version,
            is_current: current,
        })
        .await
    };
    plan(app, 66, &platform, "<h1>Plan v1</h1>".to_owned(), None, 1, false).await?;
    plan(
        app,
        67,
        &platform,
        "<h1>Plan v2</h1><p>Mermaid &amp; charts</p>".to_owned(),
        Some(json!(["mermaid"])),
        2,
        true,
    )
    .await?;
    plan(
        app,
        68,
        &bigplan,
        "x".repeat(205 * 1024),
        Some(json!(["mermaid"])),
        1,
        true,
    )
    .await?;

    at(app, 70);
    ws.trash(&gone).await?;

    app.travel_to(instant("2026-03-10T12:00:00Z"));
    Ok(Proj {
        sam,
        mia,
        leo,
        dan,
        workspace,
        core,
        design,
        states,
        design_states,
        platform,
        website,
        legacy,
        minimal,
        bigplan,
        gone,
        milestones,
        issues,
    })
}

// ---------------------------------------------------------------------------------------------
// Comparing with the fixtures

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

thread_local! {
    static HOST: Regex = Regex::new(r"^https?://[^/]+").unwrap();
    static MEDIA: Regex = Regex::new(r"/(storage/\d+/[^/]+|files/(issue|project)/\d+)$").unwrap();
    static PLAN: Regex = Regex::new(r"/plans/\d+/raw$").unwrap();
    static MILESTONE: Regex = Regex::new(r"/milestones/\d+$").unwrap();
}

/// The media file name and id, the plan id and a milestone id in a URL are not stable in a fixture,
/// and the host differs: both sides drop them. Query parameters are sorted (Symfony's request does).
fn scrub(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            let text = HOST.with(|re| re.replace(text, "http://<host>").into_owned());
            let text = MEDIA.with(|re| re.replace(&text, "/storage/<media>/<file>").into_owned());
            let text = MILESTONE.with(|re| re.replace(&text, "/milestones/<id>").into_owned());
            let text = PLAN.with(|re| re.replace(&text, "/plans/<plan>/raw").into_owned());
            Value::String(match text.split_once('?') {
                Some((path, query)) if path.starts_with('/') => {
                    let mut pairs: Vec<&str> = query.split('&').collect();
                    pairs.sort_unstable();
                    format!("{path}?{}", pairs.join("&"))
                }
                _ => text,
            })
        }
        Value::Array(items) => Value::Array(items.iter().map(scrub).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), scrub(v))).collect()),
        other => other.clone(),
    }
}

fn expected(name: &str) -> Value {
    scrub(&fixture(name))
}

/// The page as `{component, props, url}`, without the `head` prop.
fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    json!({ "component": page.component, "props": props, "url": page.url })
}

/// Raw (ids as they are) answer of a page.
async fn raw_page(app: &Application, user: &User, uri: &str) -> Value {
    let response = app.get(uri).acting_as(user).await;
    response.assert_ok();
    page_document(&response)
}

fn normalized(document: &Value) -> Value {
    scrub(&normalize_ids(document))
}

async fn page(app: &Application, user: &User, uri: &str) -> Value {
    normalized(&raw_page(app, user, uri).await)
}

/// Asserts equality of values and then of key order (the pretty JSON).
fn assert_same(actual: &Value, expected: &Value, what: &str) {
    let mut differences = Vec::new();
    support::normalize::differences_between("", actual, expected, &mut differences);
    assert!(
        differences.is_empty(),
        "{what}: differs from the PHP fixture:\n{}",
        differences.join("\n")
    );
    assert_eq!(
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap(),
        "{what}: same values, but the keys are not in PHP's order"
    );
}

async fn json_get(app: &Application, user: &User, uri: &str) -> (u16, Value) {
    let response = app.get(uri).acting_as(user).header("accept", "application/json").await;
    (response.status().into(), response.json())
}

/// What the port does differently from PHP once `user` is no longer a member (D46, D47): the user is
/// `null` wherever the page names them, listed users disappear, and a payload that stored their name
/// shows `null`.
fn hide_user(value: &mut Value, user: &User) {
    let is_user = |value: &Value| {
        value.get("id") == Some(&json!(user.id))
            && (value.get("email") == Some(&json!(user.email)) || value.get("name") == Some(&json!(user.name)))
    };
    match value {
        Value::Array(items) => {
            items.retain(|item| !is_user(item));
            items.iter_mut().for_each(|item| hide_user(item, user));
        }
        Value::Object(map) => {
            if map.get("user_id") == Some(&json!(user.id)) && map.contains_key("user_name") {
                map.insert("user_name".to_owned(), Value::Null);
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if is_user(&map[&key]) {
                    map.insert(key, Value::Null);
                } else {
                    hide_user(map.get_mut(&key).unwrap(), user);
                }
            }
        }
        _ => {}
    }
}

fn props<'a>(document: &'a Value, key: &str) -> &'a Value {
    &document["props"][key]
}

// ---------------------------------------------------------------------------------------------
// Replays

#[laravel::test(app = app_named_like_php)]
async fn the_project_list_matches_php(app: Application) -> laravel::Result<()> {
    let proj = proj_dataset(&app).await?;
    for (uri, file) in [
        ("/projects", "inertia-projects-index.json"),
        (
            "/projects?team=prj&sort=target",
            "inertia-projects-index-team-target.json",
        ),
        (
            "/projects?status=Started&group=lead&sort=issues",
            "inertia-projects-index-status-issues.json",
        ),
        (
            "/projects?team=nope&sort=bogus&group=bogus&lead=abc&status=bogus",
            "inertia-projects-index-unknown.json",
        ),
    ] {
        assert_same(&page(&app, &proj.sam, uri).await, &expected(file), uri);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_project_page_matches_php(app: Application) -> laravel::Result<()> {
    let proj = proj_dataset(&app).await?;
    // An activity of a kind the page does not know is shown with its values blanked (fail closed).
    let mut full = expected("inertia-projects-show.json");
    assert_eq!(full["props"]["activities"][20]["kind"], "mystery");
    full["props"]["activities"][20]["payload"]["note"] = Value::Null;
    assert_same(
        &page(&app, &proj.sam, "/projects/platform-core").await,
        &full,
        "platform",
    );
    assert_same(
        &page(&app, &proj.sam, "/projects/minimal").await,
        &expected("inertia-projects-show-minimal.json"),
        "minimal",
    );
    assert_same(
        &page(&app, &proj.sam, "/projects/bigplan?tab=issues").await,
        &expected("inertia-projects-show-big-plan.json"),
        "big plan",
    );
    assert_same(
        &page(&app, &proj.sam, "/projects/legacy?tab=bogus").await,
        &expected("inertia-projects-show-left-lead.json"),
        "legacy",
    );
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_milestone_pages_match_php(app: Application) -> laravel::Result<()> {
    let proj = proj_dataset(&app).await?;
    for (name, file) in [
        ("beta", "inertia-project-milestone.json"),
        ("pilot", "inertia-project-milestone-overdue.json"),
        ("launch", "inertia-project-milestone-done.json"),
        ("alpha", "inertia-project-milestone-completed.json"),
        ("someday", "inertia-project-milestone-unscheduled.json"),
    ] {
        let uri = format!("/projects/platform-core/milestones/{}", proj.milestones[name].id);
        assert_same(&page(&app, &proj.sam, &uri).await, &expected(file), name);
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_preview_matches_php(app: Application) -> laravel::Result<()> {
    let proj = proj_dataset(&app).await?;
    let cases = fixture("projects-preview.json");
    for case in cases.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        if name == "left_lead" {
            continue;
        }
        let (status, body) = json_get(&app, &proj.sam, case["uri"].as_str().unwrap()).await;
        assert_eq!(i64::from(status), case["status"].as_i64().unwrap(), "{name}: status");
        if status == 200 {
            assert_same(&normalized(&body), &scrub(&case["body"]), &format!("preview {name}"));
        } else {
            assert_eq!(body["message"], case["body"]["message"], "{name}: message");
        }
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_not_found_answers_match_php(app: Application) -> laravel::Result<()> {
    let proj = proj_dataset(&app).await?;
    let ids: HashMap<&str, u64> = HashMap::from([("beta", proj.milestones["beta"].id)]);
    for case in fixture("projects-read-errors.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let uri = case["uri"].as_str().unwrap();
        let uri = match name {
            "milestone_unknown_project" | "milestone_trashed_project" | "milestone_of_another_project" => {
                uri.replace("<id>", &ids["beta"].to_string())
            }
            "milestone_unknown" => uri.replace("<id>", "999999"),
            "milestone_trashed" => {
                let door = proj.door(&proj.sam).await?;
                let dropped = door
                    .query_with_trashed::<ProjectMilestone>()
                    .filter(ProjectMilestone::name.eq("Dropped"))
                    .first()
                    .await?
                    .expect("the trashed milestone");
                uri.replace("<id>", &dropped.id.to_string())
            }
            _ => uri.to_owned(),
        };
        let (status, body) = json_get(&app, &proj.sam, &uri).await;
        assert_eq!(i64::from(status), case["status"].as_i64().unwrap(), "{name}: status");
        if name != "milestone_not_numeric" {
            assert_eq!(body["message"], case["body"]["message"], "{name}: message");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// A member who left (D46, D47)

#[laravel::test(app = app_named_like_php)]
async fn a_member_who_left_is_shown_nowhere(app: Application) -> laravel::Result<()> {
    let proj = proj_dataset(&app).await?;
    let launch = format!("/projects/platform-core/milestones/{}", proj.milestones["launch"].id);
    let uris = [
        "/projects",
        "/projects/platform-core",
        "/projects/legacy",
        launch.as_str(),
    ];
    let mut before = Vec::new();
    for uri in uris {
        before.push(raw_page(&app, &proj.sam, uri).await);
    }
    let preview_before = json_get(&app, &proj.sam, "/projects/legacy/preview").await.1;
    proj.leo_leaves().await?;

    let leo = &proj.leo;
    for (uri, mut expected) in uris.into_iter().zip(before) {
        hide_user(&mut expected, leo);
        if uri == "/projects" {
            // PHP's own list of the workspace's members drops him too (its other lists keep him).
            let php = fixture("inertia-projects-index-left.json");
            assert!(!php["props"]["members"].to_string().contains("Leo Leaver"));
            assert!(php["props"]["projects"].to_string().contains("Leo Leaver"));
        }
        let after = raw_page(&app, &proj.sam, uri).await;
        if uri == "/projects/platform-core" {
            // His issue joins the unassigned bucket, which PHP keys by the user who is present.
            let buckets = expected["props"]["assignees"].as_array().unwrap().clone();
            let (sam, unassigned, mia) = (&buckets[0], &buckets[1], &buckets[2]);
            assert_eq!(unassigned["user"], Value::Null);
            let mut merged = unassigned.clone();
            merged["total"] = json!(3);
            merged["completed"] = json!(2);
            merged["percent"] = json!(67);
            expected["props"]["assignees"] = json!([merged, sam, mia]);
        }
        if uri == "/projects/legacy" {
            assert_eq!(after["props"]["assignees"][0]["user"], Value::Null);
        }
        assert_eq!(after, expected, "{uri}: the page after he left");
        assert!(!after.to_string().contains(&leo.email), "{uri} names the user who left");
    }

    let preview_after = json_get(&app, &proj.sam, "/projects/legacy/preview").await.1;
    let mut expected = preview_before;
    assert_eq!(expected["lead"]["name"], "Leo Leaver");
    expected["lead"] = Value::Null;
    assert_eq!(preview_after, expected);
    Ok(())
}

#[laravel::test]
async fn the_names_a_payload_stored_are_blanked_when_the_row_is_not_in_the_workspace(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "mine" }).await?;
    let foreign_label = create!(Label::factory() { team: &b.team, name: "secret-label" }).await?;
    let foreign_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let foreign_milestone =
        create!(ProjectMilestone::factory() { project: &foreign_project, name: "secret-ms" }).await?;
    for (kind, payload) in [
        ("lead_set", json!({ "user_id": b.user.id, "user_name": "secret-user" })),
        (
            "member_added",
            json!({ "user_id": b.user.id, "user_name": "secret-user" }),
        ),
        (
            "label_added",
            json!({ "label_id": foreign_label.id, "label_name": "secret-label", "label_color": "#fff" }),
        ),
        (
            "milestone_added",
            json!({ "milestone_id": foreign_milestone.id, "milestone_name": "secret-ms" }),
        ),
    ] {
        create!(ProjectActivity::factory() {
            project_id: project.id,
            actor_user_id: b.user.id,
            kind: kind,
            payload: payload,
        })
        .await?;
    }
    let page = raw_page(&app, &a.user, "/projects/mine").await;
    let text = page.to_string();
    for secret in ["secret-user", "secret-label", "secret-ms", b.user.email.as_str()] {
        assert!(!text.contains(secret), "the page names {secret}");
    }
    let activities = page["props"]["activities"].as_array().unwrap();
    assert_eq!(activities.len(), 4);
    assert!(activities.iter().all(|activity| activity["actor"].is_null()));
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// PHP's own tests

#[laravel::test]
async fn php_list_cases(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let list = async |uri: &str| raw_page(&app, &a.user, uri).await;

    let empty = list("/projects").await;
    assert_eq!(empty["component"], "projects/Index");
    assert_eq!(props(&empty, "projects"), &json!([]));

    let ops = create!(Team::factory() { workspace: &a.workspace, key: "OPS" }).await?;
    let started = create!(Project::factory() { workspace: &a.workspace, name: "S", state: "started" }).await?;
    let planned = create!(Project::factory() { workspace: &a.workspace, name: "P", state: "planned" }).await?;
    let banana = create!(Project::factory() { workspace: &a.workspace, name: "Banana", state: "completed" }).await?;
    let apple = create!(Project::factory() {
        workspace: &a.workspace, name: "Apple", state: "completed", lead_user_id: a.user.id,
    })
    .await?;
    let door = a.door().await?;
    door.pivot(ProjectTeam::project_id, started.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    door.pivot(ProjectTeam::project_id, planned.id, ProjectTeam::team_id)
        .attach(&[ops.id])
        .await?;

    let names = |page: &Value| -> Vec<String> {
        props(page, "projects")
            .as_array()
            .unwrap()
            .iter()
            .map(|project| project["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        names(&list("/projects").await),
        ["S", "P", "Apple", "Banana"],
        "status order, then name"
    );
    assert_eq!(names(&list("/projects?sort=name").await), ["Apple", "Banana", "P", "S"]);
    assert_eq!(names(&list("/projects?team=OPS").await), ["P"]);
    assert_eq!(
        names(&list("/projects?team=ops").await),
        ["P"],
        "the key is upper-cased"
    );
    assert_eq!(names(&list("/projects?status=started").await), ["S"]);
    assert_eq!(names(&list(&format!("/projects?lead={}", a.user.id)).await), ["Apple"]);
    assert_eq!(props(&list("/projects?group=lead").await, "filters")["group"], "lead");
    assert_eq!(props(&list("/projects?group=bogus").await, "filters")["group"], "none");
    let _ = (banana, apple);
    Ok(())
}

#[laravel::test]
async fn php_project_page_cases(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "demo-project" }).await?;
    assert_eq!(
        raw_page(&app, &a.user, "/projects/demo-project").await["props"]["tab"],
        "overview"
    );
    app.get("/projects/does-not-exist")
        .acting_as(&a.user)
        .await
        .assert_not_found();

    a.door()
        .await?
        .pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
        .attach(&[a.team.id])
        .await?;
    for (n, state) in [(10_u64, "Done"), (11, "Backlog")] {
        let state = a.states.iter().find(|candidate| candidate.name == state).unwrap();
        Issue::factory()
            .in_team(&a.team, state, &a.user)
            .create()
            .number(n)
            .project_id(project.id)
            .await?;
    }
    let page = raw_page(&app, &a.user, "/projects/demo-project?tab=issues").await;
    assert_eq!(page["props"]["tab"], "issues");
    assert_eq!(page["props"]["issues"].as_array().unwrap().len(), 2);
    assert_eq!(
        page["props"]["progress"],
        json!({ "total": 2, "completed": 1, "started": 0, "percent": 50 })
    );
    Ok(())
}

#[laravel::test]
async fn php_milestone_cases(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let other = create!(Project::factory() { workspace: &a.workspace }).await?;
    let alpha = create!(ProjectMilestone::factory() {
        project: &project, name: "Alpha", description: "First cut", target_date: day("2099-12-01"),
    })
    .await?;
    let beta = create!(ProjectMilestone::factory() { project: &project, name: "Beta", sort_order: 1_u32 }).await?;
    let foreign = create!(ProjectMilestone::factory() { project: &other, name: "Foreign" }).await?;
    let state = |name: &str| a.states.iter().find(|state| state.name == name).unwrap().clone();
    for (n, title, state_name, milestone) in [
        (10_u64, "shipped", "Done", Some(alpha.id)),
        (11, "pending", "Todo", Some(alpha.id)),
        (12, "elsewhere", "In Progress", Some(beta.id)),
        (13, "loose", "Todo", None),
    ] {
        let mut draft = Issue::factory()
            .in_team(&a.team, &state(state_name), &a.user)
            .create()
            .number(n)
            .title(title)
            .project_id(project.id);
        if let Some(id) = milestone {
            draft = draft.project_milestone_id(id);
        }
        draft.await?;
    }
    let page = raw_page(
        &app,
        &a.user,
        &format!("/projects/{}/milestones/{}", project.slug, alpha.id),
    )
    .await;
    assert_eq!(page["component"], "projects/milestones/Show");
    let props = &page["props"];
    assert_eq!(props["project"]["slug"], project.slug);
    assert_eq!(props["milestone"]["name"], "Alpha");
    assert_eq!(props["milestone"]["description"], "First cut");
    assert_eq!(props["milestone"]["target_date"], "2099-12-01");
    assert_eq!(props["milestone"]["status"], "on_track");
    assert_eq!(
        props["progress"],
        json!({ "total": 2, "completed": 1, "started": 0, "percent": 50 })
    );
    let mut titles: Vec<&str> = props["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, ["pending", "shipped"]);
    assert_eq!(props["state_breakdown"].as_array().unwrap().len(), 2);
    assert_eq!(props["milestones"].as_array().unwrap().len(), 2);

    // Overdue, completed, and "done" (every issue finished, nobody closed it: not overdue).
    let late = create!(ProjectMilestone::factory() { project: &project, name: "Late", target_date: day("2020-01-01") })
        .await?;
    let closed = create!(ProjectMilestone::factory() {
        project: &project, name: "Closed", target_date: day("2020-01-01"), completed_at: laravel::now(),
    })
    .await?;
    let finished =
        create!(ProjectMilestone::factory() { project: &project, name: "Finished", target_date: day("2020-01-01") })
            .await?;
    for n in [20_u64, 21] {
        Issue::factory()
            .in_team(&a.team, &state("Done"), &a.user)
            .create()
            .number(n)
            .project_id(project.id)
            .project_milestone_id(finished.id)
            .await?;
    }
    let status = async |id: u64| {
        raw_page(&app, &a.user, &format!("/projects/{}/milestones/{id}", project.slug)).await["props"]["milestone"]
            .clone()
    };
    assert_eq!(status(late.id).await["status"], "overdue");
    assert_eq!(status(closed.id).await["status"], "completed");
    let done = status(finished.id).await;
    assert_eq!(done["status"], "done");
    assert!(done["days_left"].as_i64().unwrap() < 0);

    // D37: an id that does not fit the column is a 404 too (PHP's `whereNumber` accepts it, then fails).
    app.get(format!("/projects/{}/milestones/99999999999999999999", project.slug))
        .acting_as(&a.user)
        .await
        .assert_not_found();

    // PHP's `whereNumber`: only ASCII digits name a milestone (final review m8: a `u64` parse took
    // `+5`); leading zeros are digits and name the same one.
    for id in [
        format!("+{}", late.id),
        format!("{}.0", late.id),
        format!("-{}", late.id),
    ] {
        app.get(format!("/projects/{}/milestones/{id}", project.slug))
            .acting_as(&a.user)
            .await
            .assert_not_found();
    }
    assert_eq!(
        raw_page(
            &app,
            &a.user,
            &format!("/projects/{}/milestones/00{}", project.slug, late.id)
        )
        .await["props"]["milestone"]["status"],
        "overdue"
    );

    // 404s: another project's milestone, another workspace's project.
    app.get(format!("/projects/{}/milestones/{}", project.slug, foreign.id))
        .acting_as(&a.user)
        .await
        .assert_not_found();
    let b_project = create!(Project::factory() { workspace: &b.workspace }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project, name: "Secret" }).await?;
    app.get(format!("/projects/{}/milestones/{}", b_project.slug, b_milestone.id))
        .acting_as(&a.user)
        .await
        .assert_not_found();

    // The milestones tab and the per-milestone progress of the project page.
    let page = raw_page(&app, &a.user, &format!("/projects/{}?tab=milestones", project.slug)).await;
    let milestones = &page["props"]["project"]["milestones"];
    assert_eq!(page["props"]["tab"], "milestones");
    assert_eq!(milestones[0]["name"], "Alpha");
    assert_eq!(milestones[0]["issue_count"], 2);
    assert_eq!(milestones[0]["completed_count"], 1);
    assert_eq!(milestones[0]["percent"], 50);
    assert_eq!(
        milestones[0]["target_date"], "2099-12-01T00:00:00.000000Z",
        "D50: a Carbon, not a date"
    );
    let beta_row = milestones
        .as_array()
        .unwrap()
        .iter()
        .find(|milestone| milestone["name"] == "Beta")
        .unwrap();
    assert_eq!(beta_row["issue_count"], 1);
    Ok(())
}

/// D46, one rule on both pages: the issues of an assignee who left the workspace count with the
/// unassigned ones, in a single bucket with `user: null` (PHP names the leaver in a bucket of their
/// own). The milestone page's Vue list is keyed by `user?.id ?? 0`, so two such buckets would clash.
#[laravel::test]
async fn a_leavers_issues_join_the_unassigned_bucket_on_both_pages(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let leaver = make_user("Lena Leaver", "lena@leaver.test").await?;
    join(&a.workspace, &leaver, "member").await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "buckets" }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "M" }).await?;
    let done = a.states.iter().find(|state| state.name == "Done").unwrap();
    let todo = a.states.iter().find(|state| state.name == "Todo").unwrap();
    for (n, state, assignee) in [
        (10_u64, todo, None),
        (11, done, Some(leaver.id)),
        (12, todo, Some(a.user.id)),
    ] {
        let mut draft = Issue::factory()
            .in_team(&a.team, state, &a.user)
            .create()
            .number(n)
            .project_id(project.id)
            .project_milestone_id(milestone.id);
        if let Some(user) = assignee {
            draft = draft.assignee_user_id(user);
        }
        draft.await?;
    }
    WorkspaceMember::query()
        .filter(WorkspaceMember::workspace_id.eq(a.workspace.id) & WorkspaceMember::user_id.eq(leaver.id))
        .delete()
        .await?;

    let uris = [
        "/projects/buckets".to_owned(),
        format!("/projects/buckets/milestones/{}", milestone.id),
    ];
    for uri in uris {
        let page = raw_page(&app, &a.user, &uri).await;
        let buckets = page["props"]["assignees"].as_array().unwrap();
        let unassigned: Vec<&Value> = buckets.iter().filter(|bucket| bucket["user"].is_null()).collect();
        assert_eq!(unassigned.len(), 1, "{uri}: exactly one unassigned bucket: {buckets:?}");
        assert_eq!(
            unassigned[0]["total"], 2,
            "{uri}: the unassigned and the leaver's issue"
        );
        assert_eq!(unassigned[0]["completed"], 1, "{uri}");
        assert_eq!(buckets.len(), 2, "{uri}");
        assert!(!page.to_string().contains(&leaver.email), "{uri}");
    }
    Ok(())
}

/// Every kind the project activity recorder (Task 3.2) writes is shown by the project page with its
/// payload, none blanked as an unknown kind.
#[laravel::test]
async fn the_project_page_shows_every_activity_the_recorder_writes(app: Application) -> laravel::Result<()> {
    use app::modules::projects::activity;
    let (a, _b) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let mate = make_user("Mate Lead", "mate@recorder.test").await?;
    join(&a.workspace, &mate, "member").await?;
    let mut project = create!(Project::factory() { workspace: &a.workspace, slug: "recorded", name: "Before" }).await?;
    let before = activity::snapshot(&project);
    laravel::model::update!(project {
        name: "After",
        description: "now described",
        state: "started",
        priority: 2_u8,
        lead_user_id: mate.id,
        start_date: day("2026-03-01"),
        target_date: day("2026-04-01"),
    })
    .await?;
    activity::created(&ws, &project, Some(a.user.id)).await?;
    activity::record(&ws, &project, &before, Some(a.user.id)).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "Recorded milestone" }).await?;
    activity::milestone_added(&ws, &project, &milestone, Some(a.user.id)).await?;
    activity::milestone_updated(&ws, &project, &milestone, &["name"], true, Some(a.user.id)).await?;
    // Task 3.3's kinds: trash and restore, members, labels.
    activity::trashed(&ws, &project, Some(a.user.id), laravel::now().into()).await?;
    activity::restored(&ws, &project, Some(a.user.id)).await?;
    activity::member_changed(&ws, &project, mate.id, true, Some(a.user.id)).await?;
    activity::member_changed(&ws, &project, mate.id, false, Some(a.user.id)).await?;
    let label = create!(Label::factory() { team: &a.team, name: "recorded-label", color: "#112233" }).await?;
    activity::label_changed(&ws, &project, label.id, true, Some(a.user.id)).await?;
    activity::label_changed(&ws, &project, label.id, false, Some(a.user.id)).await?;
    // Task 3.5's kinds are written by the resource routes themselves: drive them.
    app.post("/projects/recorded/resources")
        .acting_as(&a.user)
        .json(json!({ "type": "link", "name": "Spec", "url": "https://example.test/spec" }))
        .await
        .assert_redirect();
    let resource = ProjectResource::query().first().await?.expect("the link was added");
    app.delete(format!("/projects/recorded/resources/{}", resource.id))
        .acting_as(&a.user)
        .await
        .assert_redirect();
    // Review 3.4 N1: the two kinds the steps above do not produce, a milestone completed and the
    // lead cleared.
    let mut done = create!(ProjectMilestone::factory() { project: &project, name: "Done milestone" }).await?;
    laravel::model::update!(done {
        completed_at: Some(laravel::now())
    })
    .await?;
    activity::milestone_updated(&ws, &project, &done, &[], false, Some(a.user.id)).await?;
    let with_lead = activity::snapshot(&project);
    laravel::model::update!(project {
        lead_user_id: None::<u64>
    })
    .await?;
    activity::record(&ws, &project, &with_lead, Some(a.user.id)).await?;

    let page = raw_page(&app, &a.user, "/projects/recorded").await;
    let activities = page["props"]["activities"].as_array().unwrap();
    let kinds: Vec<&str> = activities
        .iter()
        .map(|activity| activity["kind"].as_str().unwrap())
        .collect();
    for kind in [
        "created",
        "name_changed",
        "description_changed",
        "state_changed",
        "priority_changed",
        "lead_set",
        "start_date_changed",
        "target_date_changed",
        "milestone_added",
        "milestone_updated",
        "milestone_reopened",
        "milestone_completed",
        "lead_unset",
        "trashed",
        "restored",
        "member_added",
        "member_removed",
        "label_added",
        "label_removed",
        "resource_added",
        "resource_removed",
    ] {
        assert!(kinds.contains(&kind), "{kind} not written: {kinds:?}");
    }
    for activity in activities {
        let kind = activity["kind"].as_str().unwrap();
        if matches!(
            kind,
            "created" | "description_changed" | "trashed" | "restored" | "lead_unset"
        ) {
            assert!(activity["payload"].is_null(), "{kind}");
        } else {
            let payload = activity["payload"].as_object().unwrap();
            assert!(
                payload.values().any(|value| !value.is_null()),
                "{kind} has its payload blanked: {payload:?}"
            );
        }
        assert_eq!(activity["actor"]["id"], a.user.id, "{kind}");
    }
    let lead = activities
        .iter()
        .find(|activity| activity["kind"] == "lead_set")
        .unwrap();
    assert_eq!(lead["payload"]["user_name"], "Mate Lead");
    for kind in ["member_added", "member_removed"] {
        let row = activities.iter().find(|activity| activity["kind"] == kind).unwrap();
        assert_eq!(row["payload"]["user_name"], "Mate Lead", "{kind}");
    }
    for kind in ["label_added", "label_removed"] {
        let row = activities.iter().find(|activity| activity["kind"] == kind).unwrap();
        assert_eq!(row["payload"]["label_name"], "recorded-label", "{kind}");
        assert_eq!(row["payload"]["label_color"], "#112233", "{kind}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Limits and counts

#[laravel::test]
async fn the_project_page_lists_at_most_500_issues_and_counts_only_those(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "big" }).await?;
    let done = a.states.iter().find(|state| state.name == "Done").unwrap();
    for n in 0..502_u64 {
        Issue::factory()
            .in_team(&a.team, done, &a.user)
            .create()
            .number(100 + n)
            .project_id(project.id)
            .await?;
    }
    let page = raw_page(&app, &a.user, "/projects/big").await;
    assert_eq!(page["props"]["issues"].as_array().unwrap().len(), 500);
    assert_eq!(page["props"]["progress"]["total"], 500);
    // The list counts every issue of the project, not the page's 500.
    let list = raw_page(&app, &a.user, "/projects").await;
    assert_eq!(list["props"]["projects"][0]["total_issues"], 502);
    Ok(())
}

#[laravel::test]
async fn issue_counts_follow_the_archived_rule(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace }).await?;
    let empty = create!(Project::factory() { workspace: &a.workspace }).await?;
    let done = a.states.iter().find(|state| state.name == "Done").unwrap();
    let todo = a.states.iter().find(|state| state.name == "Todo").unwrap();
    let ws = a.door().await?;
    for (n, state, archived, trashed) in [
        (10_u64, done, false, false),
        (11, todo, false, false),
        (12, done, true, false),
        (13, done, false, true),
    ] {
        let mut draft = Issue::factory()
            .in_team(&a.team, state, &a.user)
            .create()
            .number(n)
            .project_id(project.id);
        if archived {
            draft = draft.archived_at(laravel::now().timestamp());
        }
        let issue = draft.await?;
        if trashed {
            ws.trash(&issue).await?;
        }
    }
    let ids = [project.id, empty.id];
    assert_eq!(
        issue_counts(&ws, &ids, Archived::Included).await?,
        HashMap::from([(project.id, (3, 2))])
    );
    assert_eq!(
        issue_counts(&ws, &ids, Archived::Excluded).await?,
        HashMap::from([(project.id, (2, 1))])
    );
    assert!(issue_counts(&ws, &[], Archived::Included).await?.is_empty());
    Ok(())
}
