//! PHP: `App\Modules\Issues\Mcp\Tools\PresentsBoardIssues`, the shape the `board-*` tools (and
//! `issues-start`) give an issue: ids and colours for a client that draws an interface, and an
//! absolute `url`. One mapping, so a list row and the detail of the same issue cannot disagree.
//!
//! Every read goes through the door and a list costs a fixed number of queries whatever its length
//! (one per related model, matched in memory). A user is shown only while a member of the
//! workspace, so an assignee or an author who left shows as `null`.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::php_trim;
use crate::models::{User, php_date};
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::modules::workspaces::models::WorkspaceMember;

/// Longest branch name [`branch_name`] suggests.
const BRANCH_NAME_MAX: usize = 60;

/// The rows keyed by `id`.
pub fn by_id<T>(rows: Vec<T>, id: impl Fn(&T) -> u64) -> HashMap<u64, T> {
    rows.into_iter().map(|row| (id(&row), row)).collect()
}

/// The users among `ids` who are members of the workspace, by id: one query. Anyone else (never a
/// member, or gone since) is left out, so callers show `null` for them.
pub async fn member_users(ws: &CurrentWorkspace, ids: Vec<u64>) -> laravel::Result<HashMap<u64, User>> {
    let members = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.is_in(ids.clone()))
        .select_column(WorkspaceMember::user_id);
    let users = User::query()
        .filter(User::id.is_in(ids) & User::id.is_in(members))
        .get()
        .await?;
    Ok(by_id(users, |user| user.id))
}

/// PHP's `IssuePriority::label()`.
pub fn priority_label(priority: u8) -> Option<&'static str> {
    Some(match priority {
        0 => "No priority",
        1 => "Urgent",
        2 => "High",
        3 => "Medium",
        4 => "Low",
        _ => return None,
    })
}

/// PHP's `boardStateRow`.
pub fn state_row(state: &WorkflowState) -> Value {
    json!({
        "id": state.id,
        "name": state.name,
        "type": state.kind,
        "color": state.color,
        "position": state.position,
    })
}

/// PHP's `boardIssueUrl`: `APP_URL` without a trailing slash, then `/issues/{identifier}`.
pub fn issue_url(identifier: &str) -> String {
    format!(
        "{}/issues/{identifier}",
        laravel::config().app.url.trim_end_matches('/')
    )
}

/// PHP's `issueBranchName`: the branch already stored (GitHub pull requests link to the issue by
/// exact match on it), else the identifier and the title as a slug, at most 60 characters.
pub fn branch_name(stored: Option<&str>, title: &str, identifier: &str) -> String {
    let stored = php_trim(stored.unwrap_or_default());
    if !stored.is_empty() {
        return stored.to_owned();
    }

    let prefix = identifier.to_lowercase();
    let slug = slug(title);
    if slug.is_empty() {
        return prefix;
    }
    let joined: String = format!("{prefix}-{slug}").chars().take(BRANCH_NAME_MAX).collect();
    joined.trim_end_matches('-').to_owned()
}

/// Laravel's `Str::slug`, as the port spells it (decision D19): transliterated to ASCII with
/// `deunicode`, where Laravel uses `voku/portable-ascii` (see "Deliberate deviations" in
/// `docs/framework-notes.md`). `@` reads as `at`, anything but letters, digits, whitespace, `-` and
/// `_` is dropped, and runs of those separators collapse to one `-`.
pub fn slug(title: &str) -> String {
    let ascii = deunicode::deunicode(title).replace('@', "-at-").to_lowercase();
    let kept: String = ascii
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_'))
        .collect();
    kept.split(|c: char| c.is_whitespace() || matches!(c, '-' | '_'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// What [`row`](Board::row) needs for a list of issues, read once for the whole list.
pub struct Board {
    teams: HashMap<u64, Team>,
    states: HashMap<u64, WorkflowState>,
    assignees: HashMap<u64, User>,
    projects: HashMap<u64, Project>,
    cycles: HashMap<u64, Cycle>,
    labels: HashMap<u64, Vec<Label>>,
}

impl Board {
    /// The related rows of `issues`: seven queries (teams, states, assignees, projects, cycles,
    /// issue labels, labels), however many issues there are. A related row the door cannot read
    /// is left out and shows as `null`, as PHP shows a relation that did not load.
    pub async fn load(ws: &CurrentWorkspace, issues: &[Issue]) -> laravel::Result<Self> {
        let ids = |column: fn(&Issue) -> Option<u64>| issues.iter().filter_map(column).collect::<Vec<_>>();

        let teams = ws
            .query::<Team>()
            .filter(Team::id.is_in(ids(|issue| Some(issue.team_id))))
            .get()
            .await?;
        let states = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(ids(|issue| Some(issue.workflow_state_id))))
            .get()
            .await?;
        let assignees = member_users(ws, ids(|issue| issue.assignee_user_id)).await?;
        let projects = ws
            .query::<Project>()
            .filter(Project::id.is_in(ids(|issue| issue.project_id)))
            .get()
            .await?;
        let cycles = ws
            .query::<Cycle>()
            .filter(Cycle::id.is_in(ids(|issue| issue.cycle_id)))
            .get()
            .await?;
        // PHP's `belongsToMany` load has no `ORDER BY`: the label ids' order within an issue.
        let issue_labels = ws
            .query::<IssueLabel>()
            .filter(IssueLabel::issue_id.is_in(ids(|issue| Some(issue.id))))
            .order_by(IssueLabel::label_id)
            .get()
            .await?;
        let labels = by_id(
            ws.query::<Label>()
                .filter(Label::id.is_in(issue_labels.iter().map(|row| row.label_id).collect::<Vec<_>>()))
                .get()
                .await?,
            |label| label.id,
        );
        let mut labels_of: HashMap<u64, Vec<Label>> = HashMap::new();
        for row in &issue_labels {
            if let Some(label) = labels.get(&row.label_id) {
                labels_of.entry(row.issue_id).or_default().push(label.clone());
            }
        }

        Ok(Self {
            teams: by_id(teams, |team| team.id),
            states: by_id(states, |state| state.id),
            assignees,
            projects: by_id(projects, |project| project.id),
            cycles: by_id(cycles, |cycle| cycle.id),
            labels: labels_of,
        })
    }

    /// PHP's `boardIdentifier`: `TEAMKEY-N` with the issue's own team (an empty key when the team
    /// is not readable).
    pub fn identifier(&self, issue: &Issue) -> String {
        let key = self.teams.get(&issue.team_id).map_or("", |team| team.key.as_str());
        format!("{key}-{}", issue.number)
    }

    /// PHP's `boardIssueRow`.
    pub fn row(&self, issue: &Issue) -> Value {
        let identifier = self.identifier(issue);
        let state = self.states.get(&issue.workflow_state_id);
        let team = self.teams.get(&issue.team_id);
        let labels: Vec<Value> = self
            .labels
            .get(&issue.id)
            .map(|labels| {
                labels
                    .iter()
                    .map(|label| json!({ "name": label.name, "color": label.color }))
                    .collect()
            })
            .unwrap_or_default();

        json!({
            "identifier": identifier,
            "title": issue.title,
            "state": state.map(|state| json!({
                "id": state.id,
                "name": state.name,
                "type": state.kind,
                "color": state.color,
            })),
            "priority": { "value": issue.priority, "label": priority_label(issue.priority) },
            "assignee": issue
                .assignee_user_id
                .and_then(|id| self.assignees.get(&id))
                .map(|user| json!({ "id": user.id, "name": user.name })),
            "team": { "key": team.map(|team| &team.key), "color": team.map(|team| &team.color) },
            "project": issue
                .project_id
                .and_then(|id| self.projects.get(&id))
                .map(|project| json!({ "slug": project.slug, "name": project.name })),
            "labels": labels,
            "cycle_number": issue.cycle_id.and_then(|id| self.cycles.get(&id)).map(|cycle| cycle.number),
            "updated_at": issue.updated_at.as_ref().map(php_date::iso8601),
            "url": issue_url(&identifier),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{branch_name, priority_label, slug};

    #[test]
    fn builds_the_branch_name_from_the_identifier_and_the_title() {
        for (title, expected) in [
            ("Fix login redirect", "eng-12-fix-login-redirect"),
            ("Añadir tokens — ¡ya!", "eng-12-anadir-tokens-ya"),
            ("!!! ??", "eng-12"),
            // Decision D19: `deunicode` spells an emoji where Laravel's `Str::slug` drops it (PHP: `eng-12`).
            ("🚀🚀", "eng-12-rocket-rocket"),
        ] {
            assert_eq!(branch_name(None, title, "ENG-12"), expected, "{title}");
        }
    }

    #[test]
    fn cuts_a_long_branch_name_to_60_characters_without_a_trailing_hyphen() {
        // "eng-12-" and 53 characters land exactly on a hyphen.
        let branch = branch_name(None, &"abcdefgh ".repeat(12), "ENG-12");
        assert_eq!(branch, "eng-12-abcdefgh-abcdefgh-abcdefgh-abcdefgh-abcdefgh-abcdefgh");
        assert!(branch.len() <= 60 && !branch.ends_with('-'));
    }

    #[test]
    fn prefers_the_stored_branch_name_and_trims_it() {
        assert_eq!(branch_name(Some("feat/custom"), "Fix login", "ENG-1"), "feat/custom");
        assert_eq!(branch_name(Some("  feat/x \n"), "Fix login", "ENG-1"), "feat/x");
        assert_eq!(branch_name(Some("   "), "Fix login", "ENG-1"), "eng-1-fix-login");
    }

    #[test]
    fn slugs_like_laravels_str_slug() {
        assert_eq!(slug("a_b  c--d"), "a-b-c-d");
        assert_eq!(slug("me@home"), "me-at-home");
    }

    #[test]
    fn labels_the_priorities() {
        assert_eq!(priority_label(0), Some("No priority"));
        assert_eq!(priority_label(4), Some("Low"));
        assert_eq!(priority_label(5), None);
    }
}
