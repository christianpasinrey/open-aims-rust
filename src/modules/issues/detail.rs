//! PHP's `IssueDetailController::show`: one issue with everything its page shows.
//!
//! Every row is read through the door, one query per model, and matched in memory, so the number of
//! queries does not depend on how many comments, activities or relations the issue has. A row the
//! door cannot see (another workspace's, in a corrupt copy) is simply absent from the page. Users
//! are shown only while they are members of the workspace (see `docs/framework-notes.md`, Task 2.3).

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, Page, props};
use laravel::model::Column;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::core::text;
use crate::core::workspace::{CurrentWorkspace, WorkspaceOwned};
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::changes::queries::touched_by;
use crate::modules::clients::models::Client;
use crate::modules::cycles::models::Cycle;
use crate::modules::github::models::LINKABLE_ISSUE;
use crate::modules::github::panel;
use crate::modules::issues::handlers::{label_json, project_json};
use crate::modules::issues::identifier;
use crate::modules::issues::models::{Comment, FOR_CLIENT, Issue, IssueActivity, IssueRelation, IssueResource};
use crate::modules::issues::priority::{priority_names, priority_or_none};
use crate::modules::media::models::{ISSUE_RESOURCE_MEDIA, Media, url as media_url};
use crate::modules::plans::attach::{Planable, current_plan};
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::review::panel::of as panel_of_review;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::members::member_users;

/// Plans bigger than this are not sent inline (`plan_too_large`).
const PLAN_INLINE_LIMIT: usize = 200 * 1024;
const CYCLE_LIMIT: u64 = 50;
const PARENT_CANDIDATE_LIMIT: u64 = 300;

pub async fn show(ws: CurrentWorkspace, Params(identifier): Params<String>) -> laravel::Result<Page> {
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;

    let team_states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .get()
        .await?;
    let team_labels = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team.id))
        .order_by(Label::name)
        .get()
        .await?;
    let projects = ws.query::<Project>().order_by(Project::name).get().await?;
    let cycles = ws
        .query::<Cycle>()
        .filter(Cycle::team_id.eq(team.id))
        .order_by(Cycle::starts_at.desc())
        .limit(CYCLE_LIMIT)
        .get()
        .await?;

    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.eq(issue.id))
        .order_by(Comment::created_at)
        .order_by(Comment::id)
        .get()
        .await?;
    let activities = ws
        .query::<IssueActivity>()
        .filter(IssueActivity::issue_id.eq(issue.id))
        .order_by(IssueActivity::occurred_at)
        .order_by(IssueActivity::id)
        .get()
        .await?;
    let resources = ws
        .query::<IssueResource>()
        .filter(IssueResource::issue_id.eq(issue.id))
        .order_by(IssueResource::created_at.desc())
        .order_by(IssueResource::id.desc())
        .get()
        .await?;
    let files = files_of(&ws, &resources).await?;
    let children = ws
        .query::<Issue>()
        .filter(Issue::parent_issue_id.eq(issue.id))
        .order_by(Issue::id)
        .get()
        .await?;
    let parent = match issue.parent_issue_id {
        Some(id) => ws.query::<Issue>().filter(Issue::id.eq(id)).first().await?,
        None => None,
    };
    // The epic picker's options (the fork's): the team's open issues, newest first.
    let open_states = team_states
        .iter()
        .filter(|state| !matches!(state.kind.as_str(), "completed" | "canceled"))
        .map(|state| state.id);
    let not_offered = children.iter().map(|child| child.id).chain([issue.id]);
    let parent_candidates = ws
        .query::<Issue>()
        .filter(
            Issue::team_id.eq(team.id)
                & Issue::archived_at.is_null()
                & Issue::workflow_state_id.is_in(open_states.collect::<Vec<_>>())
                & Issue::id.is_not_in(not_offered.collect::<Vec<_>>()),
        )
        .order_by(Issue::number.desc())
        .limit(PARENT_CANDIDATE_LIMIT)
        .get()
        .await?;
    let labels = labels_of(&ws, &issue).await?;
    let cycle = match issue.cycle_id {
        Some(id) => match cycles.iter().find(|cycle| cycle.id == id) {
            Some(cycle) => Some(cycle.clone()),
            None => ws.query::<Cycle>().filter(Cycle::id.eq(id)).first().await?,
        },
        None => None,
    };
    let relations = relations_of(&ws, &issue, children.iter().map(|child| child.team_id)).await?;
    let plan = current_plan(&ws, Planable::Issue(&issue)).await?;

    let named = payload_refs(&activities);
    let mut state_ids: HashSet<u64> = HashSet::from([issue.workflow_state_id]);
    state_ids.extend(named.states.iter().copied());
    state_ids.extend(children.iter().map(|child| child.workflow_state_id));
    state_ids.extend(relations.others.values().map(|other| other.workflow_state_id));
    let states = states_by_id(&ws, &team_states, state_ids).await?;

    let mut user_ids: HashSet<u64> = HashSet::from([issue.creator_user_id]);
    user_ids.extend(named.users.iter().copied());
    user_ids.extend(issue.assignee_user_id);
    user_ids.extend(children.iter().filter_map(|child| child.assignee_user_id));
    user_ids.extend(comments.iter().map(|comment| comment.user_id));
    user_ids.extend(activities.iter().filter_map(|activity| activity.actor_user_id));
    user_ids.extend(resources.iter().filter_map(|resource| resource.created_by_user_id));
    let users = member_users(&ws, user_ids).await?;
    let contacts = contacts(&ws, &comments).await?;
    let known = Known {
        users: users.keys().copied().collect(),
        states: states.keys().copied().collect(),
        projects: projects.iter().map(|project| project.id).collect(),
        labels: present(&ws, Label::id, &named.labels).await?,
        cycles: present(&ws, Cycle::id, &named.cycles).await?,
        milestones: present(&ws, ProjectMilestone::id, &named.milestones).await?,
    };
    let user = |id: Option<u64>| id.and_then(|id| users.get(&id)).map(user_json);
    let state = |id: u64| states.get(&id);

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
            file.and_then(media_url)
        };
        resource_rows.push(json!({
            "id": resource.id,
            "type": resource.kind,
            "kind": resource.purpose,
            "is_plan": resource.is_plan,
            "name": resource.name,
            "url": url,
            "mime_type": file.and_then(|media| media.mime_type.as_ref()),
            "size": file.map(|media| media.size),
            "created_at": resource.created_at.as_ref().map(iso8601),
            "creator": user(resource.created_by_user_id),
        }));
    }

    let project = issue
        .project_id
        .and_then(|id| projects.iter().find(|project| project.id == id));
    let has_client = project.is_some_and(|project| project.client_id.is_some());

    let issue_json = json!({
        "id": issue.id,
        "identifier": format!("{}-{}", team.key, issue.number),
        "number": issue.number,
        "title": issue.title,
        "description": issue.description,
        "client_summary": issue.client_summary,
        "git_branch_name": issue.git_branch_name,
        "priority": issue.priority,
        "priority_label": priority_or_none(issue.priority),
        "estimate": issue.estimate.map(text::php_number),
        "due_date": issue.due_date.map(|day| day.to_string()),
        // The date of an epic or a story is the one their portal shows.
        "client_sees_due_date": has_client && children.iter().any(|child| child.variant_label.is_none()),
        "started_at": issue.started_at.as_ref().map(iso8601),
        "completed_at": issue.completed_at.as_ref().map(iso8601),
        "canceled_at": issue.canceled_at.as_ref().map(iso8601),
        "state": state(issue.workflow_state_id).map(|state| state_json(state, true)),
        "assignee": user(issue.assignee_user_id),
        "creator": user(Some(issue.creator_user_id)),
        "project": project.map(|project| {
            let mut row = project_json(project);
            row["has_client"] = json!(has_client);
            row
        }),
        "cycle": cycle.as_ref().map(cycle_json),
        "labels": labels.iter().map(label_json).collect::<Vec<_>>(),
        "parent": parent.as_ref().map(|parent| json!({
            "id": parent.id,
            "identifier": format!("{}-{}", team.key, parent.number),
            "title": parent.title,
        })),
        "children": children.iter().map(|child| json!({
            "id": child.id,
            // The child's own team key: a child of another team is not `{this team}-{number}`.
            "identifier": format!("{}-{}", relations.teams.get(&child.team_id).map_or(team.key.as_str(), |team| team.key.as_str()), child.number),
            "title": child.title,
            "priority": child.priority,
            "state": state(child.workflow_state_id).map(|state| state_json(state, false)),
            "assignee": child.assignee_user_id.and_then(|id| users.get(&id)).map(|user| json!({
                "id": user.id, "name": user.name,
            })),
        })).collect::<Vec<_>>(),
        "resources": resource_rows,
        "latest_plan": latest_plan,
        "latest_plan_content": latest_plan_content,
        "plan_too_large": plan_too_large,
        "created_at": issue.created_at.as_ref().map(iso8601),
        "updated_at": issue.updated_at.as_ref().map(iso8601),
    });

    let github = panel::linked(&ws, LINKABLE_ISSUE, issue.id).await?;

    Ok(inertia::render(
        "issues/Show",
        props! {
            team => json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color }),
            issue => issue_json,
            comments => comments.iter().map(|comment| json!({
                "id": comment.id,
                "body": comment.body,
                "user": user(Some(comment.user_id)).or_else(|| contacts.get(&comment.user_id).map(user_json)),
                "visibility": comment.visibility,
                "from_client": contacts.contains_key(&comment.user_id),
                "created_at": comment.created_at.as_ref().map(iso8601),
                "edited_at": comment.edited_at.as_ref().map(iso8601),
            })).collect::<Vec<_>>(),
            states => team_states.iter().map(|state| json!({
                "id": state.id, "name": state.name, "type": state.kind, "color": state.color, "position": state.position,
            })).collect::<Vec<_>>(),
            priorities => priority_names(),
            parent_candidates => parent_candidates.iter().map(|candidate| json!({
                "id": candidate.id,
                "identifier": format!("{}-{}", team.key, candidate.number),
                "title": candidate.title,
            })).collect::<Vec<_>>(),
            cycles => cycles.iter().map(cycle_json).collect::<Vec<_>>(),
            labels => team_labels.iter().map(label_json).collect::<Vec<_>>(),
            projects => projects.iter().map(project_json).collect::<Vec<_>>(),
            legacy_linked_pull_requests => panel::legacy(&ws, issue.id).await?,
            linked_branches => github.branches,
            linked_pull_requests => github.pull_requests,
            available_github_sources => panel::available(&ws).await?,
            activities => activities.iter().map(|activity| json!({
                "id": activity.id,
                "kind": activity.kind,
                "payload": activity_payload(activity, &known),
                "occurred_at": iso8601(&activity.occurred_at),
                "actor": user(activity.actor_user_id),
            })).collect::<Vec<_>>(),
            relations => relations.render(&states),
            changes => match ws.is_editor() {
                // It names issues and branches of every project.
                true => touched_by(&ws, &issue).await?.map(|touched| touched.json()),
                false => None,
            },
            review => panel_of_review(&ws, &issue, &team, parent.as_ref()).await?,
            support_ticket => crate::modules::support::present(&ws, &issue).await?,
        },
    ))
}

/// The authors among the contacts of the workspace's clients, who are no members of it.
async fn contacts(ws: &CurrentWorkspace, comments: &[Comment]) -> laravel::Result<HashMap<u64, User>> {
    let authors: HashSet<u64> = comments
        .iter()
        .filter(|comment| comment.visibility == FOR_CLIENT)
        .map(|comment| comment.user_id)
        .collect();
    if authors.is_empty() {
        return Ok(HashMap::new());
    }
    let clients = ws.query::<Client>().pluck(Client::id).await?;
    Ok(User::query()
        .filter(User::id.is_in(authors.into_iter().collect::<Vec<_>>()) & User::client_id.is_in(clients))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect())
}

/// An `estimate_changed` payload holds floats; PHP encoded `3.0` as `3`, and so does the page.
/// Names in the payload of a row the workspace does not have are blanked (see [`Known`]).
fn activity_payload(activity: &IssueActivity, known: &Known) -> Option<Value> {
    let mut payload = activity.payload.clone()?;
    if activity.kind == "estimate_changed" {
        for key in ["from", "to"] {
            if let Some(number) = payload.get(key).and_then(Value::as_f64) {
                payload[key] = text::php_number(number);
            }
        }
    }
    known.blank_foreign_names(&activity.kind, &mut payload);
    Some(payload)
}

/// The ids the payloads of the page's activities name, by kind of row.
#[derive(Default)]
struct PayloadRefs {
    users: HashSet<u64>,
    labels: HashSet<u64>,
    cycles: HashSet<u64>,
    milestones: HashSet<u64>,
    states: HashSet<u64>,
}

/// The id a payload names: a JSON number or a numeric string (what a copied row may hold).
pub(crate) fn payload_id(value: &Value, key: &str) -> Option<u64> {
    match value.get(key)? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn payload_refs(activities: &[IssueActivity]) -> PayloadRefs {
    let mut refs = PayloadRefs::default();
    for activity in activities {
        let Some(payload) = &activity.payload else { continue };
        match activity.kind.as_str() {
            "assigned" => refs.users.extend(payload_id(payload, "user_id")),
            "label_added" | "label_removed" => refs.labels.extend(payload_id(payload, "label_id")),
            "cycle_set" => refs.cycles.extend(payload_id(payload, "cycle_id")),
            "milestone_set" => refs.milestones.extend(payload_id(payload, "milestone_id")),
            "status_changed" => {
                for side in ["from", "to"] {
                    refs.states
                        .extend(payload.get(side).and_then(|state| payload_id(state, "id")));
                }
            }
            _ => {}
        }
    }
    refs
}

/// Keeps the reference only when its id is usable and was found in the workspace; otherwise every
/// field but the id is `null` (so a field added later is hidden by default), and a reference that is
/// not even an object is `null`.
pub(crate) fn only_if_found(reference: &mut Value, id_key: &str, found: &HashSet<u64>) {
    if payload_id(reference, id_key).is_some_and(|id| found.contains(&id)) {
        return;
    }
    match reference.as_object_mut() {
        Some(fields) => {
            for (key, value) in fields.iter_mut() {
                if key != id_key {
                    *value = Value::Null;
                }
            }
        }
        None => *reference = Value::Null,
    }
}

/// Which of `ids` are rows the door sees: one query, or none when there are no ids.
pub(crate) async fn present<M: WorkspaceOwned>(
    ws: &CurrentWorkspace,
    id: Column<M, u64>,
    ids: &HashSet<u64>,
) -> laravel::Result<HashSet<u64>> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let ids: Vec<u64> = ids.iter().copied().collect();
    Ok(ws
        .query::<M>()
        .filter(id.is_in(ids))
        .pluck(id)
        .await?
        .into_iter()
        .collect())
}

/// The rows of this workspace that activity payloads may name. An activity stores the name next to
/// the id; a copied row written before decision D2 can hold the name of a row of another workspace,
/// so a name whose id is not found here (a user not a member, a project, label, cycle, milestone or
/// state outside the workspace) is shown as `null`. Keys and their order stay as stored. Ruling of
/// fix round 1 of Task 2.3; PHP shows the stored name.
struct Known {
    users: HashSet<u64>,
    states: HashSet<u64>,
    projects: HashSet<u64>,
    labels: HashSet<u64>,
    cycles: HashSet<u64>,
    milestones: HashSet<u64>,
}

impl Known {
    fn blank_foreign_names(&self, kind: &str, payload: &mut Value) {
        match kind {
            "assigned" => only_if_found(payload, "user_id", &self.users),
            "project_set" => only_if_found(payload, "project_id", &self.projects),
            "cycle_set" => only_if_found(payload, "cycle_id", &self.cycles),
            "milestone_set" => only_if_found(payload, "milestone_id", &self.milestones),
            "label_added" | "label_removed" => only_if_found(payload, "label_id", &self.labels),
            "status_changed" => {
                for side in ["from", "to"] {
                    if let Some(state) = payload.get_mut(side).filter(|state| !state.is_null()) {
                        only_if_found(state, "id", &self.states);
                    }
                }
            }
            // Kinds whose payload names nothing of another row (plain values, or the issue's own
            // resource).
            "created"
            | "archived"
            | "unarchived"
            | "title_changed"
            | "description_changed"
            | "priority_changed"
            | "unassigned"
            | "project_unset"
            | "cycle_unset"
            | "milestone_unset"
            | "due_date_changed"
            | "estimate_changed"
            | "resource_added"
            | "resource_removed"
            // What a link wrote: the name, number, title and address of the workspace's own branch
            // or pull request, as they were then.
            | "branch_linked"
            | "pull_request_linked"
            | "branch_merged" => {}
            // A kind this page does not know may name anything: fail closed, keeping the keys.
            _ => match payload.as_object_mut() {
                Some(fields) => fields.values_mut().for_each(|value| *value = Value::Null),
                None => *payload = Value::Null,
            },
        }
    }
}

fn user_json(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name, "email": user.email })
}

fn day(date: &Timestamp) -> String {
    date.strftime("%Y-%m-%d").to_string()
}

fn cycle_json(cycle: &Cycle) -> Value {
    json!({
        "id": cycle.id,
        "number": cycle.number,
        "name": cycle.name,
        "starts_at": day(&cycle.starts_at),
        "ends_at": day(&cycle.ends_at),
    })
}

/// A state as the page shows it: `id` only where PHP includes it.
fn state_json(state: &WorkflowState, with_id: bool) -> Value {
    if with_id {
        json!({ "id": state.id, "name": state.name, "type": state.kind, "color": state.color })
    } else {
        json!({ "name": state.name, "type": state.kind, "color": state.color })
    }
}

/// The issue's labels, in `label_id` order (as `issues/Index`), skipping any the door cannot read.
async fn labels_of(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<Label>> {
    let ids = ws
        .query::<IssueLabel>()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .order_by(IssueLabel::label_id)
        .pluck(IssueLabel::label_id)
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

/// The first `attachment` file of each resource (`getFirstMedia('attachment')`).
async fn files_of(ws: &CurrentWorkspace, resources: &[IssueResource]) -> laravel::Result<HashMap<u64, Media>> {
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
            Media::model_type.eq(ISSUE_RESOURCE_MEDIA)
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

/// The states `ids` name, from the team's own list where possible and from one more query for the
/// rest (an issue related to another team's issue). Another workspace's states are never found.
async fn states_by_id(
    ws: &CurrentWorkspace,
    team_states: &[WorkflowState],
    ids: HashSet<u64>,
) -> laravel::Result<HashMap<u64, WorkflowState>> {
    let mut states: HashMap<u64, WorkflowState> = team_states.iter().map(|state| (state.id, state.clone())).collect();
    let missing: Vec<u64> = ids.into_iter().filter(|id| !states.contains_key(id)).collect();
    if !missing.is_empty() {
        for state in ws
            .query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(missing))
            .get()
            .await?
        {
            states.insert(state.id, state);
        }
    }
    Ok(states)
}

/// The issue's relations with the issues at their other ends, skipping a relation whose other issue
/// is trashed or not in the workspace (PHP answers 500 for a trashed one; decision D5).
struct Relations {
    outgoing: Vec<IssueRelation>,
    incoming: Vec<IssueRelation>,
    others: HashMap<u64, Issue>,
    teams: HashMap<u64, Team>,
}

/// `extra_team_ids` ride along in the one query for the teams of the other issues.
async fn relations_of(
    ws: &CurrentWorkspace,
    issue: &Issue,
    extra_team_ids: impl IntoIterator<Item = u64>,
) -> laravel::Result<Relations> {
    let rows = ws
        .query::<IssueRelation>()
        .filter(IssueRelation::source_issue_id.eq(issue.id) | IssueRelation::target_issue_id.eq(issue.id))
        .order_by(IssueRelation::id)
        .get()
        .await?;
    let mut outgoing: Vec<IssueRelation> = rows
        .iter()
        .filter(|relation| relation.source_issue_id == issue.id)
        .cloned()
        .collect();
    // MySQL reads PHP's `where source_issue_id = ?` through the unique key (source, target, type).
    outgoing.sort_by_key(|relation| (relation.target_issue_id, relation.id));
    let incoming = rows
        .into_iter()
        .filter(|relation| relation.target_issue_id == issue.id)
        .collect::<Vec<_>>();

    let ids: Vec<u64> = outgoing
        .iter()
        .map(|relation| relation.target_issue_id)
        .chain(incoming.iter().map(|relation| relation.source_issue_id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let others: HashMap<u64, Issue> = if ids.is_empty() {
        HashMap::new()
    } else {
        ws.query::<Issue>()
            .filter(Issue::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .map(|other| (other.id, other))
            .collect()
    };
    let team_ids: Vec<u64> = others
        .values()
        .map(|other| other.team_id)
        .chain(extra_team_ids)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let teams = if team_ids.is_empty() {
        HashMap::new()
    } else {
        ws.query::<Team>()
            .filter(Team::id.is_in(team_ids))
            .get()
            .await?
            .into_iter()
            .map(|team| (team.id, team))
            .collect()
    };
    Ok(Relations {
        outgoing,
        incoming,
        others,
        teams,
    })
}

impl Relations {
    fn render(&self, states: &HashMap<u64, WorkflowState>) -> Value {
        let shape = |other_id: u64| {
            let other = self.others.get(&other_id)?;
            let key = self.teams.get(&other.team_id).map_or("", |team| team.key.as_str());
            Some((
                format!("{key}-{}", other.number),
                json!({
                    "identifier": format!("{key}-{}", other.number),
                    "title": other.title,
                    "state": states.get(&other.workflow_state_id).map(|state| state_json(state, false)),
                }),
            ))
        };
        let out = |kind: &str| -> Vec<(String, Value)> {
            self.outgoing
                .iter()
                .filter(|relation| relation.kind == kind)
                .filter_map(|relation| shape(relation.target_issue_id))
                .collect()
        };
        let incoming = |kind: &str| -> Vec<(String, Value)> {
            self.incoming
                .iter()
                .filter(|relation| relation.kind == kind)
                .filter_map(|relation| shape(relation.source_issue_id))
                .collect()
        };
        let plain = |rows: Vec<(String, Value)>| rows.into_iter().map(|(_, value)| value).collect::<Vec<_>>();

        let mut seen = HashSet::new();
        let related = out("related")
            .into_iter()
            .chain(incoming("related"))
            .filter(|(identifier, _)| seen.insert(identifier.clone()))
            .map(|(_, value)| value)
            .collect::<Vec<_>>();

        json!({
            "blocks": plain(out("blocks")),
            "blocked_by": plain(incoming("blocks")),
            "related": related,
            "duplicate_of": plain(out("duplicate")),
        })
    }
}
