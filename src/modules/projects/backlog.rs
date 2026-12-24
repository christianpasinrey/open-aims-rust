//! The product backlog of a project (the fork's `ProductBacklogController`): its open work, epics and
//! stories with their tasks and then the loose tasks, in the order the team drags it to.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::Fill;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::text;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::cycles::models::Cycle;
use crate::modules::cycles::write::midnight;
use crate::modules::issues::models::Issue;
use crate::modules::issues::tree::{STORY_LABEL, WorkTree};
use crate::modules::projects::lookup::{project_by_slug, teams_by_ids};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, WorkflowState};
use crate::modules::workspaces::members::member_users;

/// `GET /projects/{slug}/backlog`.
pub async fn show(ws: CurrentWorkspace, Params(slug): Params<String>) -> laravel::Result<Page> {
    let project = project_by_slug(&ws, &slug).await?;
    let open_states: HashMap<u64, WorkflowState> = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::kind.is_not_in(["completed", "canceled"]))
        .get()
        .await?
        .into_iter()
        .map(|state| (state.id, state))
        .collect();
    let issues = ws
        .query::<Issue>()
        .filter(
            Issue::project_id.eq(project.id)
                & Issue::archived_at.is_null()
                & Issue::workflow_state_id.is_in(open_states.keys().copied().collect::<Vec<_>>()),
        )
        .order_by(Issue::sort_order)
        .order_by(Issue::number)
        .order_by(Issue::id)
        .get()
        .await?;

    let team_ids = unique(issues.iter().map(|issue| issue.team_id));
    let team_keys: HashMap<u64, String> = teams_by_ids(&ws, team_ids.clone())
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect();
    let cycles: HashMap<u64, Cycle> = ws
        .query::<Cycle>()
        .filter(Cycle::id.is_in(unique(issues.iter().filter_map(|issue| issue.cycle_id))))
        .get()
        .await?
        .into_iter()
        .map(|cycle| (cycle.id, cycle))
        .collect();
    let assignees: HashSet<u64> = issues.iter().filter_map(|issue| issue.assignee_user_id).collect();
    let users = member_users(&ws, assignees).await?;
    let sprints = ws
        .query::<Cycle>()
        .filter(
            Cycle::team_id.is_in(team_ids)
                & Cycle::completed_at.is_null()
                & Cycle::ends_at.ge(midnight(laravel::now().date())),
        )
        .order_by(Cycle::starts_at)
        .order_by(Cycle::id)
        .get()
        .await?;

    let row = |issue: &Issue| {
        json!({
            "id": issue.id,
            "identifier": format!("{}-{}", team_keys.get(&issue.team_id).map_or("", String::as_str), issue.number),
            "title": issue.title,
            "priority": issue.priority,
            "estimate": issue.estimate.map(text::php_number),
            "state": open_states.get(&issue.workflow_state_id).map(|state| json!({
                "name": state.name, "type": state.kind, "color": state.color,
            })),
            "assignee": issue.assignee_user_id.and_then(|id| users.get(&id)).map(|user| &user.name),
            "cycle": issue.cycle_id.and_then(|id| cycles.get(&id)).map(|cycle| json!({
                "id": cycle.id, "name": cycle.name,
            })),
            "team_id": issue.team_id,
            "due_date": issue.due_date.map(|day| day.to_string()),
        })
    };
    let tree = WorkTree::new(&issues, labelled_stories(&ws, &issues).await?);
    let roots: Vec<&Issue> = tree.roots().collect();
    let epics: Vec<Value> = groups_of(&tree, &roots)
        .into_iter()
        .map(|epic| {
            let mut epic_row = row(epic);
            epic_row["area"] = json!(tree.parent(epic).map(|parent| &parent.title));
            epic_row["is_area"] = json!(tree.is_area(epic));
            epic_row["client_sees_due_date"] = json!(
                project.client_id.is_some() && tree.children(epic).iter().any(|child| child.variant_label.is_none())
            );
            // The stories of an epic are listed after it, each with its own tasks.
            epic_row["children"] = tasks_of(&tree, tree.children(epic)).map(row).collect();
            epic_row
        })
        .collect();

    Ok(inertia::render(
        "projects/Backlog",
        props! {
            project => json!({ "id": project.id, "slug": project.slug, "name": project.name, "color": project.color }),
            epics => epics,
            tasks => tasks_of(&tree, &roots).map(row).collect::<Vec<_>>(),
            sprints => sprints.iter().map(|sprint| json!({
                "id": sprint.id, "team_id": sprint.team_id, "name": sprint.name,
            })).collect::<Vec<_>>(),
        },
    ))
}

fn unique(ids: impl Iterator<Item = u64>) -> Vec<u64> {
    ids.collect::<HashSet<_>>().into_iter().collect()
}

fn tasks_of<'a>(tree: &WorkTree<'a>, issues: &[&'a Issue]) -> impl Iterator<Item = &'a Issue> {
    issues.iter().copied().filter(|issue| tree.is_task(issue))
}

/// The epics and stories among `issues`, each followed by those inside it. A list of what is left,
/// not a recursion: nothing limits how deep issues hang, and an overflowed stack ends the process.
fn groups_of<'a>(tree: &WorkTree<'a>, issues: &[&'a Issue]) -> Vec<&'a Issue> {
    let mut groups = Vec::new();
    let mut left: Vec<&Issue> = issues.iter().rev().copied().collect();
    while let Some(issue) = left.pop() {
        if !tree.is_task(issue) {
            groups.push(issue);
            left.extend(tree.children(issue).iter().rev().copied());
        }
    }
    groups
}

async fn labelled_stories(ws: &CurrentWorkspace, issues: &[Issue]) -> laravel::Result<HashSet<u64>> {
    let labels = ws
        .query::<Label>()
        .filter(Label::name.eq(STORY_LABEL))
        .pluck(Label::id)
        .await?;
    if labels.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(ws
        .query::<IssueLabel>()
        .filter(
            IssueLabel::label_id.is_in(labels)
                & IssueLabel::issue_id.is_in(issues.iter().map(|issue| issue.id).collect::<Vec<_>>()),
        )
        .pluck(IssueLabel::issue_id)
        .await?
        .into_iter()
        .collect())
}

#[laravel::input]
#[validate(authenticated)]
struct Order {
    // The fork has no cap.
    #[validate(required, max_items(5000))]
    issue_ids: Vec<u64>,
}

#[derive(Fill)]
#[fills(Issue)]
struct Position {
    sort_order: u64,
}

/// `PUT /projects/{slug}/backlog/order`: the issues take the order of `issue_ids`; the ids that are
/// not of this project are ignored, and an issue already in its place is not written.
pub async fn reorder(
    ws: CurrentWorkspace,
    Params(slug): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let project = project_by_slug(&ws, &slug).await?;
    let form: Order = request.validate().await?;
    save_order(&ws, &project, &form.issue_ids).await?;

    Ok(Redirect::back())
}

pub(crate) async fn save_order(ws: &CurrentWorkspace, project: &Project, issue_ids: &[u64]) -> laravel::Result<()> {
    db::transaction(async |_| {
        // All the rows first and by id, so two people dragging at once wait instead of deadlocking.
        let mut issues: HashMap<u64, Issue> = ws
            .query::<Issue>()
            .filter(Issue::project_id.eq(project.id) & Issue::id.is_in(issue_ids.to_vec()))
            .order_by(Issue::id)
            .lock_for_update()
            .get()
            .await?
            .into_iter()
            .map(|issue| (issue.id, issue))
            .collect();
        let mut sort_order = 0;
        for id in issue_ids {
            // Taken out, so an id sent twice counts once.
            let Some(issue) = issues.remove(id) else { continue };
            sort_order += 1000;
            if issue.sort_order != sort_order {
                ws.update(&issue, Position { sort_order }).await?;
            }
        }
        Ok(())
    })
    .await
}
