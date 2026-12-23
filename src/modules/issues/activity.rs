//! PHP's `IssueActivityRecorder` (`app/Modules/Issues/Support/IssueActivityRecorder.php`), shared
//! by the web handlers and the MCP tools so every write path leaves the same `issue_activities`
//! rows.
//!
//! Calls are explicit and run inside the caller's transaction (no listener: it would run after the
//! commit, without the "before" snapshot or the actor). Every name copied into a payload is read
//! through the door, so a state, cycle, project, milestone or label of another workspace, or a user
//! who is not a member of this one, never leaks its name: the payload carries `null` for it (PHP
//! has no such case, its lookups are unscoped).

use laravel::model::Fill;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::{Issue, IssueActivity};
use crate::modules::issues::priority::priority_name;
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{IssueLabel, Label, WorkflowState};
use crate::modules::workspaces::models::WorkspaceMember;

/// `IssuePriority` labels, indexed by value.

#[derive(Fill)]
#[fills(IssueActivity)]
struct NewActivity {
    issue_id: u64,
    actor_user_id: Option<u64>,
    kind: String,
    payload: Option<Value>,
    occurred_at: Timestamp,
}

/// The diff-relevant fields of an issue before a mutation (PHP's `snapshot()`).
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    title: String,
    description: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    assignee_user_id: Option<u64>,
    project_id: Option<u64>,
    project_milestone_id: Option<u64>,
    cycle_id: Option<u64>,
    estimate: Option<f64>,
    due_date: Option<String>,
    label_ids: Vec<u64>,
}

/// Writes one row for `issue` with no payload at `kind`.
async fn push(
    ws: &CurrentWorkspace,
    issue_id: u64,
    actor: Option<u64>,
    occurred_at: Timestamp,
    kind: &str,
    payload: Option<Value>,
) -> laravel::Result<()> {
    ws.create(NewActivity {
        issue_id,
        actor_user_id: actor,
        kind: kind.to_owned(),
        payload,
        occurred_at,
    })
    .await?;
    Ok(())
}

/// One row the app itself writes for `issue_id`, with no actor (a webhook's pull request link, an
/// automatic transition), now.
pub async fn automatic(ws: &CurrentWorkspace, issue_id: u64, kind: &str, payload: Value) -> laravel::Result<()> {
    push(ws, issue_id, None, now(), kind, Some(payload)).await
}

/// One row a member causes outside the recorder's diff (a branch or a pull request linked by hand), now.
pub async fn by(ws: &CurrentWorkspace, issue_id: u64, actor: u64, kind: &str, payload: Value) -> laravel::Result<()> {
    push(ws, issue_id, Some(actor), now(), kind, Some(payload)).await
}

fn now() -> Timestamp {
    laravel::now().into()
}

pub async fn created(ws: &CurrentWorkspace, issue: &Issue, actor: Option<u64>) -> laravel::Result<()> {
    push(ws, issue.id, actor, now(), "created", None).await
}

pub async fn archived(ws: &CurrentWorkspace, issue: &Issue, actor: Option<u64>, archived: bool) -> laravel::Result<()> {
    let kind = if archived { "archived" } else { "unarchived" };
    push(ws, issue.id, actor, now(), kind, None).await
}

/// `IssueResourceController@store`: `resource_url` only for a link.
pub async fn resource_added(
    ws: &CurrentWorkspace,
    issue: &Issue,
    actor: Option<u64>,
    resource_id: u64,
    resource_type: &str,
    resource_name: &str,
    resource_url: Option<&str>,
) -> laravel::Result<()> {
    let mut payload = json!({
        "resource_id": resource_id,
        "resource_type": resource_type,
        "resource_name": resource_name,
    });
    if let Some(url) = resource_url {
        payload["resource_url"] = json!(url);
    }
    push(ws, issue.id, actor, now(), "resource_added", Some(payload)).await
}

/// `IssueResourceController@destroy`.
pub async fn resource_removed(
    ws: &CurrentWorkspace,
    issue: &Issue,
    actor: Option<u64>,
    resource_type: &str,
    resource_name: &str,
) -> laravel::Result<()> {
    let payload = json!({ "resource_type": resource_type, "resource_name": resource_name });
    push(ws, issue.id, actor, now(), "resource_removed", Some(payload)).await
}

/// The labels the issue has now, in id order (the pivot's unique key order), through the door.
async fn label_ids(ws: &CurrentWorkspace, issue_id: u64) -> laravel::Result<Vec<u64>> {
    ws.query::<IssueLabel>()
        .filter(IssueLabel::issue_id.eq(issue_id))
        .order_by(IssueLabel::label_id)
        .pluck(IssueLabel::label_id)
        .await
}

pub async fn snapshot(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Snapshot> {
    Ok(Snapshot {
        title: issue.title.clone(),
        description: issue.description.clone(),
        workflow_state_id: issue.workflow_state_id,
        priority: issue.priority,
        assignee_user_id: issue.assignee_user_id,
        project_id: issue.project_id,
        project_milestone_id: issue.project_milestone_id,
        cycle_id: issue.cycle_id,
        estimate: issue.estimate,
        due_date: issue.due_date.map(|day| day.to_string()),
        label_ids: label_ids(ws, issue.id).await?,
    })
}

async fn state_json(ws: &CurrentWorkspace, id: u64) -> laravel::Result<Value> {
    let state = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::id.eq(id))
        .first()
        .await?;
    Ok(state.map_or(
        Value::Null,
        |state| json!({ "id": state.id, "name": state.name, "type": state.kind, "color": state.color }),
    ))
}

/// PHP's recorder writes "—" for a value outside the table.
fn priority_label(priority: u8) -> String {
    priority_name(priority).unwrap_or_else(|| "—".to_owned())
}

/// Diffs the stored `issue` (read back after the write, labels already synced) against `before`
/// and writes one row per change, in PHP's order, all stamped with one instant.
pub async fn record(
    ws: &CurrentWorkspace,
    issue: &Issue,
    before: &Snapshot,
    actor: Option<u64>,
) -> laravel::Result<()> {
    let at = now();
    let row = |kind: &'static str, payload: Option<Value>| push(ws, issue.id, actor, at, kind, payload);

    if before.title != issue.title {
        row(
            "title_changed",
            Some(json!({ "from": before.title, "to": issue.title })),
        )
        .await?;
    }

    if before.description != issue.description {
        row("description_changed", None).await?;
    }

    if before.workflow_state_id != issue.workflow_state_id {
        let payload = json!({
            "from": state_json(ws, before.workflow_state_id).await?,
            "to": state_json(ws, issue.workflow_state_id).await?,
        });
        row("status_changed", Some(payload)).await?;
    }

    if before.priority != issue.priority {
        let payload = json!({
            "from": before.priority,
            "from_label": priority_label(before.priority),
            "to": issue.priority,
            "to_label": priority_label(issue.priority),
        });
        row("priority_changed", Some(payload)).await?;
    }

    if before.assignee_user_id != issue.assignee_user_id {
        match issue.assignee_user_id {
            None => row("unassigned", None).await?,
            Some(user_id) => {
                let payload = json!({ "user_id": user_id, "user_name": member_name(ws, user_id).await? });
                row("assigned", Some(payload)).await?;
            }
        }
    }

    if before.project_id != issue.project_id {
        match issue.project_id {
            None => row("project_unset", None).await?,
            Some(project_id) => {
                let project = ws.query::<Project>().filter(Project::id.eq(project_id)).first().await?;
                let payload = json!({
                    "project_id": project_id,
                    "project_name": project.as_ref().map(|project| &project.name),
                    "project_slug": project.as_ref().map(|project| &project.slug),
                });
                row("project_set", Some(payload)).await?;
            }
        }
    }

    if before.cycle_id != issue.cycle_id {
        match issue.cycle_id {
            None => row("cycle_unset", None).await?,
            Some(cycle_id) => {
                let cycle = ws.query::<Cycle>().filter(Cycle::id.eq(cycle_id)).first().await?;
                let payload = json!({
                    "cycle_id": cycle_id,
                    "cycle_name": cycle.as_ref().map(|cycle| &cycle.name),
                    "cycle_number": cycle.as_ref().map(|cycle| cycle.number),
                });
                row("cycle_set", Some(payload)).await?;
            }
        }
    }

    if before.project_milestone_id.unwrap_or(0) != issue.project_milestone_id.unwrap_or(0) {
        match issue.project_milestone_id {
            None => row("milestone_unset", None).await?,
            Some(milestone_id) => {
                let milestone = ws
                    .query::<ProjectMilestone>()
                    .filter(ProjectMilestone::id.eq(milestone_id))
                    .first()
                    .await?;
                let payload = json!({
                    "milestone_id": milestone_id,
                    "milestone_name": milestone.as_ref().map(|milestone| &milestone.name),
                });
                row("milestone_set", Some(payload)).await?;
            }
        }
    }

    let due_date = issue.due_date.map(|day| day.to_string());
    if before.due_date != due_date {
        row(
            "due_date_changed",
            Some(json!({ "from": before.due_date, "to": due_date })),
        )
        .await?;
    }

    if before.estimate.unwrap_or(0.0) != issue.estimate.unwrap_or(0.0) {
        row(
            "estimate_changed",
            Some(json!({ "from": before.estimate, "to": issue.estimate })),
        )
        .await?;
    }

    let after = label_ids(ws, issue.id).await?;
    let added: Vec<u64> = after
        .iter()
        .copied()
        .filter(|id| !before.label_ids.contains(id))
        .collect();
    let removed: Vec<u64> = before
        .label_ids
        .iter()
        .copied()
        .filter(|id| !after.contains(id))
        .collect();
    // Every label of the diff in one query.
    let changed: Vec<u64> = added.iter().chain(&removed).copied().collect();
    let labels: Vec<Label> = if changed.is_empty() {
        Vec::new()
    } else {
        ws.query::<Label>().filter(Label::id.is_in(changed)).get().await?
    };
    for (kind, ids) in [("label_added", added), ("label_removed", removed)] {
        for id in ids {
            // PHP skips a label it cannot load; through the door that includes one of another workspace.
            let Some(label) = labels.iter().find(|label| label.id == id) else {
                continue;
            };
            let payload = json!({ "label_id": id, "label_name": label.name, "label_color": label.color });
            row(kind, Some(payload)).await?;
        }
    }

    Ok(())
}

/// A member's name; `None` for a user who is not a member of the workspace.
async fn member_name(ws: &CurrentWorkspace, user_id: u64) -> laravel::Result<Option<String>> {
    let member = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(user_id))
        .exists()
        .await?;
    if !member {
        return Ok(None);
    }
    User::query().filter(User::id.eq(user_id)).value(User::name).await
}
