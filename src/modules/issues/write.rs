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

use crate::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::family::{ParentRefusal, parent_refusal};
use crate::modules::issues::identifier::IssueCall;
use crate::modules::issues::models::Issue;
use crate::modules::issues::{activity, identifier, milestone, transitions};
use crate::modules::offers::gate;
use crate::modules::plans::attach::{PlanDraft, attach_issue_plan};
use crate::modules::plans::models::Plan;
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
    priority: Option<i64>,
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
        assignee_after_state: false,
    };
    references.check(&ws).await?;

    let key = form.team_key.to_ascii_uppercase();
    let Some(team) = ws.query::<Team>().filter(Team::key.eq(key)).first().await? else {
        return Err(laravel::abort_with(404, laravel::lang::get!("Team not found.")));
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
            .ok_or_else(|| {
                InvalidInput::new().with("state_id", laravel::lang::get!("This team has no workflow states."))
            })?,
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
                priority: form
                    .priority
                    .and_then(|priority| u8::try_from(priority).ok())
                    .unwrap_or(0),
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
    #[validate(max_length(20000))]
    client_summary: Sometimes<Option<String>>,
    #[validate(one_of(["tarde", "dia", "semana"]))]
    appetite: Sometimes<Option<String>>,
    workflow_state_id: Sometimes<u64>,
    #[validate(min_value(0), max_value(4))]
    priority: Sometimes<i64>,
    assignee_user_id: Sometimes<Option<u64>>,
    project_id: Sometimes<Option<u64>>,
    cycle_id: Sometimes<Option<u64>>,
    #[validate(min_value(0))]
    estimate: Sometimes<Option<f64>>,
    due_date: Sometimes<Option<Date>>,
    parent_issue_id: Sometimes<Option<u64>>,
    // At most 100, as the tools' arrays (deviation: PHP has no cap; security review M2).
    #[validate(max_items(100))]
    labels: Sometimes<Vec<u64>>,
}

/// The validated keys of PHP's `update`, plus the columns the transition and the milestone rule add.
/// `labels` is not a column.
#[derive(Fill)]
#[fills(Issue)]
struct IssueChanges {
    title: Sometimes<String>,
    description: Sometimes<Option<String>>,
    client_summary: Sometimes<Option<String>>,
    appetite: Sometimes<Option<String>>,
    workflow_state_id: Sometimes<u64>,
    priority: Sometimes<u8>,
    assignee_user_id: Sometimes<Option<u64>>,
    project_id: Sometimes<Option<u64>>,
    project_milestone_id: Sometimes<Option<u64>>,
    cycle_id: Sometimes<Option<u64>>,
    estimate: Sometimes<Option<f64>>,
    due_date: Sometimes<Option<Date>>,
    parent_issue_id: Sometimes<Option<u64>>,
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
        assignee_after_state: true,
    }
    .check(&ws)
    .await?;

    if let Some(parent_id) = present(&form.parent_issue_id)
        && let Some(refusal) = parent_refusal(&ws, &issue, parent_id).await?
    {
        return Err(refused_parent(refusal));
    }

    let new_state = match form.workflow_state_id {
        Sometimes::Present(id) => {
            let state = ws
                .query::<WorkflowState>()
                .filter(WorkflowState::id.eq(id))
                .first()
                .await?;
            match state {
                Some(state) if state.team_id == issue.team_id => Some(state),
                _ => {
                    return Err(laravel::abort_with(
                        422,
                        laravel::lang::get!("Invalid state for this team."),
                    ));
                }
            }
        }
        Sometimes::Missing => None,
    };

    let edit = IssueEdit {
        title: form.title,
        description: form.description,
        client_summary: form.client_summary,
        appetite: form.appetite,
        workflow_state_id: form.workflow_state_id,
        priority: match form.priority {
            Sometimes::Present(priority) => Sometimes::Present(u8::try_from(priority).unwrap_or(0)),
            Sometimes::Missing => Sometimes::Missing,
        },
        assignee_user_id: form.assignee_user_id,
        project_id: form.project_id,
        cycle_id: form.cycle_id,
        estimate: form.estimate,
        due_date: form.due_date,
        parent_issue_id: form.parent_issue_id,
        ..IssueEdit::default()
    };
    if let Some(reason) = gate::refusal(&ws, &issue, &edit.cycle_id, new_state.as_ref()).await? {
        if edit.cycle_id.is_missing() {
            laravel::validation::invalid!(workflow_state_id => reason);
        }
        laravel::validation::invalid!(cycle_id => reason);
    }
    save_update(&ws, &issue, edit, new_state.as_ref(), labels.as_deref())
        .await
        .map_err(|error| match error.downcast_ref::<ParentGone>() {
            Some(_) => refused_parent(ParentRefusal::Missing),
            None => error,
        })?;

    Ok(Redirect::back())
}

fn refused_parent(refusal: ParentRefusal) -> laravel::Error {
    let text = match refusal {
        ParentRefusal::Itself => laravel::lang::get!("An issue cannot be its own epic."),
        ParentRefusal::Missing => laravel::lang::get!("That epic does not exist in this workspace."),
        ParentRefusal::Below => {
            laravel::lang::get!("That issue already hangs from this one; it cannot be its epic.")
        }
    };
    InvalidInput::new().with("parent_issue_id", text).into()
}

/// What `PATCH /issues/{identifier}` may set (PHP's validated keys but `labels`, which is no column,
/// plus the fork's `parent_issue_id` and `client_summary`), and what only the MCP tools set (`project_milestone_id`).
#[derive(Clone, Default)]
pub struct IssueEdit {
    /// MCP only. Set the milestone the caller asks for; the milestone rule still decides what is stored.
    pub project_milestone_id: Sometimes<Option<u64>>,
    pub parent_issue_id: Sometimes<Option<u64>>,
    pub title: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub client_summary: Sometimes<Option<String>>,
    pub appetite: Sometimes<Option<String>>,
    pub workflow_state_id: Sometimes<u64>,
    pub priority: Sometimes<u8>,
    pub assignee_user_id: Sometimes<Option<u64>>,
    pub project_id: Sometimes<Option<u64>>,
    pub cycle_id: Sometimes<Option<u64>>,
    pub estimate: Sometimes<Option<f64>>,
    pub due_date: Sometimes<Option<Date>>,
}

/// The write of an update, its labels and its history in one transaction (decision D17). `new_state`
/// is the state `edit.workflow_state_id` names, already known to be the issue's team's. Public so a
/// test can make a step after the write fail (a label the door refuses) and see everything undone.
pub async fn save_update(
    ws: &CurrentWorkspace,
    issue: &Issue,
    edit: IssueEdit,
    new_state: Option<&WorkflowState>,
    labels: Option<&[u64]>,
) -> laravel::Result<()> {
    save_edit(ws, issue, edit, new_state, labels, None).await.map(|_| ())
}

/// What [`save_edit`] answers, writing nothing, when `edit` sets a milestone that is not in the
/// project the locked issue has (or will have): `project_id` is that project.
#[derive(Debug, thiserror::Error)]
#[error("the milestone is not in the issue's project")]
pub struct MilestoneNotInProject {
    pub project_id: Option<u64>,
}

/// What [`save_edit`] answers, writing nothing, when the parent the edit sets is not under the pair
/// lock: the caller read it through this door before the transaction ([`parent_refusal`]),
/// so it was trashed or deleted since (a project trash takes its issues).
#[derive(Debug, thiserror::Error)]
#[error("the parent issue is gone")]
pub struct ParentGone;

/// [`save_update`], plus a plan attached as the issue's current one after the history is written, in
/// the same transaction (`issues-update`: write, labels, activity, plan, as PHP, but atomic). An edit
/// that sets `project_milestone_id` to a milestone outside the project of the locked row is
/// [`MilestoneNotInProject`].
pub async fn save_edit(
    ws: &CurrentWorkspace,
    issue: &Issue,
    edit: IssueEdit,
    new_state: Option<&WorkflowState>,
    labels: Option<&[u64]>,
    plan: Option<PlanDraft>,
) -> laravel::Result<Option<Plan>> {
    let user_id = ws.user_id();
    // Run again from the start when MySQL picks this transaction as a deadlock victim (three
    // attempts; a backstop since the label sync stopped taking a gap lock, task 4.1). The closure
    // only borrows what it needs and clones what it consumes, and nothing it does reaches outside
    // the database (events wait for the commit), so a second run is safe.
    Box::pin(db::transaction_with_attempts(3, async |_| {
        let (edit, plan) = (edit.clone(), plan.clone());
        let issue = lock_for_edit(ws, issue, edit.parent_issue_id).await?;
        let snapshot = activity::snapshot(ws, &issue).await?;

        let stamps = new_state
            .map(|state| transitions::stamps(&state.kind, &issue))
            .unwrap_or_default();
        let project_id = match edit.project_id {
            Sometimes::Present(id) => id,
            Sometimes::Missing => issue.project_id,
        };
        let wanted = match edit.project_milestone_id {
            Sometimes::Present(id) => id,
            Sometimes::Missing => issue.project_milestone_id,
        };
        let effective = milestone::effective(ws, Some(&issue), project_id, wanted).await?;
        // A milestone asked for (only `issues-update` asks) that the locked row's project does not
        // have: the caller resolved it against a project read before the lock, and a concurrent
        // edit moved the issue since (review M11). Write nothing rather than store `null`.
        if matches!(edit.project_milestone_id, Sometimes::Present(Some(_))) && effective.is_none() {
            return Err(MilestoneNotInProject { project_id }.into());
        }
        let stamp = |at: Option<Timestamp>| match at {
            Some(at) => Sometimes::Present(Some(at)),
            None => Sometimes::Missing,
        };

        let updated = ws
            .update(
                &issue,
                IssueChanges {
                    title: edit.title,
                    description: edit.description,
                    client_summary: edit.client_summary,
                    appetite: edit.appetite,
                    workflow_state_id: edit.workflow_state_id,
                    priority: edit.priority,
                    assignee_user_id: edit.assignee_user_id,
                    project_id: edit.project_id,
                    project_milestone_id: if effective == issue.project_milestone_id {
                        Sometimes::Missing
                    } else {
                        Sometimes::Present(effective)
                    },
                    cycle_id: edit.cycle_id,
                    estimate: edit.estimate,
                    due_date: edit.due_date,
                    parent_issue_id: edit.parent_issue_id,
                    started_at: stamp(stamps.started_at),
                    completed_at: stamp(stamps.completed_at),
                    canceled_at: stamp(stamps.canceled_at),
                },
            )
            .await?;

        // The links are read plainly under the issue's lock, the first statement of this transaction
        // (`sync_locked`): `sync`'s `FOR UPDATE` read of an issue with no labels locked the gap that
        // every label-less issue above the highest labelled one shares (task 4.1, D73).
        if let Some(ids) = labels {
            ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id)
                .sync_locked(ids)
                .await?;
        }

        activity::record(ws, &updated, &snapshot, Some(user_id)).await?;

        match plan {
            Some(draft) => attach_issue_plan(ws, &updated, draft).await.map(Some),
            None => Ok(None),
        }
    }))
    .await
}

/// Locks the issue about to be written, and the parent it is about to get, in ascending id order and
/// in one statement, as `issues-link` takes its two locks: the foreign key on `parent_issue_id`
/// needs a shared lock on the parent row when the issue is updated, so an update that held the issue
/// and then asked for the parent could wait for a link that holds the parent and asks for the issue
/// (MySQL kills one of the two with error 1213). `WHERE id IN (..) ORDER BY id FOR UPDATE` takes the
/// rows in primary key order whichever of the two is the parent.
///
/// The issue was read through this door before the transaction, so when the lock no longer finds it
/// it was trashed or deleted in between (a project trash takes its issues with it): that is
/// [`identifier::IssueNotFound::Issue`] ([`identifier::gone_since_read`]), the `404` the lookup
/// gives for an issue that is not there, and the tools answer their own "not found" text. The door's
/// `OutsideWorkspace` would be a failure (`-32603`, a `403` on the web).
async fn lock_for_edit(ws: &CurrentWorkspace, issue: &Issue, parent: Sometimes<Option<u64>>) -> laravel::Result<Issue> {
    let gone = |error| identifier::gone_since_read(IssueCall::Row, error);
    let Sometimes::Present(Some(parent_id)) = parent else {
        return ws.lock(issue).await.map_err(gone);
    };
    if parent_id == issue.id {
        return ws.lock(issue).await.map_err(gone);
    }
    let rows = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(vec![issue.id, parent_id]))
        .order_by(Issue::id)
        .lock_for_update()
        .get()
        .await?;
    if !rows.iter().any(|row| row.id == issue.id) {
        return Err(identifier::IssueNotFound::Issue.into());
    }
    // The parent was resolved through this door by the caller (`issues-update`), so a pair missing
    // it means it was trashed or deleted since: `ParentGone`, nothing written, and the tool answers
    // its lookup's "Parent issue: .. not found." (final review of task 3.12, r1).
    if rows.len() != 2 {
        return Err(ParentGone.into());
    }
    rows.into_iter()
        .find(|row| row.id == issue.id)
        .ok_or_else(|| WorkspaceViolation::OutsideWorkspace.into())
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
pub(crate) async fn set_archived(
    ws: &CurrentWorkspace,
    issue: &Issue,
    at: Option<Timestamp>,
) -> laravel::Result<Issue> {
    let archived = at.is_some();
    let user_id = ws.user_id();
    db::transaction(async |_| {
        let issue = write_archived(ws, issue, at).await?;
        activity::archived(ws, &issue, Some(user_id), archived).await?;
        Ok(issue)
    })
    .await
}

/// The write of an archive or an unarchive, shared with the `issues-archive` MCP tool (which records
/// no activity, as PHP's does not): `archived_at` set or cleared. `ws.update` locks the row and
/// writes in its own transaction, which joins the caller's (a savepoint inside it), so nothing more
/// is needed here. `issue` was read through this door (the fill changes no reference): gone since
/// is [`identifier::IssueNotFound::Issue`].
pub async fn write_archived(ws: &CurrentWorkspace, issue: &Issue, at: Option<Timestamp>) -> laravel::Result<Issue> {
    ws.update(
        issue,
        Archiving {
            archived_at: Sometimes::Present(at),
        },
    )
    .await
    .map_err(|error| identifier::gone_since_read(IssueCall::Row, error))
}

/// `DELETE /issues/{identifier}`: a soft delete, with no activity (as PHP).
pub async fn destroy(ws: CurrentWorkspace, Params(identifier): Params<String>) -> laravel::Result<Redirect> {
    ws.require_editor("Los invitados no pueden eliminar tareas.")?;
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;
    trash_issue(&ws, &issue).await?;
    Ok(Redirect::to(format!("/issues?team={}", team.key)))
}

/// The soft delete of an issue, shared with the `issues-delete` MCP tool. Neither records activity (as PHP).
/// `issue` was read through this door: gone since (a project trash took it) is
/// [`identifier::IssueNotFound::Issue`].
pub async fn trash_issue(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<()> {
    ws.trash(issue)
        .await
        .map_err(|error| identifier::gone_since_read(IssueCall::Row, error))
}

/// The ids a request points at, which PHP checks with `exists:<table>,id` over the whole database
/// (decision D2: here, over this workspace only, so another workspace's id is refused like an
/// unknown one). `state` is the field name, its label in the message and the id. Errors come in the
/// order of PHP's rules: store lists the assignee last, update right after the state.
struct References<'a> {
    state: Option<(&'static str, &'static str, u64)>,
    project: Option<u64>,
    cycle: Option<u64>,
    assignee: Option<u64>,
    labels: &'a [u64],
    assignee_after_state: bool,
}

impl References<'_> {
    async fn check(&self, ws: &CurrentWorkspace) -> laravel::Result<()> {
        // (rank in PHP's rules, field, label of the attribute in the message)
        let mut refused: Vec<(usize, String, String)> = Vec::new();
        let assignee_rank = if self.assignee_after_state { 1 } else { 4 };

        if let Some((field, label, id)) = self.state
            && !ws
                .query::<WorkflowState>()
                .filter(WorkflowState::id.eq(id))
                .exists()
                .await?
        {
            refused.push((0, field.to_owned(), label.to_owned()));
        }
        if let Some(id) = self.project
            && !ws.query::<Project>().filter(Project::id.eq(id)).exists().await?
        {
            refused.push((2, "project_id".to_owned(), "project id".to_owned()));
        }
        if let Some(id) = self.cycle
            && !ws.query::<Cycle>().filter(Cycle::id.eq(id)).exists().await?
        {
            refused.push((3, "cycle_id".to_owned(), "cycle id".to_owned()));
        }
        if let Some(id) = self.assignee
            && !ws
                .query::<WorkspaceMember>()
                .filter(WorkspaceMember::user_id.eq(id))
                .exists()
                .await?
        {
            refused.push((
                assignee_rank,
                "assignee_user_id".to_owned(),
                "assignee user id".to_owned(),
            ));
        }
        // One query for every id (PHP's `exists` rule runs one per element; same answers).
        let known: Vec<u64> = if self.labels.is_empty() {
            Vec::new()
        } else {
            ws.query::<Label>()
                .filter(Label::id.is_in(self.labels.to_vec()))
                .pluck(Label::id)
                .await?
        };
        for (index, id) in self.labels.iter().enumerate() {
            if !known.contains(id) {
                refused.push((5, format!("labels.{index}"), format!("labels.{index}")));
            }
        }

        refused.sort_by_key(|(rank, ..)| *rank);
        let mut errors = InvalidInput::new();
        for (_, field, label) in refused {
            errors.add(
                field,
                laravel::lang::get!("The selected :label is invalid.", label = laravel::lang::get!(&label)),
            );
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.into()) }
    }
}
