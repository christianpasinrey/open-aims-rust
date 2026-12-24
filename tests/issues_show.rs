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
use support::{join, php_dump::php_dump_dataset, two_workspaces};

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
            changes.started_at = stamps.started_at.map_or(Sometimes::Missing, |at| Present(Some(at)));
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
            (5_u64, "Blocker"),
            (6, "Downstream"),
            (7, "Related A"),
            (8, "Related B"),
            (9, "Original"),
            (10, "Trashed target"),
            (11, "Points at trashed"),
            (12, "Left author"),
            (13, "Big plan"),
        ] {
            at(app, 16 + i64::try_from(number).unwrap());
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
        let first =
            create!(Comment::factory() { issue_id: full.id, user_id: self.sam.id, body: "First comment" }).await?;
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
        activity::resource_added(
            &ws,
            &full,
            Some(self.sam.id),
            link.id,
            "link",
            "Design doc",
            Some("https://example.com/design"),
        )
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

// ---------------------------------------------------------------------------------------------
// Comparing with the fixtures

fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

fn page_document(response: &TestResponse) -> Value {
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    // Ours, not PHP's: the epic picker (`tests/epics.rs`).
    assert!(props.shift_remove("parent_candidates").is_some());
    assert!(props.shift_remove("support_ticket").is_some());
    // Criteria, deliveries and variants (`tests/review.rs`).
    assert!(props.shift_remove("review").is_some());
    assert!(props.shift_remove("changes").is_some());
    // What a link is for (`tests/links.rs`).
    for resource in props["issue"]["resources"].as_array_mut().unwrap() {
        assert!(resource.as_object_mut().unwrap().shift_remove("kind").is_some());
    }
    if let Some(parent) = props["issue"]["parent"].as_object_mut() {
        assert!(parent.shift_remove("id").is_some());
    }
    // What the client reads and sees (`tests/portal.rs`).
    let issue = props["issue"].as_object_mut().unwrap();
    assert!(issue.shift_remove("client_summary").is_some());
    assert_eq!(issue.shift_remove("client_sees_due_date"), Some(json!(false)));
    if let Some(project) = issue["project"].as_object_mut() {
        assert_eq!(project.shift_remove("has_client"), Some(json!(false)));
    }
    for comment in props["comments"].as_array_mut().unwrap() {
        let comment = comment.as_object_mut().unwrap();
        assert_eq!(comment.shift_remove("visibility"), Some(json!("internal")));
        assert_eq!(comment.shift_remove("from_client"), Some(json!(false)));
    }
    json!({ "component": page.component, "props": props, "url": page.url })
}

/// The dump's `normalize_document`, plus what the fixtures cannot hold stably: the host, the media
/// id and file name of a URL and the plan id of a plan URL (`$p23_scrub`).
fn normalize(document: &Value) -> Value {
    let mut ids = HashMap::new();
    scrub(&walk(
        &support::normalize::with_php_colors(document),
        None,
        "root",
        &mut ids,
    ))
}

thread_local! {
    static HOST: Regex = Regex::new(r"^https?://[^/]+").unwrap();
    static MEDIA: Regex = Regex::new(r"/(storage/\d+/[^/]+|files/(issue|project)/\d+)$").unwrap();
    static PLAN: Regex = Regex::new(r"/plans/\d+/raw$").unwrap();
}

fn scrub_text(text: &str) -> String {
    let text = HOST.with(|re| re.replace(text, "http://<host>").into_owned());
    let text = MEDIA.with(|re| re.replace(&text, "/storage/<media>/<file>").into_owned());
    PLAN.with(|re| re.replace(&text, "/plans/<plan>/raw").into_owned())
}

/// Applied to both sides: the actual page (whose host is the test app's) and the fixture (whose
/// host is already `<host>`).
fn scrub(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(scrub_text(text)),
        Value::Array(items) => Value::Array(items.iter().map(scrub).collect()),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), scrub(v))).collect()),
        other => other.clone(),
    }
}

fn expected(name: &str) -> Value {
    scrub(&fixture(name))
}

fn walk(value: &Value, key: Option<&str>, parent_name: &str, ids: &mut HashMap<String, Vec<i64>>) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let name = if v.is_object() || v.is_array() {
                        k.as_str()
                    } else {
                        parent_name
                    };
                    (k.clone(), walk(v, Some(k), name, ids))
                })
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(|v| walk(v, None, parent_name, ids)).collect()),
        Value::Number(number) if number.is_i64() || number.is_u64() => match key {
            Some(key) if key == "id" || key.ends_with("_id") => {
                let kind = singular(if key == "id" {
                    parent_name
                } else {
                    &key[..key.len() - 3]
                });
                let raw = number.as_i64().unwrap();
                let seen = ids.entry(kind.clone()).or_default();
                let ordinal = match seen.iter().position(|id| *id == raw) {
                    Some(index) => index + 1,
                    None => {
                        seen.push(raw);
                        seen.len()
                    }
                };
                Value::String(format!("<id:{kind}:{ordinal}>"))
            }
            _ => value.clone(),
        },
        _ => value.clone(),
    }
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies") {
        format!("{stem}y")
    } else if word.ends_with('s') && !word.ends_with("ss") {
        word[..word.len() - 1].to_owned()
    } else {
        word.to_owned()
    }
}

/// Asserts equality of values and then of key order (the pretty JSON).
fn assert_same(actual: &Value, expected: &Value, what: &str) {
    assert_eq!(actual, expected, "{what}: differs from the PHP fixture");
    assert_eq!(
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap(),
        "{what}: same values, but the keys are not in PHP's order"
    );
}

async fn page(app: &Application, user: &User, identifier: &str) -> Value {
    let response = app.get(format!("/issues/{identifier}")).acting_as(user).await;
    response.assert_ok();
    normalize(&page_document(&response))
}

/// D6: PHP renders `children` as `[]` (its eager load omits `parent_issue_id`); the port lists the
/// real children, shaped as PHP's map.
fn with_real_children(expected: &mut Value) {
    assert_eq!(expected["props"]["issue"]["children"], json!([]), "PHP's bug");
    expected["props"]["issue"]["children"] = json!([
        {
            "id": "<id:children:1>", "identifier": "SHW-3", "title": "Child one", "priority": 1,
            "state": { "name": "Todo", "type": "unstarted", "color": "#475569" },
            "assignee": { "id": "<id:assignee:1>", "name": "Mia Member" },
        },
        {
            "id": "<id:children:2>", "identifier": "SHW-4", "title": "Child two", "priority": 0,
            "state": { "name": "Done", "type": "completed", "color": "#10b981" },
            "assignee": null,
        },
    ]);
}

#[laravel::test(app = app_named_like_php)]
async fn the_page_of_a_full_issue_matches_php(app: Application) -> laravel::Result<()> {
    let show = show_dataset(&app).await?;
    at(&app, 40);

    let mut expected = expected("inertia-issues-show.json");
    with_real_children(&mut expected);

    assert_same(&page(&app, &show.sam, "SHW-1").await, &expected, "SHW-1");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The rest of the section, step by step

fn case<'a>(cases: &'a Value, name: &str) -> &'a Value {
    cases
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

/// A JSON request: its status and decoded body.
async fn json_get(app: &Application, user: &User, uri: &str) -> (u16, Value) {
    let response = app.get(uri).acting_as(user).header("accept", "application/json").await;
    (response.status().into(), response.json())
}

/// One case of `issues-preview.json`.
async fn assert_preview(app: &Application, user: &User, name: &str) {
    let cases = fixture("issues-preview.json");
    let case = case(&cases, name);
    let (status, body) = json_get(app, user, case["uri"].as_str().unwrap()).await;
    assert_eq!(i64::from(status), case["status"].as_i64().unwrap(), "{name}: status");
    if status == 200 {
        assert_same(&normalize(&body), &scrub(&case["body"]), &format!("preview {name}"));
    } else if name != "bad_identifier" {
        // PHP's router answers an identifier that does not match its route pattern with its own text.
        assert_eq!(body["message"], case["body"]["message"], "{name}: message");
    }
}

async fn second_round(app: &Application, show: &Show) -> laravel::Result<()> {
    let (sam, mia) = (&show.sam, &show.mia);
    let _ = mia;
    let ws = show.door(sam).await?;
    // Second round: every remaining activity kind, then archive.
    at(app, 41);
    show.patch(
        sam,
        1,
        Changes {
            assignee_user_id: Present(None),
            project_id: Present(None),
            cycle_id: Present(None),
            priority: Present(0),
            estimate: Present(None),
            due_date: Present(None),
            ..Changes::default()
        },
        Some(vec![show.labels["feature"].id]),
    )
    .await?;
    at(app, 42);
    let link = ws
        .query::<IssueResource>()
        .filter(IssueResource::name.eq("Design doc"))
        .first()
        .await?
        .expect("the link");
    ws.force_delete(&link).await?;
    activity::resource_removed(&ws, &show.issues[&1], Some(sam.id), "link", "Design doc").await?;
    for (minute, actor, archive) in [(43, sam, true), (44, sam, false), (45, mia, true)] {
        at(app, minute);
        let issue = show.issue(&ws, 1).await?;
        let archived_at = archive.then(|| laravel::now().into());
        ws.update(
            &issue,
            Changes {
                archived_at: Present(archived_at),
                ..Changes::default()
            },
        )
        .await?;
        activity::archived(&ws, &issue, Some(actor.id), archive).await?;
    }
    at(app, 46);
    let mut archived = expected("inertia-issues-show-archived.json");
    with_real_children(&mut archived);
    assert_same(&page(app, sam, "SHW-1").await, &archived, "archived SHW-1");
    Ok(())
}

async fn left_author(app: &Application, show: &Show) -> laravel::Result<()> {
    let (sam, mia) = (&show.sam, &show.mia);
    let _ = mia;
    // An author who has left the workspace.
    at(app, 47);
    show.patch(
        &show.leo,
        12,
        Changes {
            title: Present("Left author (renamed)".to_owned()),
            ..Changes::default()
        },
        None,
    )
    .await?;
    at(app, 48);
    create!(Comment::factory() { issue_id: show.issues[&12].id, user_id: show.leo.id, body: "Goodbye" }).await?;
    WorkspaceMember::query()
        .filter(WorkspaceMember::workspace_id.eq(show.workspace.id) & WorkspaceMember::user_id.eq(show.leo.id))
        .delete()
        .await?;
    at(app, 49);
    // Deviation: PHP shows a departed member as the author and actor; the port shows `null` (a user
    // is shown only while a member of the workspace).
    let mut left = expected("inertia-issues-show-left-author.json");
    assert_eq!(left["props"]["comments"][0]["user"]["name"], "Leo Leaver");
    left["props"]["comments"][0]["user"] = Value::Null;
    left["props"]["activities"][0]["actor"] = Value::Null;
    assert_same(&page(app, sam, "SHW-12").await, &left, "SHW-12 (left author)");
    Ok(())
}

async fn big_plan_and_minimal(app: &Application, show: &Show) -> laravel::Result<()> {
    let (sam, mia) = (&show.sam, &show.mia);
    let _ = mia;
    let ws = show.door(sam).await?;
    // A plan over 200 KiB is not sent inline.
    at(app, 50);
    show.plan(13, &"x".repeat(205 * 1024), Some(json!(["mermaid"])), 1, true)
        .await;
    assert_same(
        &page(app, sam, "SHW-13").await,
        &expected("inertia-issues-show-big-plan.json"),
        "SHW-13 (big plan)",
    );

    // An issue with nothing optional.
    at(app, 51);
    let minimal = Issue::factory()
        .in_team(&show.core, show.state("Triage"), sam)
        .create()
        .number(14_u64)
        .title("Minimal issue")
        .await?;
    activity::created(&ws, &minimal, Some(sam.id)).await?;
    at(app, 52);
    assert_same(
        &page(app, sam, "SHW-14").await,
        &expected("inertia-issues-show-minimal.json"),
        "SHW-14 (minimal)",
    );
    assert_preview(app, sam, "minimal").await;
    Ok(())
}

async fn trashed(app: &Application, show: &Show) -> laravel::Result<()> {
    let (sam, mia) = (&show.sam, &show.mia);
    let _ = mia;
    let ws = show.door(sam).await?;
    // A relation to an issue deleted afterwards, and the trashed issue itself.
    at(app, 53);
    show.relate(&show.issues[&11], &show.issues[&10], "blocks").await?;
    ws.trash(&show.issues[&10]).await?;
    at(app, 54);
    assert_preview(app, sam, "trashed").await;

    let errors = fixture("issues-show-errors.json");
    for name in [
        "trashed_issue",
        "unknown_number",
        "unknown_team",
        "team_of_another_workspace",
    ] {
        let case = case(&errors, name);
        let (status, body) = json_get(app, sam, case["uri"].as_str().unwrap()).await;
        assert_eq!(i64::from(status), case["status"].as_i64().unwrap(), "{name}");
        assert_eq!(body["message"], case["body"]["message"], "{name}");
    }
    let (status, _) = json_get(app, sam, "/issues/nonsense").await;
    assert_eq!(status, 404, "bad_identifier");

    // Deviation D5: PHP answers 500 for a relation whose other issue was deleted (its `target` is
    // null); the port skips the relation and renders the page.
    let case = case(&errors, "relation_to_a_trashed_issue");
    assert_eq!(case["status"], 500, "PHP's answer");
    let page = page(app, sam, "SHW-11").await;
    assert_eq!(page["props"]["issue"]["title"], "Points at trashed");
    assert_eq!(
        page["props"]["relations"],
        json!({ "blocks": [], "blocked_by": [], "related": [], "duplicate_of": [] })
    );
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn every_other_page_and_the_preview_match_php(app: Application) -> laravel::Result<()> {
    // The workspace of `ENG-1` in the errors fixture: another workspace's team.
    php_dump_dataset(&app).await?;
    let show = show_dataset(&app).await?;
    let (sam, mia) = (&show.sam, &show.mia);

    // Previews, before the second round of writes.
    at(&app, 40);
    for name in [
        "full",
        "lowercase_key",
        "other_team_issue",
        "unknown_team",
        "unknown_number",
        "team_of_another_workspace",
        "bad_identifier",
    ] {
        assert_preview(&app, sam, name).await;
    }
    assert_preview(&app, mia, "state_only").await;
    Box::pin(second_round(&app, &show)).await?;
    Box::pin(left_author(&app, &show)).await?;
    Box::pin(big_plan_and_minimal(&app, &show)).await?;
    Box::pin(trashed(&app, &show)).await
}

// ---------------------------------------------------------------------------------------------
// PHP's `IssueDetailControllerTest.php` and `tests/Unit/PlanModelTest.php`

async fn props_of(app: &Application, user: &User, identifier: &str) -> Value {
    let response = app.get(format!("/issues/{identifier}")).acting_as(user).await;
    response.assert_ok();
    Value::Object(response.assert_inertia().page().props.clone())
}

#[laravel::test]
async fn returns_200_for_an_existing_issue(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let response = app.get("/issues/AAA-2").acting_as(&a.user).await;
    response.assert_ok();
    let page = response.assert_inertia();
    assert_eq!(page.page().component, "issues/Show");
    let props = Value::Object(page.page().props.clone());
    assert_eq!(props["issue"]["title"], "AAA-2");
    assert_eq!(props["issue"]["identifier"], "AAA-2");
    Ok(())
}

#[laravel::test]
async fn returns_404_for_a_non_existent_issue(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    app.get("/issues/AAA-9999").acting_as(&a.user).await.assert_not_found();
    Ok(())
}

/// PHP's "payload includes ... children" test, and its `->todo()` one: the real children are listed
/// (decision D6; PHP's `has('issue.children')` assertion is the relaxed one, because its eager load
/// drops them).
#[laravel::test]
async fn payload_includes_state_priority_assignee_creator_project_labels_parent_and_children(
    app: Application,
) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let project = create!(Project::factory() { workspace: &a.workspace, creator_user_id: a.user.id }).await?;
    let label = create!(Label::factory() { team: &a.team }).await?;
    let parent = &a.issues[0];
    let issue = Issue::factory()
        .in_team(&a.team, &a.states[3], &a.user)
        .create()
        .number(10_u64)
        .title("detail-target")
        .priority(1_u8)
        .assignee_user_id(a.user.id)
        .project_id(project.id)
        .parent_issue_id(parent.id)
        .await?;
    create!(IssueLabel::factory() { issue_id: issue.id, label_id: label.id }).await?;
    let grandchild = Issue::factory()
        .in_team(&a.team, &a.states[1], &a.user)
        .create()
        .number(11_u64)
        .title("grandchild")
        .parent_issue_id(issue.id)
        .await?;
    // PHP's sanity check on the relation.
    assert_eq!(
        a.door()
            .await?
            .query::<Issue>()
            .filter(Issue::parent_issue_id.eq(issue.id))
            .count()
            .await?,
        1
    );

    let props = props_of(&app, &a.user, "AAA-10").await;
    let issue = &props["issue"];
    assert_eq!(issue["title"], "detail-target");
    assert_eq!(issue["priority"], 1);
    assert_eq!(issue["state"]["type"], "started");
    assert_eq!(issue["assignee"]["id"], a.user.id);
    assert_eq!(issue["creator"]["id"], a.user.id);
    assert_eq!(issue["project"]["id"], project.id);
    assert_eq!(issue["labels"].as_array().unwrap().len(), 1);
    assert_eq!(
        issue["parent"],
        json!({ "id": a.issues[0].id, "identifier": "AAA-1", "title": "AAA-1" })
    );
    assert_eq!(
        issue["children"].as_array().unwrap().len(),
        1,
        "the todo test: PHP renders none"
    );
    assert_eq!(issue["children"][0]["id"], grandchild.id);
    assert_eq!(issue["children"][0]["identifier"], "AAA-11");
    Ok(())
}

#[laravel::test]
async fn the_github_props_are_empty_until_phase_5(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let props = props_of(&app, &a.user, "AAA-1").await;
    for key in [
        "legacy_linked_pull_requests",
        "linked_branches",
        "linked_pull_requests",
        "available_github_sources",
    ] {
        assert_eq!(props[key], json!([]), "{key}");
    }
    Ok(())
}

#[laravel::test]
async fn passes_the_current_plan_props_with_libs_to_the_issue_page(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    create!(Plan::factory() {
        planable_type: ISSUE_PLANABLE,
        planable_id: a.issues[0].id,
        format: "html",
        content: "<p>plan body</p>",
        libs: json!(["mermaid"]),
        version: 1_u32,
    })
    .await?;

    let issue = &props_of(&app, &a.user, "AAA-1").await["issue"];
    assert_eq!(issue["latest_plan"]["format"], "html");
    assert_eq!(issue["latest_plan"]["libs"], json!(["mermaid"]));
    assert_eq!(issue["latest_plan_content"], "<p>plan body</p>");
    Ok(())
}

/// `tests/Unit/PlanModelTest.php`: only the current plan is the issue's plan, and a plan without
/// libs has `null`.
#[laravel::test]
async fn returns_only_the_current_plan_via_the_issue(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for (content, version, current) in [("<p>v1</p>", 1_u32, false), ("<p>v2</p>", 2_u32, true)] {
        create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE,
            planable_id: a.issues[0].id,
            format: "html",
            content: content,
            version: version,
            is_current: current,
        })
        .await?;
    }

    let issue = &props_of(&app, &a.user, "AAA-1").await["issue"];
    assert_eq!(issue["latest_plan_content"], "<p>v2</p>");
    assert_eq!(issue["latest_plan"]["libs"], Value::Null);
    assert_eq!(issue["latest_plan"]["version"], 2);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Fix round 1: issues of another team of the workspace

async fn other_team_with_state(a: &support::WsFixture) -> laravel::Result<(Team, WorkflowState)> {
    let team = create!(Team::factory() { workspace: &a.workspace, name: "Design", key: "DSG" }).await?;
    let state =
        create!(WorkflowState::factory() { team: &team, name: "Todo", kind: "unstarted", position: 0_u16 }).await?;
    Ok((team, state))
}

/// A child of another team is listed under its own key, and the link goes to that child (PHP never
/// rendered children, so there is no PHP behaviour to keep here).
#[laravel::test]
async fn a_child_of_another_team_has_its_own_identifier(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let (design, state) = other_team_with_state(&a).await?;
    let child = Issue::factory()
        .in_team(&design, &state, &a.user)
        .create()
        .number(7_u64)
        .title("Design child")
        .parent_issue_id(a.issues[0].id)
        .await?;
    let same_team = Issue::factory()
        .in_team(&a.team, &a.states[1], &a.user)
        .create()
        .number(20_u64)
        .title("Same team child")
        .parent_issue_id(a.issues[0].id)
        .await?;

    let props = props_of(&app, &a.user, "AAA-1").await;
    let children = props["issue"]["children"].as_array().unwrap();
    assert_eq!(children.len(), 2);
    let listed: Vec<(&str, &Value)> = children
        .iter()
        .map(|row| (row["identifier"].as_str().unwrap(), &row["id"]))
        .collect();
    assert_eq!(listed, [("DSG-7", &json!(child.id)), ("AAA-20", &json!(same_team.id))]);

    // The link the page builds (`/issues/{identifier}`) opens that child.
    let target = props_of(&app, &a.user, "DSG-7").await;
    assert_eq!(target["issue"]["id"], child.id);
    assert_eq!(target["issue"]["title"], "Design child");
    Ok(())
}

/// PHP quirk kept (decision D7, PHP parity): `parent.identifier` uses the shown issue's team key even
/// when the parent belongs to another team, so the link built from it names another issue.
#[laravel::test]
async fn a_parent_of_another_team_keeps_the_shown_teams_key_as_php_does(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let (design, state) = other_team_with_state(&a).await?;
    let parent = Issue::factory()
        .in_team(&design, &state, &a.user)
        .create()
        .number(8_u64)
        .title("Design parent")
        .await?;
    let ws = a.door().await?;
    ws.update(
        &a.issues[1],
        Changes {
            parent_issue_id: Present(Some(parent.id)),
            ..Changes::default()
        },
    )
    .await?;

    let props = props_of(&app, &a.user, "AAA-2").await;
    assert_eq!(
        props["issue"]["parent"],
        json!({ "id": parent.id, "identifier": "AAA-8", "title": "Design parent" }),
        "PHP's `team.key-parent.number` with the shown issue's team, not `DSG-8`"
    );
    Ok(())
}

/// The URL of the current plan names the plan the page shows (the fixture replay scrubs the id).
#[laravel::test]
async fn the_plan_url_names_the_current_plan(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    for (version, current) in [(1_u32, false), (2_u32, true)] {
        create!(Plan::factory() {
            planable_type: ISSUE_PLANABLE,
            planable_id: a.issues[0].id,
            version: version,
            is_current: current,
        })
        .await?;
    }
    let plan = &props_of(&app, &a.user, "AAA-1").await["issue"]["latest_plan"];
    let id = plan["id"].as_u64().unwrap();
    assert!(plan["url"].as_str().unwrap().ends_with(&format!("/plans/{id}/raw")));
    assert_eq!(plan["version"], 2);
    Ok(())
}
