//! PHP's `CycleDetailController::show`: one cycle with its progress, breakdowns, issues and
//! resources. Every model is read once through the door and matched in memory, so the number of
//! queries does not depend on how many issues, labels or resources the cycle has. Users are shown
//! only while members of the workspace (decision D46).

use std::collections::{HashMap, HashSet};

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::cycles::list::date_string;
use crate::modules::cycles::lookup::{self, route_number};
use crate::modules::cycles::models::{Cycle, CycleResource};
use crate::modules::issues::handlers::{labels_by_issue, project_json};
use crate::modules::issues::models::Issue;
use crate::modules::issues::priority::priority_name;
use crate::modules::media::models::{CYCLE_RESOURCE_MEDIA, Media, url as media_url};
use crate::modules::projects::lookup::{ISSUE_LIMIT, bucket_by_assignee, percent};
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{Label, Team, WorkflowState};
use crate::modules::workspaces::members::member_users;

#[laravel::query]
pub struct CycleShowQuery {
    pub team: Option<String>,
}

pub async fn show(
    ws: CurrentWorkspace,
    Params(number): Params<String>,
    Query(query): Query<CycleShowQuery>,
) -> laravel::Result<Page> {
    let number = route_number(&number)?;
    let (team, cycle) = lookup::resolve(&ws, query.team.as_deref(), number).await??;

    let issues = ws
        .query::<Issue>()
        .filter(Issue::cycle_id.eq(cycle.id) & Issue::archived_at.is_null())
        // `CASE WHEN priority = 0 THEN 5 ELSE priority END`: urgent first, "no priority" last.
        .in_order_of(Issue::priority, [1_u8, 2, 3, 4, 0])
        .order_by(Issue::updated_at.desc())
        .limit(ISSUE_LIMIT)
        .get()
        .await?;
    let states = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .get()
        .await?;

    let related = Related::load(&ws, &issues, &states).await?;
    let completed = |issue: &Issue| related.kind(issue) == Some("completed");

    let total = issues.len() as u64;
    let done = issues.iter().filter(|issue| completed(issue)).count() as u64;
    let started = issues
        .iter()
        .filter(|issue| related.kind(issue) == Some("started"))
        .count();

    let now = laravel::now().timestamp();
    let status = status_of(&cycle, now);
    let weekdays_left = (status == "current").then(|| weekdays(now, cycle.ends_at));

    let resources = resources_of(&ws, &cycle).await?;
    let labels = labels_by_issue(&ws, &issues).await?;

    let rows = Rows {
        issues: &issues,
        related: &related,
        labels: &labels,
    };
    Ok(inertia::render(
        "cycles/Show",
        props! {
            team => json!({ "id": team.id, "name": team.name, "key": team.key, "color": team.color }),
            cycle => json!({
                "id": cycle.id,
                "number": cycle.number,
                "name": cycle.name,
                "description": cycle.description,
                "starts_at": date_string(&cycle.starts_at),
                "ends_at": date_string(&cycle.ends_at),
                "completed_at": cycle.completed_at.as_ref().map(iso8601),
                "status": status,
                "weekdays_left": weekdays_left,
                "resources": resources,
            }),
            progress => json!({
                "total": total,
                "completed": done,
                "started": started,
                "percent": percent(done, total),
                "scope_change_percent": Value::Null,
            }),
            assignees => rows.assignees(),
            labels_breakdown => rows.labels_breakdown(),
            priority_breakdown => rows.priority_breakdown(),
            projects_breakdown => rows.projects_breakdown(),
            states => states.iter().map(|state| json!({
                "id": state.id, "name": state.name, "type": state.kind, "color": state.color, "position": state.position,
            })).collect::<Vec<_>>(),
            issues => rows.issues_json(&team),
        },
    ))
}

fn status_of(cycle: &Cycle, now: Timestamp) -> &'static str {
    if cycle.completed_at.is_some() {
        "completed"
    } else if cycle.starts_at <= now && cycle.ends_at >= now {
        "current"
    } else if cycle.starts_at > now {
        "upcoming"
    } else {
        "past"
    }
}

/// The Monday-to-Friday days from today's date to the end date, both included (`0` when today is
/// after it).
fn weekdays(now: Timestamp, ends_at: Timestamp) -> u32 {
    let (today, last) = (
        now.as_second().div_euclid(86_400),
        ends_at.as_second().div_euclid(86_400),
    );
    if last < today {
        return 0;
    }
    // Five a week, then the days left over. Day 0 (1970-01-01) was a Thursday. No loop over the
    // days: PHP's counts them one by one up to a date a member chose.
    let (weeks, rest) = ((last - today + 1) / 7, (last - today + 1) % 7);
    let extra = (0..rest)
        .filter(|offset| !matches!((today + weeks * 7 + offset + 4).rem_euclid(7), 0 | 6))
        .count() as i64;
    u32::try_from(weeks * 5 + extra).unwrap_or(u32::MAX)
}

/// What the issues point at, each read once: their own states, teams, projects, assignees.
struct Related {
    states: HashMap<u64, WorkflowState>,
    teams: HashMap<u64, Team>,
    projects: HashMap<u64, Project>,
    users: HashMap<u64, User>,
}

impl Related {
    async fn load(ws: &CurrentWorkspace, issues: &[Issue], team_states: &[WorkflowState]) -> laravel::Result<Self> {
        let mut states: HashMap<u64, WorkflowState> =
            team_states.iter().map(|state| (state.id, state.clone())).collect();
        let missing: Vec<u64> = issues
            .iter()
            .map(|issue| issue.workflow_state_id)
            .filter(|id| !states.contains_key(id))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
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
        let team_ids: Vec<u64> = issues
            .iter()
            .map(|issue| issue.team_id)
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
        let project_ids: Vec<u64> = issues
            .iter()
            .filter_map(|issue| issue.project_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        // A trashed project, or one of another workspace, is not there: the issue has none.
        let projects = if project_ids.is_empty() {
            HashMap::new()
        } else {
            ws.query::<Project>()
                .filter(Project::id.is_in(project_ids))
                .get()
                .await?
                .into_iter()
                .map(|project| (project.id, project))
                .collect()
        };
        let users = member_users(ws, issues.iter().filter_map(|issue| issue.assignee_user_id)).await?;
        Ok(Self {
            states,
            teams,
            projects,
            users,
        })
    }

    fn kind(&self, issue: &Issue) -> Option<&str> {
        self.states
            .get(&issue.workflow_state_id)
            .map(|state| state.kind.as_str())
    }
}

struct Rows<'a> {
    issues: &'a [Issue],
    related: &'a Related,
    labels: &'a HashMap<u64, Vec<Label>>,
}

fn user_json(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name, "email": user.email })
}

/// Counts per group in order of first appearance, then stably sorted by `total`, largest first.
struct Bucket<K> {
    key: K,
    total: u64,
    completed: u64,
}

/// Groups in the order they first appear, each found through a map (security review M3: a page of
/// 500 issues with many labels each stays linear in its label links).
struct Tally<K> {
    buckets: Vec<Bucket<K>>,
    at: HashMap<K, usize>,
}

impl<K: Copy + Eq + std::hash::Hash> Tally<K> {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            at: HashMap::new(),
        }
    }

    fn add(&mut self, key: K, completed: bool) {
        let buckets = &mut self.buckets;
        let at = *self.at.entry(key).or_insert_with(|| {
            buckets.push(Bucket {
                key,
                total: 0,
                completed: 0,
            });
            buckets.len() - 1
        });
        buckets[at].total += 1;
        buckets[at].completed += u64::from(completed);
    }
}

impl Rows<'_> {
    fn done(&self, issue: &Issue) -> bool {
        self.related.kind(issue) == Some("completed")
    }

    /// The rule of the project pages (`projects::lookup::bucket_by_assignee`): an assignee who is
    /// no longer a member is not named and counts with the unassigned issues (D46).
    fn assignees(&self) -> Vec<Value> {
        bucket_by_assignee(self.issues, &self.related.users, |issue| self.done(issue))
            .into_iter()
            .map(|bucket| {
                json!({
                    "user": bucket.user.map(user_json),
                    "completed": bucket.completed,
                    "total": bucket.total,
                    "percent": percent(bucket.completed, bucket.total),
                })
            })
            .collect()
    }

    fn labels_breakdown(&self) -> Vec<Value> {
        let mut tally = Tally::new();
        let mut known: HashMap<u64, &Label> = HashMap::new();
        for issue in self.issues {
            let done = self.done(issue);
            for label in self.labels.get(&issue.id).into_iter().flatten() {
                known.entry(label.id).or_insert(label);
                tally.add(label.id, done);
            }
        }
        let mut buckets = tally.buckets;
        buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.total));
        buckets
            .iter()
            .map(|bucket| {
                let label = known[&bucket.key];
                json!({
                    "label": { "id": label.id, "name": label.name, "color": label.color },
                    "total": bucket.total,
                    "completed": bucket.completed,
                    "percent": percent(bucket.completed, bucket.total),
                })
            })
            .collect()
    }

    fn priority_breakdown(&self) -> Vec<Value> {
        let mut tally = Tally::new();
        for issue in self.issues {
            tally.add(issue.priority, self.done(issue));
        }
        let mut buckets = tally.buckets;
        // Urgent, High, Medium, Low, then No priority.
        let rank = |priority: u8| match priority {
            0 => 4,
            other => other - 1,
        };
        buckets.sort_by_key(|bucket| rank(bucket.key));
        buckets
            .iter()
            .map(|bucket| {
                json!({
                    "priority": bucket.key,
                    "total": bucket.total,
                    "completed": bucket.completed,
                    "label": priority_name(bucket.key).unwrap_or("No priority"),
                    "percent": percent(bucket.completed, bucket.total),
                })
            })
            .collect()
    }

    fn projects_breakdown(&self) -> Vec<Value> {
        let mut tally = Tally::new();
        for issue in self.issues {
            let live = issue.project_id.filter(|id| self.related.projects.contains_key(id));
            tally.add(live, self.done(issue));
        }
        let mut buckets = tally.buckets;
        buckets.sort_by_key(|bucket| std::cmp::Reverse(bucket.total));
        buckets
            .iter()
            .map(|bucket| {
                json!({
                    "project": bucket.key.and_then(|id| self.related.projects.get(&id)).map(project_json),
                    "total": bucket.total,
                    "completed": bucket.completed,
                    "percent": percent(bucket.completed, bucket.total),
                })
            })
            .collect()
    }

    fn issues_json(&self, team: &Team) -> Vec<Value> {
        self.issues
            .iter()
            .map(|issue| {
                let key = self
                    .related
                    .teams
                    .get(&issue.team_id)
                    .map_or(team.key.as_str(), |team| team.key.as_str());
                json!({
                    "id": issue.id,
                    "identifier": format!("{key}-{}", issue.number),
                    "number": issue.number,
                    "title": issue.title,
                    "priority": issue.priority,
                    "state_id": issue.workflow_state_id,
                    "state": self.related.states.get(&issue.workflow_state_id).map(|state| json!({
                        "name": state.name, "type": state.kind, "color": state.color,
                    })),
                    "assignee": issue.assignee_user_id.and_then(|id| self.related.users.get(&id)).map(user_json),
                    "project": issue.project_id.and_then(|id| self.related.projects.get(&id)).map(project_json),
                    "labels": self.labels.get(&issue.id).map(|labels| labels.iter().map(|label| json!({
                        "id": label.id, "name": label.name, "color": label.color,
                    })).collect::<Vec<_>>()).unwrap_or_default(),
                    "completed_at": issue.completed_at.as_ref().map(iso8601),
                    "updated_at": issue.updated_at.as_ref().map(iso8601),
                })
            })
            .collect()
    }
}

/// The cycle's resources, newest first: a link's URL, or the file's public URL.
async fn resources_of(ws: &CurrentWorkspace, cycle: &Cycle) -> laravel::Result<Vec<Value>> {
    let resources = ws
        .query::<CycleResource>()
        .filter(CycleResource::cycle_id.eq(cycle.id))
        .order_by(CycleResource::created_at.desc())
        .order_by(CycleResource::id.desc())
        .get()
        .await?;
    let file_ids: Vec<u64> = resources
        .iter()
        .filter(|resource| resource.kind != "link")
        .map(|resource| resource.id)
        .collect();
    let mut files: HashMap<u64, Media> = HashMap::new();
    if !file_ids.is_empty() {
        let media = ws
            .query::<Media>()
            .filter(
                Media::model_type.eq(CYCLE_RESOURCE_MEDIA)
                    & Media::model_id.is_in(file_ids)
                    & Media::collection_name.eq("attachment"),
            )
            .order_by(Media::order_column)
            .order_by(Media::id)
            .get()
            .await?;
        for media in media {
            files.entry(media.model_id).or_insert(media);
        }
    }
    let creators = member_users(ws, resources.iter().filter_map(|resource| resource.created_by_user_id)).await?;

    let mut rows = Vec::new();
    for resource in &resources {
        let file = files.get(&resource.id);
        let url = if resource.kind == "link" {
            resource.url.clone()
        } else {
            file.map(media_url).transpose()?
        };
        rows.push(json!({
            "id": resource.id,
            "type": resource.kind,
            "name": resource.name,
            "url": url,
            "mime_type": file.and_then(|media| media.mime_type.as_ref()),
            "size": file.map(|media| media.size),
            "created_at": resource.created_at.as_ref().map(iso8601),
            "creator": resource.created_by_user_id.and_then(|id| creators.get(&id)).map(user_json),
        }));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 4.2 characterization: the one `percent` (`projects::lookup::percent`) gives what the
    /// page's own copy gave (`(part as f64 / whole as f64 * 100.0).round() as i64`, removed) for every
    /// (done, total) pair the pages can meet, and PHP's `(int) round(..)` half-up values on a few
    /// known points.
    #[test]
    fn both_percents_agree() {
        let removed_copy = |part: u64, whole: u64| -> i64 {
            if whole == 0 {
                return 0;
            }
            (part as f64 / whole as f64 * 100.0).round() as i64
        };
        for whole in 0..=300_u64 {
            for part in 0..=whole {
                assert_eq!(
                    i64::try_from(percent(part, whole)).unwrap(),
                    removed_copy(part, whole),
                    "{part}/{whole}"
                );
            }
        }
        for (part, whole) in [
            (1_u64, 1_000_000_u64),
            (499_999, 1_000_000),
            (5, 1_000_000),
            (123_456_789, 987_654_321),
        ] {
            assert_eq!(i64::try_from(percent(part, whole)).unwrap(), removed_copy(part, whole));
        }
        let known = [
            (0, 0, 0),
            (1, 2, 50),
            (1, 3, 33),
            (2, 3, 67),
            (1, 8, 13),
            (3, 8, 38),
            (5, 8, 63),
            (1, 200, 1),
            (7, 7, 100),
        ];
        for (part, whole, expected) in known {
            assert_eq!(percent(part, whole), expected, "{part}/{whole}");
        }
    }

    #[test]
    fn the_weekdays_equal_a_count_day_by_day() {
        for start in 0..14_i64 {
            for length in 0..40_i64 {
                let (now, end) = (start * 86_400 + 5_000, (start + length) * 86_400);
                let (now, end) = (
                    Timestamp::from_second(now).unwrap(),
                    Timestamp::from_second(end).unwrap(),
                );
                let slow = (start..=start + length)
                    .filter(|day| !matches!((day + 4).rem_euclid(7), 0 | 6))
                    .count();
                assert_eq!(weekdays(now, end) as usize, slow, "{start} {length}");
            }
        }
        let past = (
            Timestamp::from_second(10 * 86_400).unwrap(),
            Timestamp::from_second(3 * 86_400).unwrap(),
        );
        assert_eq!(weekdays(past.0, past.1), 0);
    }
}
