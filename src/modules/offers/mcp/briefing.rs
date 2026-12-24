use async_trait::async_trait;
use serde_json::{Value, json};

use std::cmp::Reverse;
use std::collections::HashMap;

use laravel::time::Timestamp;
use laravel::time::ToSpan;
use serde::Serialize;

use super::present::{blocked_reason, day_of};
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_int, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::clients::mcp::named::clients;
use crate::modules::clients::models::Client;
use crate::modules::cycles::mcp::start_of_day;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::priority::priority_name;
use crate::modules::offers::models::{ACCEPTED, Offer, OfferPackage, PENDING, REJECTED, SENT};
use crate::modules::offers::money::spoken_euros;
use crate::modules::offers::plan::{DevelopmentPlan, PlanStatus};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "What is on my plate — the one call for a spoken briefing (\"¿qué tengo hoy?\"). Returns a short `summary` to read aloud as is, then compact data: my open tasks by priority, progress of each team's current sprint, blocked packages of the development plan, comments clients wrote and package decisions they made in the last `days` days (default 7), and sent offers still waiting for the client. Follow up with issues-get, plan-get or offers-get for detail.";

const RULES: Rules = &[("days", "nullable|integer|min:1|max:60")];

pub struct Briefing;

#[async_trait]
impl Tool for Briefing {
    fn name(&self) -> &'static str {
        "briefing"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "days": {"description": "How far back to look for client comments and decisions (default 7, max 60).", "type": "integer"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(briefing(ctx, &arguments)).await)
    }
}

/// The rows of each list that grows without bound.
const ITEMS: usize = 5;
const DECISIONS: u64 = 10;
/// Characters of a comment.
const EXCERPT: usize = 140;
/// The tasks the summary names.
const SPOKEN: usize = 3;

/// The names the lists are told with.
struct Names {
    teams: HashMap<u64, String>,
    states: HashMap<u64, WorkflowState>,
    clients: HashMap<u64, Client>,
}

impl Names {
    async fn load(ws: &CurrentWorkspace) -> laravel::Result<Self> {
        let teams = ws.query::<Team>().get().await?;
        let states = ws.query::<WorkflowState>().get().await?;
        Ok(Self {
            teams: teams.into_iter().map(|team| (team.id, team.key)).collect(),
            states: states.into_iter().map(|state| (state.id, state)).collect(),
            clients: clients(ws).await?,
        })
    }

    fn identifier(&self, issue: &Issue) -> String {
        let key = self.teams.get(&issue.team_id).map_or("", String::as_str);
        format!("{key}-{}", issue.number)
    }

    fn client(&self, id: u64) -> String {
        self.clients
            .get(&id)
            .map(|client| client.display_name())
            .unwrap_or_default()
    }

    fn kind(&self, issue: &Issue) -> &str {
        self.states
            .get(&issue.workflow_state_id)
            .map_or("", |state| state.kind.as_str())
    }
}

#[derive(Serialize)]
struct Counted<T> {
    count: usize,
    items: Vec<T>,
}

#[derive(Serialize)]
struct Task {
    identifier: String,
    title: String,
    #[serde(skip)]
    level: u8,
    priority: Option<String>,
    state: Option<String>,
    project: Option<String>,
    due_date: Option<String>,
}

#[derive(Serialize)]
struct Sprint {
    team: String,
    number: u32,
    name: String,
    total: usize,
    completed: usize,
    days_left: i32,
}

#[derive(Serialize)]
struct BlockedPackage {
    title: String,
    client: String,
    offer: String,
    blocked_reason: String,
}

#[derive(Serialize)]
struct ClientComment {
    identifier: String,
    title: String,
    client: String,
    author: String,
    excerpt: String,
    created_at: Option<String>,
}

#[derive(Serialize)]
struct Decision {
    package: String,
    status: String,
    offer: String,
    client: String,
    price_cents: u64,
    decided_at: Option<String>,
}

#[derive(Serialize)]
struct PendingOffer {
    number: String,
    title: String,
    client: String,
    pending: usize,
    pending_cents: u64,
    sent_at: Option<String>,
    valid_until: Option<String>,
}

#[derive(Serialize)]
struct Briefed {
    days: i64,
    my_tasks: Counted<Task>,
    sprints: Vec<Sprint>,
    blocked_packages: Vec<BlockedPackage>,
    client_comments: Counted<ClientComment>,
    decisions: Vec<Decision>,
    pending_offers: Vec<PendingOffer>,
}

async fn briefing(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&Briefing, arguments)?;
    let days = args.get("days").map_or(7, php_int);
    let since: Timestamp = laravel::now().timestamp() - (days * 24).hours();
    let names = Names::load(&ws).await?;
    let briefed = Briefed {
        days,
        my_tasks: my_tasks(&ws, &names).await?,
        sprints: sprints(&ws, &names).await?,
        blocked_packages: blocked_packages(&ws, &names).await?,
        client_comments: client_comments(&ws, &names, since).await?,
        decisions: decisions(&ws, &names, since).await?,
        pending_offers: pending_offers(&ws, &names).await?,
    };
    let mut answer = json!({ "summary": briefed.summary() });
    if let (Some(answer), Value::Object(data)) = (
        answer.as_object_mut(),
        serde_json::to_value(&briefed).map_err(laravel::Error::from)?,
    ) {
        answer.extend(data);
    }
    Ok(answer)
}

async fn my_tasks(ws: &CurrentWorkspace, names: &Names) -> laravel::Result<Counted<Task>> {
    let open: Vec<u64> = names
        .states
        .values()
        .filter(|state| !matches!(state.kind.as_str(), "completed" | "canceled"))
        .map(|state| state.id)
        .collect();
    let mut mine = ws
        .query::<Issue>()
        .filter(Issue::assignee_user_id.eq(ws.user_id()) & Issue::archived_at.is_null())
        .filter(Issue::workflow_state_id.is_in(open))
        .get()
        .await?;
    // No priority goes last, and so does no date.
    mine.sort_by_key(|issue| {
        (
            if issue.priority == 0 { u8::MAX } else { issue.priority },
            issue.due_date.is_none(),
            issue.due_date,
            Reverse(issue.updated_at),
        )
    });
    let count = mine.len();
    mine.truncate(ITEMS);
    let projects = ws
        .query::<Project>()
        .filter(Project::id.is_in(mine.iter().filter_map(|issue| issue.project_id).collect::<Vec<_>>()))
        .get()
        .await?;
    let items = mine
        .into_iter()
        .map(|issue| Task {
            identifier: names.identifier(&issue),
            level: issue.priority,
            priority: priority_name(issue.priority),
            state: names
                .states
                .get(&issue.workflow_state_id)
                .map(|state| state.name.clone()),
            project: projects
                .iter()
                .find(|project| Some(project.id) == issue.project_id)
                .map(|project| project.name.clone()),
            due_date: issue.due_date.map(|day| day.to_string()),
            title: issue.title,
        })
        .collect();
    Ok(Counted { count, items })
}

async fn sprints(ws: &CurrentWorkspace, names: &Names) -> laravel::Result<Vec<Sprint>> {
    let now: Timestamp = laravel::now().into();
    let today = start_of_day(now);
    let cycles = ws
        .query::<Cycle>()
        .filter(Cycle::completed_at.is_null() & Cycle::starts_at.le(now) & Cycle::ends_at.ge(today))
        .order_by(Cycle::team_id)
        .order_by(Cycle::starts_at)
        .get()
        .await?;
    let issues = ws
        .query::<Issue>()
        .filter(Issue::cycle_id.is_in(cycles.iter().map(|cycle| Some(cycle.id)).collect::<Vec<_>>()))
        .filter(Issue::archived_at.is_null())
        .get()
        .await?;
    Ok(cycles
        .into_iter()
        .map(|cycle| {
            let inside: Vec<&Issue> = issues.iter().filter(|issue| issue.cycle_id == Some(cycle.id)).collect();
            Sprint {
                team: names.teams.get(&cycle.team_id).cloned().unwrap_or_default(),
                number: cycle.number,
                name: if cycle.name.is_empty() {
                    format!("Sprint {}", cycle.number)
                } else {
                    cycle.name.clone()
                },
                total: inside.len(),
                completed: inside.iter().filter(|issue| names.kind(issue) == "completed").count(),
                days_left: i32::try_from((cycle.ends_at.as_second() - today.as_second()) / 86_400).unwrap_or(0),
            }
        })
        .collect())
}

async fn blocked_packages(ws: &CurrentWorkspace, names: &Names) -> laravel::Result<Vec<BlockedPackage>> {
    let plan = DevelopmentPlan::load(ws, &[]).await?;
    let planned = plan.as_ref().map(DevelopmentPlan::ordered).unwrap_or_default();
    Ok(planned
        .iter()
        .filter(|row| row.status == PlanStatus::Blocked)
        .map(|row| BlockedPackage {
            title: row.package.title.clone(),
            client: names.client(row.offer.client_id),
            offer: row.offer.number.clone(),
            blocked_reason: blocked_reason(&row.blocked_by).unwrap_or_default(),
        })
        .collect())
}

async fn client_comments(
    ws: &CurrentWorkspace,
    names: &Names,
    since: Timestamp,
) -> laravel::Result<Counted<ClientComment>> {
    let contacts: HashMap<u64, User> = User::query()
        .filter(User::client_id.is_in(names.clients.keys().map(|id| Some(*id)).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect();
    let comments = ws
        .query::<Comment>()
        .filter(Comment::user_id.is_in(contacts.keys().copied().collect::<Vec<_>>()))
        .filter(Comment::created_at.ge(since))
        .order_by(Comment::created_at.desc())
        .order_by(Comment::id.desc())
        .get()
        .await?;
    let issues: HashMap<u64, Issue> = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(comments.iter().map(|comment| comment.issue_id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|issue| (issue.id, issue))
        .collect();
    let mut items: Vec<ClientComment> = comments
        .iter()
        .filter_map(|comment| {
            let (issue, author) = (issues.get(&comment.issue_id)?, contacts.get(&comment.user_id)?);
            Some(ClientComment {
                identifier: names.identifier(issue),
                title: issue.title.clone(),
                client: names.client(author.client_id?),
                author: author.name.clone(),
                excerpt: excerpt(&comment.body),
                created_at: comment.created_at.as_ref().map(iso8601),
            })
        })
        .collect();
    let count = items.len();
    items.truncate(ITEMS);
    Ok(Counted { count, items })
}

fn excerpt(body: &str) -> String {
    let body = body.trim();
    match body.char_indices().nth(EXCERPT) {
        Some((end, _)) => format!("{}…", body[..end].trim_end()),
        None => body.to_owned(),
    }
}

async fn decisions(ws: &CurrentWorkspace, names: &Names, since: Timestamp) -> laravel::Result<Vec<Decision>> {
    let packages = ws
        .query::<OfferPackage>()
        .filter(OfferPackage::status.is_in([ACCEPTED, REJECTED].map(str::to_owned).to_vec()))
        .filter(OfferPackage::decided_at.ge(since))
        .order_by(OfferPackage::decided_at.desc())
        .limit(DECISIONS)
        .get()
        .await?;
    let offers = ws
        .query::<Offer>()
        .filter(Offer::id.is_in(packages.iter().map(|package| package.offer_id).collect::<Vec<_>>()))
        .get()
        .await?;
    Ok(packages
        .into_iter()
        .filter_map(|package| {
            let offer = offers.iter().find(|offer| offer.id == package.offer_id)?;
            Some(Decision {
                offer: offer.number.clone(),
                client: names.client(offer.client_id),
                decided_at: package.decided_at.as_ref().map(day_of),
                price_cents: package.price_cents,
                package: package.title,
                status: package.status,
            })
        })
        .collect())
}

async fn pending_offers(ws: &CurrentWorkspace, names: &Names) -> laravel::Result<Vec<PendingOffer>> {
    let mut offers = ws
        .query::<Offer>()
        .filter(Offer::status.eq(SENT))
        .order_by(Offer::sent_at)
        .get()
        .await?;
    offers.retain(|offer| offer.is_open());
    let packages = ws
        .query::<OfferPackage>()
        .filter(OfferPackage::offer_id.is_in(offers.iter().map(|offer| offer.id).collect::<Vec<_>>()))
        .filter(OfferPackage::status.eq(PENDING))
        .get()
        .await?;
    Ok(offers
        .into_iter()
        .filter_map(|offer| {
            let prices: Vec<u64> = packages
                .iter()
                .filter(|package| package.offer_id == offer.id)
                .map(|package| package.price_cents)
                .collect();
            (!prices.is_empty()).then(|| PendingOffer {
                client: names.client(offer.client_id),
                pending: prices.len(),
                pending_cents: prices.iter().sum(),
                sent_at: offer.sent_at.as_ref().map(day_of),
                valid_until: offer.valid_until.map(|day| day.to_string()),
                number: offer.number,
                title: offer.title,
            })
        })
        .collect())
}

impl Briefed {
    fn summary(&self) -> String {
        let mut said = vec![self.tasks_said()];
        for sprint in &self.sprints {
            let left = if sprint.days_left <= 0 {
                laravel::lang::get!("it ends today")
            } else {
                laravel::lang::choice!(sprint.days_left, ":count day left", ":count days left")
            };
            said.push(laravel::lang::get!(
                ":sprint of :team: :completed of :total tasks done, :left.",
                sprint = sprint.name,
                team = sprint.team,
                completed = sprint.completed,
                total = sprint.total,
                left = left
            ));
        }
        if !self.blocked_packages.is_empty() {
            let packages: Vec<String> = self
                .blocked_packages
                .iter()
                .map(|package| format!("{} ({}), {}", package.title, package.client, package.blocked_reason))
                .collect();
            said.push(laravel::lang::get!(
                "Blocked in the plan: :packages.",
                packages = packages.join("; ")
            ));
        }
        let period = if self.days == 1 {
            laravel::lang::get!("in the last day")
        } else {
            laravel::lang::get!("in the last :count days", count = self.days)
        };
        if self.client_comments.count > 0 {
            said.push(laravel::lang::choice!(
                self.client_comments.count,
                ":count client comment :period: :places.",
                ":count client comments :period: :places.",
                period = period,
                places = self.commented()
            ));
        }
        if !self.decisions.is_empty() {
            let decisions: Vec<String> = self.decisions.iter().map(Decision::said).collect();
            said.push(laravel::lang::get!(
                "Client decisions: :decisions.",
                decisions = decisions.join("; ")
            ));
        }
        if !self.pending_offers.is_empty() {
            let offers: Vec<String> = self
                .pending_offers
                .iter()
                .map(|offer| {
                    laravel::lang::choice!(
                        offer.pending,
                        ":number of :client, :count package pending for :amount",
                        ":number of :client, :count packages pending for :amount",
                        number = offer.number,
                        client = offer.client,
                        amount = spoken_euros(offer.pending_cents)
                    )
                })
                .collect();
            said.push(laravel::lang::get!(
                "Waiting for an answer: :offers.",
                offers = offers.join("; ")
            ));
        }
        if said.len() == 1 && self.my_tasks.count == 0 {
            said.push(laravel::lang::get!(
                "Nothing new from clients :period.",
                period = period
            ));
        }
        said.join(" ")
    }

    fn tasks_said(&self) -> String {
        if self.my_tasks.count == 0 {
            return laravel::lang::get!("You have no open tasks.");
        }
        let first: Vec<String> = self
            .my_tasks
            .items
            .iter()
            .take(SPOKEN)
            .map(|task| {
                let priority = task.priority.as_deref().filter(|_| task.level > 0);
                let priority = priority.map_or_else(String::new, |name| format!(" ({})", name.to_lowercase()));
                format!("{} «{}»{priority}", task.identifier, task.title)
            })
            .collect();
        laravel::lang::choice!(
            self.my_tasks.count,
            "You have :count open task: :tasks.",
            "You have :count open tasks. First: :tasks.",
            tasks = first.join(", ")
        )
    }

    /// `Clínica in LAM-1, LAM-3; Bodega in LAM-7`
    fn commented(&self) -> String {
        let mut by_client: Vec<(&str, Vec<&str>)> = Vec::new();
        for comment in &self.client_comments.items {
            let known = by_client.iter_mut().find(|(client, _)| *client == comment.client);
            match known {
                Some((_, issues)) if issues.contains(&comment.identifier.as_str()) => {}
                Some((_, issues)) => issues.push(&comment.identifier),
                None => by_client.push((&comment.client, vec![&comment.identifier])),
            }
        }
        let told: Vec<String> = by_client
            .into_iter()
            .map(|(client, issues)| {
                laravel::lang::get!(":client in :issues", client = client, issues = issues.join(", "))
            })
            .collect();
        told.join("; ")
    }
}

impl Decision {
    fn said(&self) -> String {
        if self.status == ACCEPTED {
            laravel::lang::get!(
                ":client accepted “:package” of :offer",
                client = self.client,
                package = self.package,
                offer = self.offer
            )
        } else {
            laravel::lang::get!(
                ":client rejected “:package” of :offer",
                client = self.client,
                package = self.package,
                offer = self.offer
            )
        }
    }
}
