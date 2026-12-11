//! PHP's `IssueWriteController`: create, edit, archive, unarchive and delete an issue from the web.
//!
//! No granular permission, as in PHP: any member of the workspace (a guest too) may write. Every
//! write, its labels and its activity run in one transaction (decision D17), the number comes from
//! the team's counter inside it, and `team_id`, `number` and `creator_user_id` are never in a fill.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, Sometimes};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::issues::{activity, identifier, milestone, transitions};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::models::WorkspaceMember;

#[laravel::input]
#[validate(authenticated)]
struct StoreIssue {
    #[validate(required, max_length(255))]
    title: String,
    #[validate(required, max_length(16))]
    team_key: String,
    state_id: Option<u64>,
    #[validate(min_value(0), max_value(4))]
    priority: Option<u8>,
    description: Option<String>,
    project_id: Option<u64>,
    cycle_id: Option<u64>,
    assignee_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Issue)]
struct NewIssue {
    team_id: u64,
    number: u64,
    title: String,
    description: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    assignee_user_id: Option<u64>,
    creator_user_id: u64,
    project_id: Option<u64>,
    cycle_id: Option<u64>,
}

/// `POST /issues`.
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    let form: StoreIssue = request.validate().await?;
    let references = References {
        state: form.state_id.map(|id| ("state_id", "state id", id)),
        project: form.project_id,
        cycle: form.cycle_id,
        assignee: form.assignee_user_id,
        labels: &[],
    };
    references.check(&ws).await?;

    let key = form.team_key.to_ascii_uppercase();
    let Some(team) = ws.query::<Team>().filter(Team::key.eq(key)).first().await? else {
        return Err(laravel::abort_with(404, "Team not found."));
    };

    let state_id = match form.state_id {
        Some(id) => id,
        None => ws
            .query::<WorkflowState>()
            .filter(WorkflowState::team_id.eq(team.id))
            .order_by(WorkflowState::position)
            .order_by(WorkflowState::id)
            .value(WorkflowState::id)
            .await?
            // PHP inserts state `0`, which the foreign key refuses (a 500).
            .ok_or_else(|| InvalidInput::new().with("state_id", "This team has no workflow states."))?,
    };

    let user_id = ws.user_id();
    let issue = db::transaction(async |_| {
        let number = ws.increment(&team, Team::issue_counter).await?;
        let issue = ws
            .create(NewIssue {
                team_id: team.id,
                number,
                title: form.title,
                description: form.description,
                workflow_state_id: state_id,
                priority: form.priority.unwrap_or(0),
                assignee_user_id: form.assignee_user_id,
                creator_user_id: user_id,
                project_id: form.project_id,
                cycle_id: form.cycle_id,
            })
            .await?;
        activity::created(&ws, &issue, Some(user_id)).await?;
        Ok(issue)
    })
    .await?;

    Ok(Redirect::to(format!("/issues/{}-{}", team.key, issue.number)))
}

#[laravel::input]
#[validate(authenticated)]
struct EditIssue {
    #[validate(required, max_length(255))]
    title: Sometimes<String>,
    description: Sometimes<Option<String>>,
    workflow_state_id: Sometimes<u64>,
    #[validate(max_value(4))]
    priority: Sometimes<u8>,
    assignee_user_id: Sometimes<Option<u64>>,
    project_id: Sometimes<Option<u64>>,
    cycle_id: Sometimes<Option<u64>>,
    #[validate(min_value(0))]
    estimate: Sometimes<Option<f64>>,
    due_date: Sometimes<Option<Date>>,
    labels: Sometimes<Vec<u64>>,
}

/// The validated keys of PHP's `update`, plus the columns the transition and the milestone rule add.
/// `labels` is not a column.
#[derive(Fill)]
#[fills(Issue)]
struct IssueChanges {
    title: Sometimes<String>,
    description: Sometimes<Option<String>>,
    workflow_state_id: Sometimes<u64>,
    priority: Sometimes<u8>,
    assignee_user_id: Sometimes<Option<u64>>,
    project_id: Sometimes<Option<u64>>,
    project_milestone_id: Sometimes<Option<u64>>,
    cycle_id: Sometimes<Option<u64>>,
    estimate: Sometimes<Option<f64>>,
    due_date: Sometimes<Option<Date>>,
    started_at: Sometimes<Option<Timestamp>>,
    completed_at: Sometimes<Option<Timestamp>>,
    canceled_at: Sometimes<Option<Timestamp>>,
}

/// `PATCH /issues/{identifier}`.
pub async fn update(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;
    let form: EditIssue = request.validate().await?;

    let present = |value: &Sometimes<Option<u64>>| match value {
        Sometimes::Present(id) => *id,
        Sometimes::Missing => None,
    };
    let labels: Option<Vec<u64>> = match &form.labels {
        Sometimes::Present(ids) => {
            let mut unique = Vec::new();
            for id in ids {
                if !unique.contains(id) {
                    unique.push(*id);
                }
            }
            Some(unique)
        }
        Sometimes::Missing => None,
    };
    References {
        state: match form.workflow_state_id {
            Sometimes::Present(id) => Some(("workflow_state_id", "workflow state id", id)),
            Sometimes::Missing => None,
        },
        project: present(&form.project_id),
        cycle: present(&form.cycle_id),
        assignee: present(&form.assignee_user_id),
        labels: match &form.labels {
            Sometimes::Present(ids) => ids,
            Sometimes::Missing => &[],
        },
    }
    .check(&ws)
    .await?;

    let new_state = match form.workflow_state_id {
        Sometimes::Present(id) => {
            let state = ws
                .query::<WorkflowState>()
                .filter(WorkflowState::id.eq(id))
                .first()
                .await?;
            match state {
                Some(state) if state.team_id == issue.team_id => Some(state),
                _ => return Err(laravel::abort_with(422, "Invalid state for this team.")),
            }
        }
        Sometimes::Missing => None,
    };

    let user_id = ws.user_id();
    db::transaction(async |_| {
        let issue = ws.lock(&issue).await?;
        let snapshot = activity::snapshot(&ws, &issue).await?;

        let stamps = new_state
            .as_ref()
            .map(|state| transitions::stamps(&state.kind, &issue))
            .unwrap_or_default();
        let project_id = match form.project_id {
            Sometimes::Present(id) => id,
            Sometimes::Missing => issue.project_id,
        };
        let effective = milestone::effective(&ws, Some(&issue), project_id, issue.project_milestone_id).await?;
        let stamp = |at: Option<Timestamp>| match at {
            Some(at) => Sometimes::Present(Some(at)),
            None => Sometimes::Missing,
        };

        let updated = ws
            .update(
                &issue,
                IssueChanges {
                    title: form.title,
                    description: form.description,
                    workflow_state_id: form.workflow_state_id,
                    priority: form.priority,
                    assignee_user_id: form.assignee_user_id,
                    project_id: form.project_id,
                    project_milestone_id: if effective == issue.project_milestone_id {
                        Sometimes::Missing
                    } else {
                        Sometimes::Present(effective)
                    },
                    cycle_id: form.cycle_id,
                    estimate: form.estimate,
                    due_date: form.due_date,
                    started_at: stamp(stamps.started_at),
                    completed_at: stamp(stamps.completed_at),
                    canceled_at: stamp(stamps.canceled_at),
                },
            )
            .await?;

        if let Some(ids) = &labels {
            ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                .sync(ids)
                .await?;
        }

        activity::record(&ws, &updated, &snapshot, Some(user_id)).await
    })
    .await?;

    Ok(Redirect::back())
}

#[derive(Fill)]
#[fills(Issue)]
struct Archiving {
    archived_at: Sometimes<Option<Timestamp>>,
}

/// `POST /issues/{identifier}/archive`: to the team's list.
pub async fn archive(ws: CurrentWorkspace, Params(identifier): Params<String>) -> laravel::Result<Redirect> {
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;
    set_archived(&ws, &issue, Some(laravel::now().into())).await?;
    Ok(Redirect::to(format!("/issues?team={}", team.key)))
}

/// `POST /issues/{identifier}/unarchive`.
pub async fn unarchive(ws: CurrentWorkspace, Params(identifier): Params<String>) -> laravel::Result<Redirect> {
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;
    set_archived(&ws, &issue, None).await?;
    Ok(Redirect::back())
}

/// Archives or unarchives and records it, whether or not the column changes (as PHP).
async fn set_archived(ws: &CurrentWorkspace, issue: &Issue, at: Option<Timestamp>) -> laravel::Result<()> {
    let archived = at.is_some();
    let user_id = ws.user_id();
    db::transaction(async |_| {
        let issue = ws.lock(issue).await?;
        let issue = ws
            .update(
                &issue,
                Archiving {
                    archived_at: Sometimes::Present(at),
                },
            )
            .await?;
        activity::archived(ws, &issue, Some(user_id), archived).await
    })
    .await
}

/// `DELETE /issues/{identifier}`: a soft delete, with no activity (as PHP).
pub async fn destroy(ws: CurrentWorkspace, Params(identifier): Params<String>) -> laravel::Result<Redirect> {
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;
    ws.trash(&issue).await?;
    Ok(Redirect::to(format!("/issues?team={}", team.key)))
}

/// The ids a request points at, which PHP checks with `exists:<table>,id` over the whole database
/// (decision D2: here, over this workspace only, so another workspace's id is refused like an
/// unknown one). `state` is the field name, its label in the message and the id.
struct References<'a> {
    state: Option<(&'static str, &'static str, u64)>,
    project: Option<u64>,
    cycle: Option<u64>,
    assignee: Option<u64>,
    labels: &'a [u64],
}

impl References<'_> {
    async fn check(&self, ws: &CurrentWorkspace) -> laravel::Result<()> {
        let mut errors = InvalidInput::new();
        let mut refuse = |field: &str, label: &str| {
            errors.add(field, format!("The selected {label} is invalid."));
        };

        if let Some((field, label, id)) = self.state
            && !ws
                .query::<WorkflowState>()
                .filter(WorkflowState::id.eq(id))
                .exists()
                .await?
        {
            refuse(field, label);
        }
        if let Some(id) = self.project
            && !ws.query::<Project>().filter(Project::id.eq(id)).exists().await?
        {
            refuse("project_id", "project id");
        }
        if let Some(id) = self.cycle
            && !ws.query::<Cycle>().filter(Cycle::id.eq(id)).exists().await?
        {
            refuse("cycle_id", "cycle id");
        }
        if let Some(id) = self.assignee
            && !ws
                .query::<WorkspaceMember>()
                .filter(WorkspaceMember::user_id.eq(id))
                .exists()
                .await?
        {
            refuse("assignee_user_id", "assignee user id");
        }
        for (index, id) in self.labels.iter().enumerate() {
            if !ws.query::<Label>().filter(Label::id.eq(*id)).exists().await? {
                refuse(&format!("labels.{index}"), &format!("labels.{index}"));
            }
        }

        if errors.is_empty() { Ok(()) } else { Err(errors.into()) }
    }
}
