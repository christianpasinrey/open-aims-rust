//! PHP's `ProjectDetailController::show`: one project with everything its page shows.
//!
//! Every model is read once through the door, with ids batched, and matched in memory, so the
//! number of queries does not depend on how many issues, milestones or activities the project has.
//! Users are shown only while members of the workspace (D46); the names a payload stored are blanked
//! when their row is not found in the workspace (D47); the three GitHub props are `[]` until
//! Phase 5 (D29).

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::{iso8601, serialize_day};
use crate::modules::issues::detail::{only_if_found, payload_id, present};
use crate::modules::issues::handlers::label_json;
use crate::modules::issues::models::Issue;
use crate::modules::media::models::{Media, PROJECT_RESOURCE_MEDIA, url as media_url};
use crate::modules::plans::attach::{Planable, current_plan};
use crate::modules::projects::counts::milestone_counts;
use crate::modules::projects::list::workspace_users;
use crate::modules::projects::lookup::{
    IssueRows, page_issues, percent, project_by_slug, state_json, states_by_name, team_json, teams_of, user_json,
};
use crate::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource,
};
use crate::modules::teams::models::Label;
use crate::modules::workspaces::members::member_users;

const TABS: [&str; 5] = ["overview", "activity", "issues", "milestones", "graphs"];
/// Plans bigger than this are not sent inline (`plan_too_large`).
const PLAN_INLINE_LIMIT: usize = 200 * 1024;

#[laravel::query]
pub struct ShowQuery {
    pub tab: Option<String>,
}

pub async fn show(
    ws: CurrentWorkspace,
    Params(slug): Params<String>,
    Query(query): Query<ShowQuery>,
) -> laravel::Result<Page> {
    let tab = query
        .tab
        .and_then(|tab| TABS.iter().find(|candidate| **candidate == tab).copied())
        .unwrap_or(TABS[0]);
    let project = project_by_slug(&ws, &slug).await??;

    let teams = teams_of(&ws, &project).await?;
    let team_ids: Vec<u64> = teams.iter().map(|team| team.id).collect();
    let attached = attached_labels(&ws, &project).await?;
    let members = ws
        .query::<ProjectMember>()
        .filter(ProjectMember::project_id.eq(project.id))
        .order_by(ProjectMember::id)
        .get()
        .await?;
    let milestones = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .order_by(ProjectMilestone::sort_order)
        .order_by(ProjectMilestone::id)
        .get()
        .await?;
    let milestone_counts = milestone_counts(
        &ws,
        &milestones.iter().map(|milestone| milestone.id).collect::<Vec<_>>(),
    )
    .await?;
    let resources = ws
        .query::<ProjectResource>()
        .filter(ProjectResource::project_id.eq(project.id))
        .order_by(ProjectResource::created_at.desc())
        .order_by(ProjectResource::id.desc())
        .get()
        .await?;
    let files = files_of(&ws, &resources).await?;
    let activities = ws
        .query::<ProjectActivity>()
        .filter(ProjectActivity::project_id.eq(project.id))
        .order_by(ProjectActivity::occurred_at)
        .order_by(ProjectActivity::id)
        .get()
        .await?;
    let plan = current_plan(&ws, Planable::Project(&project)).await?;

    let issues = page_issues(&ws, Issue::project_id.eq(project.id)).await?;
    let rows = IssueRows::load(&ws, &issues, &[]).await?;
    let states = states_by_name(&ws, team_ids.clone()).await?;

    let available_labels = if team_ids.is_empty() {
        Vec::new()
    } else {
        let attached_ids: Vec<u64> = attached.iter().map(|label| label.id).collect();
        let mut pool = ws.query::<Label>().filter(Label::team_id.is_in(team_ids.clone()));
        if !attached_ids.is_empty() {
            pool = pool.filter(!Label::id.is_in(attached_ids));
        }
        pool.order_by(Label::name).order_by(Label::id).get().await?
    };
    let member_ids: HashSet<u64> = members.iter().map(|member| member.user_id).collect();
    let available_members: Vec<Value> = workspace_users(&ws)
        .await?
        .iter()
        .filter(|user| !member_ids.contains(&user.id))
        .map(user_json)
        .collect();

    let named = payload_refs(&activities);
    let users = member_users(
        &ws,
        project
            .lead_user_id
            .into_iter()
            .chain(members.iter().map(|member| member.user_id))
            .chain(resources.iter().filter_map(|resource| resource.created_by_user_id))
            .chain(activities.iter().filter_map(|activity| activity.actor_user_id))
            .chain(named.users.iter().copied()),
    )
    .await?;
    let known = Known {
        users: users.keys().copied().collect(),
        labels: present(&ws, Label::id, &named.labels).await?,
        milestones: present(&ws, ProjectMilestone::id, &named.milestones).await?,
    };
    let user = |id: Option<u64>| id.and_then(|id| users.get(&id)).map(user_json);

    // Progress counts only the (at most 500) issues the page lists.
    let completed = issues
        .iter()
        .filter(|issue| rows.state(issue).is_some_and(|state| state.kind == "completed"))
        .count() as u64;
    let started = issues
        .iter()
        .filter(|issue| rows.state(issue).is_some_and(|state| state.kind == "started"))
        .count() as u64;
    let total = issues.len() as u64;

    let plan_too_large = plan.as_ref().is_some_and(|plan| plan.content.len() > PLAN_INLINE_LIMIT);
    let latest_plan = plan.as_ref().map(|plan| {
        json!({
            "id": plan.id,
            "format": plan.format,
            "libs": plan.libs,
            "version": plan.version,
            "name": format!("plan.{}", plan.format),
            "url": format!("{}/plans/{}/raw", laravel::config().app.url.trim_end_matches('/'), plan.id),
            "uploaded_at": plan.created_at.as_ref().map(iso8601),
        })
    });
    let latest_plan_content = plan.as_ref().filter(|_| !plan_too_large).map(|plan| &plan.content);

    let mut resource_rows = Vec::new();
    for resource in &resources {
        let file = files.get(&resource.id);
        let url = if resource.kind == "link" {
            resource.url.clone()
        } else {
            file.map(media_url).transpose()?
        };
        resource_rows.push(json!({
            "id": resource.id,
            "type": resource.kind,
            "is_plan": resource.is_plan,
            "name": resource.name,
            "url": url,
            "mime_type": file.and_then(|media| media.mime_type.as_ref()),
            "size": file.map(|media| media.size),
            "created_at": resource.created_at.as_ref().map(iso8601),
            "creator": user(resource.created_by_user_id),
        }));
    }

    let project_json = json!({
        "id": project.id,
        "name": project.name,
        "slug": project.slug,
        "description": project.description,
        "state": project.state,
        "priority": project.priority,
        "color": project.color,
        "icon": project.icon,
        "start_date": project.start_date.map(|day| day.to_string()),
        "target_date": project.target_date.map(|day| day.to_string()),
        "completed_at": project.completed_at.as_ref().map(iso8601),
        "lead": user(project.lead_user_id),
        "members": members.iter().filter_map(|member| {
            let user = users.get(&member.user_id)?;
            Some(json!({ "id": user.id, "name": user.name, "email": user.email, "role": member.role }))
        }).collect::<Vec<_>>(),
        "milestones": milestones.iter().map(|milestone| {
            let (total, completed) = milestone_counts.get(&milestone.id).copied().unwrap_or((0, 0));
            json!({
                "id": milestone.id,
                "name": milestone.name,
                "description": milestone.description,
                // PHP serialises the `Carbon` here, not a date string (D50).
                "target_date": carbon_json(milestone),
                "completed_at": milestone.completed_at.as_ref().map(iso8601),
                "issue_count": total,
                "completed_count": completed,
                "percent": percent(completed, total),
            })
        }).collect::<Vec<_>>(),
        "teams": teams.iter().map(team_json).collect::<Vec<_>>(),
        "resources": resource_rows,
        "latest_plan": latest_plan,
        "latest_plan_content": latest_plan_content,
        "plan_too_large": plan_too_large,
    });

    Ok(inertia::render(
        "projects/Show",
        props! {
            tab => tab,
            progress => json!({
                "total": total,
                "completed": completed,
                "started": started,
                "percent": percent(completed, total),
            }),
            assignees => assignee_buckets(&issues, &rows),
            labels => attached.iter().map(label_json).collect::<Vec<_>>(),
            available_labels => available_labels.iter().map(label_json).collect::<Vec<_>>(),
            available_members => available_members,
            activities => activities.iter().map(|activity| json!({
                "id": activity.id,
                "kind": activity.kind,
                "payload": activity_payload(activity, &known),
                "occurred_at": iso8601(&activity.occurred_at),
                "actor": user(activity.actor_user_id),
            })).collect::<Vec<_>>(),
            states => states.iter().map(state_json).collect::<Vec<_>>(),
            project => project_json,
            issues => issues.iter().map(|issue| rows.json(issue)).collect::<Vec<_>>(),
            linked_branches => Vec::<Value>::new(),
            linked_pull_requests => Vec::<Value>::new(),
            available_github_sources => Vec::<Value>::new(),
        },
    ))
}

/// A milestone's date as PHP's JSON encoder writes the `Carbon` (`2026-02-01T00:00:00.000000Z`).
fn carbon_json(milestone: &ProjectMilestone) -> Value {
    serde_json::to_value(CarbonDay(milestone.target_date)).expect("a date serialises")
}

struct CarbonDay(Option<laravel::time::civil::Date>);

impl serde::Serialize for CarbonDay {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serialize_day(&self.0, serializer)
    }
}

/// The labels attached to the project, in label id order, skipping any the door cannot read.
async fn attached_labels(ws: &CurrentWorkspace, project: &Project) -> laravel::Result<Vec<Label>> {
    let ids = ws
        .query::<ProjectLabel>()
        .filter(ProjectLabel::project_id.eq(project.id))
        .order_by(ProjectLabel::label_id)
        .pluck(ProjectLabel::label_id)
        .await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    ws.query::<Label>()
        .filter(Label::id.is_in(ids))
        .order_by(Label::id)
        .get()
        .await
}

/// The first `attachment` file of each file resource (`getFirstMedia('attachment')`).
async fn files_of(ws: &CurrentWorkspace, resources: &[ProjectResource]) -> laravel::Result<HashMap<u64, Media>> {
    let ids: Vec<u64> = resources
        .iter()
        .filter(|resource| resource.kind != "link")
        .map(|resource| resource.id)
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let media = ws
        .query::<Media>()
        .filter(
            Media::model_type.eq(PROJECT_RESOURCE_MEDIA)
                & Media::model_id.is_in(ids)
                & Media::collection_name.eq("attachment"),
        )
        .order_by(Media::order_column)
        .order_by(Media::id)
        .get()
        .await?;
    let mut files = HashMap::new();
    for media in media {
        files.entry(media.model_id).or_insert(media);
    }
    Ok(files)
}

/// One bucket per assignee (`0` for none or for one who is no longer a member), biggest first.
fn assignee_buckets(issues: &[crate::modules::issues::models::Issue], rows: &IssueRows) -> Vec<Value> {
    struct Bucket<'a> {
        key: u64,
        user: Option<&'a crate::models::User>,
        total: u64,
        completed: u64,
    }
    let mut buckets: Vec<Bucket> = Vec::new();
    for issue in issues {
        let assignee = rows.assignee(issue);
        let key = assignee.map_or(0, |user| user.id);
        let index = match buckets.iter().position(|bucket| bucket.key == key) {
            Some(index) => index,
            None => {
                buckets.push(Bucket {
                    key,
                    user: assignee,
                    total: 0,
                    completed: 0,
                });
                buckets.len() - 1
            }
        };
        buckets[index].total += 1;
        if rows.state(issue).is_some_and(|state| state.kind == "completed") {
            buckets[index].completed += 1;
        }
    }
    buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.total));
    buckets
        .into_iter()
        .map(|bucket| {
            json!({
                "user": bucket.user.map(user_json),
                "total": bucket.total,
                "completed": bucket.completed,
                "percent": percent(bucket.completed, bucket.total),
            })
        })
        .collect()
}

/// The ids the payloads of the page's activities name, by kind of row.
#[derive(Default)]
struct PayloadRefs {
    users: HashSet<u64>,
    labels: HashSet<u64>,
    milestones: HashSet<u64>,
}

fn payload_refs(activities: &[ProjectActivity]) -> PayloadRefs {
    let mut refs = PayloadRefs::default();
    for activity in activities {
        let Some(payload) = &activity.payload else { continue };
        match activity.kind.as_str() {
            "lead_set" | "member_added" | "member_removed" => refs.users.extend(payload_id(payload, "user_id")),
            "label_added" | "label_removed" => refs.labels.extend(payload_id(payload, "label_id")),
            kind if kind.starts_with("milestone_") => refs.milestones.extend(payload_id(payload, "milestone_id")),
            _ => {}
        }
    }
    refs
}

/// The rows of this workspace that activity payloads may name. An activity stores the name next to
/// the id, so a name whose id is not found here (a user who is not a member, a label or milestone of
/// the workspace that is gone or belongs elsewhere) is shown as `null` (D47; PHP shows the stored
/// name).
struct Known {
    users: HashSet<u64>,
    labels: HashSet<u64>,
    milestones: HashSet<u64>,
}

fn activity_payload(activity: &ProjectActivity, known: &Known) -> Option<Value> {
    let mut payload = activity.payload.clone()?;
    match activity.kind.as_str() {
        "lead_set" | "member_added" | "member_removed" => only_if_found(&mut payload, "user_id", &known.users),
        "label_added" | "label_removed" => only_if_found(&mut payload, "label_id", &known.labels),
        "milestone_added" | "milestone_updated" | "milestone_completed" | "milestone_reopened" => {
            only_if_found(&mut payload, "milestone_id", &known.milestones);
        }
        // Kinds whose payload names nothing of another row (plain values, or the project's own
        // resource).
        "created"
        | "name_changed"
        | "description_changed"
        | "state_changed"
        | "priority_changed"
        | "lead_unset"
        | "start_date_changed"
        | "target_date_changed"
        | "resource_added"
        | "resource_removed"
        | "trashed"
        | "restored" => {}
        // A kind this page does not know may name anything: fail closed, keeping the keys.
        _ => match payload.as_object_mut() {
            Some(fields) => fields.values_mut().for_each(|value| *value = Value::Null),
            None => payload = Value::Null,
        },
    }
    Some(payload)
}
