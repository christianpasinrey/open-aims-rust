//! PHP's `ProjectMilestoneDetailController::show`: one milestone of a project with its issues, its
//! progress and where it stands against its date.

use std::collections::HashSet;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::projects::counts::milestone_counts;
use crate::modules::projects::lookup::{
    IssueRows, NotFound, assignee_buckets, page_issues, percent, project_by_slug, state_json, states_by_name,
    team_json, teams_of,
};
use crate::modules::projects::models::ProjectMilestone;

pub async fn show(ws: CurrentWorkspace, Params((slug, milestone)): Params<(String, String)>) -> laravel::Result<Page> {
    // PHP's `whereNumber`: digits only (a `u64` parse would take `+5`); past `u64`, no milestone.
    let milestone = route_id_or_404(&milestone)?.unwrap_or(0);
    let project = project_by_slug(&ws, &slug).await?;
    let teams = teams_of(&ws, &project).await?;
    let milestones = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project.id))
        .order_by(ProjectMilestone::sort_order)
        .order_by(ProjectMilestone::id)
        .get()
        .await?;
    let counts = milestone_counts(
        &ws,
        &milestones.iter().map(|milestone| milestone.id).collect::<Vec<_>>(),
    )
    .await?;
    let current = milestones
        .iter()
        .find(|candidate| candidate.id == milestone)
        .ok_or(NotFound::Milestone)?;

    let issues = page_issues(
        &ws,
        Issue::project_id.eq(project.id) & Issue::project_milestone_id.eq(current.id),
    )
    .await?;
    let project_team_ids: Vec<u64> = teams.iter().map(|team| team.id).collect();
    let rows = IssueRows::load(&ws, &issues, &teams).await?;
    // The states of the project's teams plus those of any team an issue lives in, so a group always
    // has a known position and colour.
    let team_ids: Vec<u64> = project_team_ids
        .iter()
        .copied()
        .chain(issues.iter().map(|issue| issue.team_id))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let states = states_by_name(&ws, team_ids).await?;

    let of_type = |issues: &[&Issue], kind: &str| {
        issues
            .iter()
            .filter(|issue| rows.state(issue).is_some_and(|state| state.kind == kind))
            .count() as u64
    };
    let all: Vec<&Issue> = issues.iter().collect();
    let (total, completed, started) = (all.len() as u64, of_type(&all, "completed"), of_type(&all, "started"));

    let (status, days_left) = schedule(current, total, completed);

    Ok(inertia::render(
        "projects/milestones/Show",
        props! {
            project => json!({
                "id": project.id,
                "name": project.name,
                "slug": project.slug,
                "color": project.color,
                "icon": project.icon,
                "teams": teams.iter().map(team_json).collect::<Vec<_>>(),
            }),
            milestone => json!({
                "id": current.id,
                "name": current.name,
                "description": current.description,
                "target_date": current.target_date.map(|day| day.to_string()),
                "completed_at": current.completed_at.as_ref().map(iso8601),
                "status": status,
                "days_left": days_left,
            }),
            progress => json!({
                "total": total,
                "completed": completed,
                "started": started,
                "percent": percent(completed, total),
            }),
            state_breakdown => state_breakdown(&issues, &rows),
            assignees => assignee_buckets(&issues, &rows),
            states => states.iter().map(state_json).collect::<Vec<_>>(),
            milestones => milestones.iter().map(|item| {
                let (total, completed) = counts.get(&item.id).copied().unwrap_or((0, 0));
                json!({
                    "id": item.id,
                    "name": item.name,
                    "target_date": item.target_date.map(|day| day.to_string()),
                    "completed_at": item.completed_at.as_ref().map(iso8601),
                    "percent": percent(completed, total),
                })
            }).collect::<Vec<_>>(),
            issues => issues.iter().map(|issue| rows.json(issue)).collect::<Vec<_>>(),
        },
    ))
}

/// `completed`, `done` (every issue finished but nobody closed the milestone: a prompt, not a
/// missed deadline), `unscheduled`, or `overdue`/`on_track` with the days left from today (UTC).
fn schedule(milestone: &ProjectMilestone, total: u64, completed: u64) -> (&'static str, Option<i64>) {
    if milestone.completed_at.is_some() {
        return ("completed", None);
    }
    let today: Date = laravel::now().strftime("%Y-%m-%d").to_string().parse().expect("a date");
    let days_left = milestone
        .target_date
        .map(|target| i64::from(target.since(today).expect("dates in range").get_days()));
    if total > 0 && completed == total {
        return ("done", days_left);
    }
    match days_left {
        None => ("unscheduled", None),
        Some(days) if days < 0 => ("overdue", Some(days)),
        Some(days) => ("on_track", Some(days)),
    }
}

/// The issues grouped by state name (`—` for none), ordered by the group's first state position.
fn state_breakdown(issues: &[Issue], rows: &IssueRows) -> Vec<Value> {
    struct Group {
        name: String,
        kind: String,
        color: Option<String>,
        position: i64,
        count: u64,
    }
    let mut groups: Vec<Group> = Vec::new();
    for issue in issues {
        let state = rows.state(issue);
        let name = state.map_or("—", |state| state.name.as_str());
        match groups.iter_mut().find(|group| group.name == name) {
            Some(group) => group.count += 1,
            None => groups.push(Group {
                name: name.to_owned(),
                kind: state.map_or("unstarted", |state| state.kind.as_str()).to_owned(),
                color: state.map(|state| state.color.clone()),
                position: state.map_or(i64::MAX, |state| i64::from(state.position)),
                count: 1,
            }),
        }
    }
    groups.sort_by_key(|group| group.position);
    groups
        .into_iter()
        .map(|group| {
            json!({
                "name": group.name,
                "type": group.kind,
                "color": group.color,
                "position": group.position,
                "count": group.count,
            })
        })
        .collect()
}
