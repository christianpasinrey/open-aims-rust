//! The issue filters `issues-list` and `board-issues` share (PHP repeats them in each tool): `team`,
//! `state`, `assignee`, `priority`, `labels`, `project` and `cycle_number`. Every lookup is a
//! subquery through the door, so a value naming another workspace's row matches nothing.

use laravel::db::Builder;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::validation::{Validated, php_int, php_is_numeric, php_string};
use crate::models::User;
use crate::modules::cycles::models::Cycle;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};

/// Narrows `issues` by the filters `args` carries. An unknown team is the tool's error.
pub async fn apply(
    ws: &CurrentWorkspace,
    user_id: u64,
    args: &Validated<'_>,
    mut issues: Builder<Issue>,
) -> Result<Builder<Issue>, ToolError> {
    if let Some(team) = args.filled("team") {
        let team = php_string(team);
        let Some(team_id) = ws
            .query::<Team>()
            .filter(Team::key.eq(team.to_ascii_uppercase()))
            .value(Team::id)
            .await?
        else {
            return Err(ToolError::message(format!("Team '{team}' not found.")));
        };
        issues = issues.filter(Issue::team_id.eq(team_id));
    }

    if let Some(state) = args.filled("state") {
        let states = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::kind.eq(php_string(state)))
            .select_column(WorkflowState::id);
        issues = issues.filter(Issue::workflow_state_id.is_in(states));
    }

    if let Some(assignee) = args.filled("assignee") {
        issues = match php_string(assignee).as_str() {
            "me" => issues.filter(Issue::assignee_user_id.eq(user_id)),
            "unassigned" => issues.filter(Issue::assignee_user_id.is_null()),
            // A negative id names nobody; ids start at 1.
            _ if php_is_numeric(assignee) => {
                issues.filter(Issue::assignee_user_id.eq(u64::try_from(php_int(assignee)).unwrap_or(0)))
            }
            email => issues.filter(
                Issue::assignee_user_id.is_in(User::query().filter(User::email.eq(email)).select_column(User::id)),
            ),
        };
    }

    if let Some(priority) = args.get("priority") {
        issues = issues.filter(Issue::priority.eq(u8::try_from(php_int(priority)).unwrap_or(u8::MAX)));
    }

    // One subquery per requested label, as PHP adds one `whereHas` per label. PHP sets no limit on
    // the list; the request body limit (2 MB) is what bounds it.
    if args.filled("labels").is_some() {
        for name in args.items("labels") {
            let label_ids = ws
                .query::<Label>()
                .filter(Label::name.eq(php_string(name)))
                .select_column(Label::id);
            let labelled = ws
                .query::<IssueLabel>()
                .filter(IssueLabel::label_id.is_in(label_ids))
                .select_column(IssueLabel::issue_id);
            issues = issues.filter(Issue::id.is_in(labelled));
        }
    }

    if let Some(project) = args.filled("project") {
        let projects = ws
            .query::<Project>()
            .filter(Project::slug.eq(php_string(project)))
            .select_column(Project::id);
        issues = issues.filter(Issue::project_id.is_in(projects));
    }

    if let Some(cycle_number) = args.filled("cycle_number") {
        let cycles = ws
            .query::<Cycle>()
            .filter(Cycle::number.eq(u32::try_from(php_int(cycle_number)).unwrap_or(u32::MAX)))
            .select_column(Cycle::id);
        issues = issues.filter(Issue::cycle_id.is_in(cycles));
    }

    Ok(issues)
}
