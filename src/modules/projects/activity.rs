//! PHP's `ProjectActivityRecorder` (`app/Modules/Projects/Support/ProjectActivityRecorder.php`),
//! shared by the web handlers and the MCP tools so every write path leaves the same
//! `project_activities` rows.
//!
//! Calls are explicit and run inside the caller's transaction. A name copied into a payload is read
//! through the door: a user who is not a member of the workspace has no name here (PHP's lookup is
//! unscoped), so the payload carries `null` for it.
//!
//! The seam for PHP's `ProjectObserver` mails and the Telegram observer (Phase 5) is the private
//! `push`: every row is inserted there (`log` stamps now; `trashed` and the recorder's diff rows pass
//! their own instant).

use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::priority::priority_name;
use crate::modules::projects::models::{Project, ProjectActivity, ProjectMilestone};
use crate::modules::teams::models::Label;
use crate::modules::workspaces::members::member_users;

#[derive(Fill)]
#[fills(ProjectActivity)]
struct NewActivity {
    project_id: u64,
    actor_user_id: Option<u64>,
    kind: String,
    payload: Option<Value>,
    occurred_at: Timestamp,
}

/// The diff-relevant fields of a project before a mutation (PHP's `snapshot()`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSnapshot {
    pub name: String,
    pub description: Option<String>,
    pub state: String,
    pub priority: u8,
    pub lead_user_id: Option<u64>,
    pub start_date: Option<Date>,
    pub target_date: Option<Date>,
}

pub fn snapshot(project: &Project) -> ProjectSnapshot {
    ProjectSnapshot {
        name: project.name.clone(),
        description: project.description.clone(),
        state: project.state.clone(),
        priority: project.priority,
        lead_user_id: project.lead_user_id,
        start_date: project.start_date,
        target_date: project.target_date,
    }
}

fn now() -> Timestamp {
    laravel::now().into()
}

async fn push(
    ws: &CurrentWorkspace,
    project: &Project,
    actor: Option<u64>,
    occurred_at: Timestamp,
    kind: &str,
    payload: Option<Value>,
) -> laravel::Result<ProjectActivity> {
    ws.create(NewActivity {
        project_id: project.id,
        actor_user_id: actor,
        kind: kind.to_owned(),
        payload,
        occurred_at,
    })
    .await
}

/// One row of the project's history, stamped now. For the writes that have no recorder method of
/// their own (the controller-written kinds of the member, label and resource routes).
pub async fn log(
    ws: &CurrentWorkspace,
    project: &Project,
    actor: Option<u64>,
    kind: &str,
    payload: Option<Value>,
) -> laravel::Result<ProjectActivity> {
    push(ws, project, actor, now(), kind, payload).await
}

pub async fn created(ws: &CurrentWorkspace, project: &Project, actor: Option<u64>) -> laravel::Result<()> {
    log(ws, project, actor, "created", None).await.map(|_| ())
}

/// `trashed`, stamped with the instant the trash gave its issues, milestones and the project itself
/// (PHP's `destroy`). Written while the project is still live: a row under a trashed project is
/// refused by the door.
pub async fn trashed(
    ws: &CurrentWorkspace,
    project: &Project,
    actor: Option<u64>,
    at: Timestamp,
) -> laravel::Result<()> {
    push(ws, project, actor, at, "trashed", None).await.map(|_| ())
}

/// `restored`, stamped now, once the project is live again.
pub async fn restored(ws: &CurrentWorkspace, project: &Project, actor: Option<u64>) -> laravel::Result<()> {
    log(ws, project, actor, "restored", None).await.map(|_| ())
}

/// `member_added` / `member_removed`: the user's id and name, the name read through the door (a user
/// who is no longer a member of the workspace has none here; PHP's `User::find` is unscoped).
pub async fn member_changed(
    ws: &CurrentWorkspace,
    project: &Project,
    user_id: u64,
    added: bool,
    actor: Option<u64>,
) -> laravel::Result<()> {
    let users = member_users(ws, [user_id]).await?;
    let payload = json!({ "user_id": user_id, "user_name": users.get(&user_id).map(|user| &user.name) });
    let kind = if added { "member_added" } else { "member_removed" };
    log(ws, project, actor, kind, Some(payload)).await.map(|_| ())
}

/// `label_added` / `label_removed`: the label's id, name and colour, the label read through the door
/// (a corrupt link to another workspace's label records nulls, never its name; PHP's `Label::find`
/// is unscoped).
pub async fn label_changed(
    ws: &CurrentWorkspace,
    project: &Project,
    label_id: u64,
    added: bool,
    actor: Option<u64>,
) -> laravel::Result<()> {
    let label = ws.query::<Label>().filter(Label::id.eq(label_id)).first().await?;
    let payload = json!({
        "label_id": label_id,
        "label_name": label.as_ref().map(|label| &label.name),
        "label_color": label.as_ref().map(|label| &label.color),
    });
    let kind = if added { "label_added" } else { "label_removed" };
    log(ws, project, actor, kind, Some(payload)).await.map(|_| ())
}

pub async fn milestone_added(
    ws: &CurrentWorkspace,
    project: &Project,
    milestone: &ProjectMilestone,
    actor: Option<u64>,
) -> laravel::Result<()> {
    let payload = json!({ "milestone_id": milestone.id, "milestone_name": milestone.name });
    log(ws, project, actor, "milestone_added", Some(payload))
        .await
        .map(|_| ())
}

/// One row when the milestone's details changed (`fields`, in the table's column order) and another
/// when it was completed or reopened, so the feed reads the same as for projects. `milestone` is the
/// row as saved; `was_completed` is what it was before.
pub async fn milestone_updated(
    ws: &CurrentWorkspace,
    project: &Project,
    milestone: &ProjectMilestone,
    fields: &[&str],
    was_completed: bool,
    actor: Option<u64>,
) -> laravel::Result<()> {
    let at = now();
    let payload = json!({ "milestone_id": milestone.id, "milestone_name": milestone.name });

    if !fields.is_empty() {
        let mut with_fields = payload.clone();
        with_fields["fields"] = json!(fields);
        push(ws, project, actor, at, "milestone_updated", Some(with_fields)).await?;
    }

    let is_completed = milestone.completed_at.is_some();
    if is_completed != was_completed {
        let kind = if is_completed {
            "milestone_completed"
        } else {
            "milestone_reopened"
        };
        push(ws, project, actor, at, kind, Some(payload)).await?;
    }
    Ok(())
}

/// PHP's recorder writes "—" for a priority outside the table.
fn priority_label(priority: u8) -> String {
    priority_name(priority).unwrap_or_else(|| "—".to_owned())
}

/// Diffs the stored `project` (read back after the write) against `before` and writes one row per
/// change, in PHP's order, all stamped with one instant.
pub async fn record(
    ws: &CurrentWorkspace,
    project: &Project,
    before: &ProjectSnapshot,
    actor: Option<u64>,
) -> laravel::Result<()> {
    let at = now();
    let row = |kind: &'static str, payload: Option<Value>| push(ws, project, actor, at, kind, payload);

    if before.name != project.name {
        row("name_changed", Some(json!({ "from": before.name, "to": project.name }))).await?;
    }

    if before.description != project.description {
        row("description_changed", None).await?;
    }

    if before.state != project.state {
        row(
            "state_changed",
            Some(json!({ "from": before.state, "to": project.state })),
        )
        .await?;
    }

    if before.priority != project.priority {
        let payload = json!({
            "from": before.priority,
            "from_label": priority_label(before.priority),
            "to": project.priority,
            "to_label": priority_label(project.priority),
        });
        row("priority_changed", Some(payload)).await?;
    }

    if before.lead_user_id != project.lead_user_id {
        match project.lead_user_id {
            None => {
                row("lead_unset", None).await?;
            }
            Some(user_id) => {
                let users = member_users(ws, [user_id]).await?;
                let payload = json!({
                    "user_id": user_id,
                    "user_name": users.get(&user_id).map(|user| &user.name),
                });
                row("lead_set", Some(payload)).await?;
            }
        }
    }

    for (kind, from, to) in [
        ("start_date_changed", before.start_date, project.start_date),
        ("target_date_changed", before.target_date, project.target_date),
    ] {
        if from != to {
            let day = |day: Option<Date>| day.map(|day| day.to_string());
            row(kind, Some(json!({ "from": day(from), "to": day(to) }))).await?;
        }
    }

    Ok(())
}
