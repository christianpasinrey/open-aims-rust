//! The support section of a project: the form's settings and what it received.

use std::collections::HashMap;
use std::sync::LazyLock;

use laravel::db;
use laravel::db::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::url;
use laravel::validation::{InvalidInput, Sometimes};
use regex::Regex;
use serde_json::{Value, json};

use super::models::{SupportTicket, SupportWidget};
use crate::core::workspace::CurrentWorkspace;
use crate::http::toast;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::projects::lookup::{project_by_slug, teams_by_ids, teams_of};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Team, WorkflowState};

const NOT_ALLOWED: &str = "Guests cannot manage support.";
const TICKETS: u64 = 200;

static ORIGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(https://[a-z0-9.-]+|http://(localhost|127\.0\.0\.1))(:\d+)?$").expect("a valid pattern")
});

#[derive(Fill)]
#[fills(SupportWidget)]
struct NewWidget {
    project_id: u64,
    team_id: u64,
    public_key: String,
    secret: String,
    allowed_origins: Json<Vec<String>>,
    enabled: Sometimes<bool>,
}

#[derive(Fill)]
#[fills(SupportWidget)]
struct Settings {
    team_id: u64,
    allowed_origins: Json<Vec<String>>,
    enabled: Sometimes<bool>,
}

#[derive(Fill)]
#[fills(SupportWidget)]
struct Secret {
    secret: Sometimes<String>,
    secret_revealed: bool,
}

pub async fn show(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Page> {
    let project = project_by_slug(&ws, &slug).await?;
    let widget = widget_of(&ws, &project).await?;
    let secret = match &widget {
        Some(widget) if ws.is_editor() => reveal_once(&ws, widget).await?,
        _ => None,
    };
    Ok(inertia::render(
        "projects/Support",
        props! {
            project => json!({ "slug": project.slug, "name": project.name }),
            teams => teams_of(&ws, &project).await?.iter().map(|team| json!({
                "id": team.id, "name": team.name, "key": team.key,
            })).collect::<Vec<_>>(),
            widget => widget.as_ref().map(|widget| json!({
                "public_key": widget.public_key,
                "team_id": widget.team_id,
                "allowed_origins": *widget.allowed_origins,
                "enabled": widget.enabled,
                "secret": secret,
                "script_url": url::to("/widget/v1.js"),
            })),
            tickets => tickets_of(&ws, &project).await?,
            can_manage => ws.is_editor(),
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
struct WidgetForm {
    #[validate(required)]
    team_id: u64,
    #[validate(required, max_length(4000))]
    allowed_origins: String,
    enabled: Option<bool>,
}

pub async fn store(ws: CurrentWorkspace, Params(slug): Params<String>, request: Request) -> laravel::Result<Redirect> {
    ws.require_editor(NOT_ALLOWED)?;
    let project = project_by_slug(&ws, &slug).await?;
    let form: WidgetForm = request.validate().await?;
    if !teams_of(&ws, &project)
        .await?
        .iter()
        .any(|team| team.id == form.team_id)
    {
        let message = laravel::lang::get!("Choose one of the project's teams.");
        return Err(InvalidInput::new().with("team_id", message).into());
    }
    let allowed_origins = Json(origins(&form.allowed_origins)?);
    let enabled = Sometimes::Present(form.enabled.unwrap_or(true));

    db::transaction(async |_| {
        // Two people saving the first settings at once would each create a form.
        let project = ws.lock(&project).await?;
        let allowed_origins = allowed_origins.clone();
        match widget_of(&ws, &project).await? {
            Some(widget) => {
                let settings = Settings {
                    team_id: form.team_id,
                    allowed_origins,
                    enabled,
                };
                ws.update(&widget, settings).await?;
            }
            None => {
                ws.create(NewWidget {
                    project_id: project.id,
                    team_id: form.team_id,
                    public_key: format!("wk_{}", laravel::str::random(32).to_lowercase()),
                    secret: laravel::str::random(48),
                    allowed_origins,
                    enabled,
                })
                .await?;
            }
        }
        Ok(())
    })
    .await?;
    toast::success(laravel::lang::get!("Support widget saved."))?;

    Ok(Redirect::back())
}

pub async fn rotate(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Redirect> {
    ws.require_editor(NOT_ALLOWED)?;
    let project = project_by_slug(&ws, &slug).await?;
    let widget = widget_of(&ws, &project).await?.ok_or_else(|| laravel::abort(404))?;
    let secret = Secret {
        secret: Sometimes::Present(laravel::str::random(48)),
        secret_revealed: false,
    };
    ws.update(&widget, secret).await?;
    toast::warning(laravel::lang::get!(
        "New signing key generated: update it on the server of the client's app. The previous one no longer works."
    ))?;

    Ok(Redirect::back())
}

async fn widget_of(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Option<SupportWidget>> {
    ws.query::<SupportWidget>()
        .filter(SupportWidget::project_id.eq(project.id))
        .first()
        .await
}

/// The signing key, the first time someone who manages the form opens the page after it was made.
async fn reveal_once(ws: &CurrentWorkspace, widget: &SupportWidget) -> laravel::Result<Option<String>> {
    if widget.secret_revealed {
        return Ok(None);
    }
    let revealed = Secret {
        secret: Sometimes::Missing,
        secret_revealed: true,
    };
    ws.update(widget, revealed).await?;
    Ok(Some(widget.secret.to_string()))
}

fn origins(typed: &str) -> laravel::Result<Vec<String>> {
    let mut origins: Vec<String> = Vec::new();
    for origin in typed.split(|c: char| c.is_whitespace() || c == ',') {
        // A browser sends its origin in lower case.
        let origin = origin.trim_end_matches('/').to_lowercase();
        if origin.is_empty() || origins.contains(&origin) {
            continue;
        }
        if !ORIGIN.is_match(&origin) {
            return Err(bad_origins());
        }
        origins.push(origin);
    }
    if origins.is_empty() {
        return Err(bad_origins());
    }
    Ok(origins)
}

fn bad_origins() -> laravel::Error {
    let message = laravel::lang::get!(
        "Give whole origins, one per line, without a path: :example",
        example = "https://app.cliente.com"
    );
    InvalidInput::new().with("allowed_origins", message).into()
}

async fn tickets_of(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Vec<Value>> {
    let tickets = ws
        .query::<SupportTicket>()
        .filter(
            SupportTicket::issue_id.is_in(
                ws.query::<Issue>()
                    .filter(Issue::project_id.eq(project.id))
                    .select_column(Issue::id),
            ),
        )
        .order_by(SupportTicket::created_at.desc())
        .order_by(SupportTicket::id.desc())
        .limit(TICKETS)
        .get()
        .await?;
    let issues: HashMap<u64, Issue> = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(tickets.iter().map(|ticket| ticket.issue_id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|issue| (issue.id, issue))
        .collect();
    let teams: HashMap<u64, Team> = teams_by_ids(ws, issues.values().map(|issue| issue.team_id).collect())
        .await?
        .into_iter()
        .map(|team| (team.id, team))
        .collect();
    let states: HashMap<u64, WorkflowState> = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.is_in(issues.values().map(|issue| issue.workflow_state_id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|state| (state.id, state))
        .collect();
    Ok(tickets
        .iter()
        .filter_map(|ticket| {
            let issue = issues.get(&ticket.issue_id)?;
            let team = teams.get(&issue.team_id)?;
            Some(json!({
                "id": ticket.id,
                "identifier": format!("{}-{}", team.key, issue.number),
                "title": issue.title,
                "kind": ticket.kind,
                "state": states.get(&issue.workflow_state_id).map(|state| json!({
                    "name": state.name, "type": state.kind, "color": state.color,
                })),
                "reporter": ticket.reporter_name.as_ref().or(ticket.reporter_email.as_ref()),
                "verified": ticket.verified,
                "created_at": ticket.created_at.as_ref().map(iso8601),
            }))
        })
        .collect())
}
