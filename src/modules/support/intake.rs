//! What the form sends becomes an issue. Whoever sends it is no member: the workspace is the one of the
//! form their page names (D150), and everything is written through the door with no member behind it.

use laravel::model::Fill;
use laravel::validation::Sometimes;
use laravel::{db, lang, storage};

use super::identity::Identity;
use super::images::CleanImage;
use super::models::{IMPROVEMENT, INCIDENT, SupportTicket, SupportTicketFile, SupportWidget};
use crate::core::workspace::{CurrentWorkspace, EventScope};
use crate::modules::issues::mcp::labels_ensure::ensure_labels;
use crate::modules::issues::models::Issue;
use crate::modules::media::files::DISK;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::models::WorkspaceMember;
use crate::palette;

const LABEL: &str = "Soporte";

/// The enabled form `key` names, with the door of its workspace.
pub async fn open(key: &str) -> laravel::Result<Option<(CurrentWorkspace, SupportWidget)>> {
    let Some(scope) = EventScope::for_unique(SupportWidget::public_key, key).await? else {
        return Ok(None);
    };
    let ws = CurrentWorkspace::for_system(scope);
    let widget = ws
        .query::<SupportWidget>()
        .filter(SupportWidget::public_key.eq(key) & SupportWidget::enabled.eq(true))
        .first()
        .await?;
    Ok(widget.map(|widget| (ws, widget)))
}

pub struct Submission {
    pub kind: String,
    pub title: String,
    pub description: String,
    pub name: Option<String>,
    pub email: Option<String>,
    pub page_url: Option<String>,
    pub user_agent: Option<String>,
    pub app_version: Option<String>,
    pub viewport: Option<String>,
    pub identity: Option<Identity>,
}

#[derive(Fill)]
#[fills(Issue)]
struct NewIssue {
    team_id: u64,
    project_id: Option<u64>,
    number: u64,
    title: String,
    description: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    creator_user_id: u64,
}

#[derive(Fill)]
#[fills(SupportTicket)]
struct NewTicket {
    issue_id: u64,
    support_widget_id: Option<u64>,
    kind: String,
    reporter_name: Option<String>,
    reporter_email: Option<String>,
    reporter_external_id: Option<String>,
    verified: Sometimes<bool>,
    page_url: Option<String>,
    user_agent: Option<String>,
    app_version: Option<String>,
    viewport: Option<String>,
}

#[derive(Fill)]
#[fills(SupportTicketFile)]
struct NewFile {
    support_ticket_id: u64,
    disk: String,
    path: String,
    original_name: String,
    mime: String,
    size: u32,
}

/// The identifier of the issue the submission became. `404` when the form's project or team is gone.
pub async fn receive(
    ws: &CurrentWorkspace,
    widget: &SupportWidget,
    sent: Submission,
    images: Vec<CleanImage>,
) -> laravel::Result<String> {
    let gone = || laravel::abort(404);
    let project = ws
        .query::<Project>()
        .filter(Project::id.eq(widget.project_id))
        .first()
        .await?
        .ok_or_else(gone)?;
    let team = ws
        .query::<Team>()
        .filter(Team::id.eq(widget.team_id))
        .first()
        .await?
        .ok_or_else(gone)?;
    ensure_labels(ws, &team, &[LABEL.to_owned()], palette::STORY).await?;
    let desk = Desk {
        state: first_state(ws, &team).await?.ok_or_else(gone)?,
        creator: answerable(ws, &project).await?,
        team,
    };

    let mut stored = Vec::new();
    let written = write(ws, widget, &desk, &sent, &images, &mut stored).await;
    if written.is_err() {
        let disk = storage::disk(DISK)?;
        for path in &stored {
            if disk.delete(path).await.is_err() {
                tracing::warn!("a screenshot of a ticket that was not saved stays on the disk");
            }
        }
    }
    Ok(format!("{}-{}", desk.team.key, written?))
}

/// Where a ticket goes.
struct Desk {
    team: Team,
    state: u64,
    creator: u64,
}

async fn write(
    ws: &CurrentWorkspace,
    widget: &SupportWidget,
    desk: &Desk,
    sent: &Submission,
    images: &[CleanImage],
    stored: &mut Vec<String>,
) -> laravel::Result<u64> {
    db::transaction(async |_| {
        let number = ws.increment(&desk.team, Team::issue_counter).await?;
        let issue = ws
            .create(NewIssue {
                team_id: desk.team.id,
                project_id: Some(widget.project_id),
                number,
                title: sent.title.clone(),
                description: Some(describe(sent)),
                workflow_state_id: desk.state,
                priority: 0,
                creator_user_id: desk.creator,
            })
            .await?;
        let label = ws
            .query::<Label>()
            .filter(Label::team_id.eq(desk.team.id) & Label::name.eq(LABEL))
            .value(Label::id)
            .await?;
        if let Some(label) = label {
            ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                .attach_new(&[label])
                .await?;
        }
        let identity = sent.identity.as_ref();
        let ticket = ws
            .create(NewTicket {
                issue_id: issue.id,
                support_widget_id: Some(widget.id),
                kind: sent.kind.clone(),
                reporter_name: identity
                    .and_then(|identity| identity.name.clone())
                    .or_else(|| sent.name.clone()),
                reporter_email: identity
                    .map(|identity| identity.email.clone())
                    .or_else(|| sent.email.clone()),
                reporter_external_id: identity.and_then(|identity| identity.external_id.clone()),
                verified: Sometimes::Present(identity.is_some()),
                page_url: sent.page_url.clone(),
                user_agent: sent.user_agent.clone(),
                app_version: sent.app_version.clone(),
                viewport: sent.viewport.clone(),
            })
            .await?;
        for image in images {
            let path = format!(
                "support/{}/{}.{}",
                ticket.id,
                laravel::str::random(32),
                image.extension
            );
            stored.push(path.clone());
            storage::disk(DISK)?.put(&path, image.bytes.clone()).await?;
            ws.create(NewFile {
                support_ticket_id: ticket.id,
                disk: DISK.to_owned(),
                path,
                original_name: image.name.clone(),
                mime: image.mime.to_owned(),
                size: u32::try_from(image.bytes.len()).unwrap_or(u32::MAX),
            })
            .await?;
        }
        Ok(issue.number)
    })
    .await
}

/// The state where the team looks at what comes in: triage, or its backlog, or its first one.
async fn first_state(ws: &CurrentWorkspace, team: &Team) -> laravel::Result<Option<u64>> {
    let states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .get()
        .await?;
    Ok(states
        .iter()
        .min_by_key(|state| match state.kind.as_str() {
            "triage" => 0,
            "backlog" => 1,
            _ => 2,
        })
        .map(|state| state.id))
}

/// Whose issue it is: the project's lead while a member, or the workspace's owner.
async fn answerable(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<u64> {
    if let Some(lead) = project.lead_user_id
        && ws
            .query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.eq(lead))
            .exists()
            .await?
    {
        return Ok(lead);
    }
    Ok(ws.workspace().owner_user_id)
}

fn describe(sent: &Submission) -> String {
    let opening = match sent.kind.as_str() {
        INCIDENT => lang::get!("Incident received from the support widget."),
        IMPROVEMENT => lang::get!("Improvement received from the support widget."),
        _ => lang::get!("Question received from the support widget."),
    };
    format!("**{opening}**\n\n{}", sent.description)
}
