//! PHP: `ResolvesIssueRefs`, the lookups the issue MCP tools share (the person lookup,
//! `resolveWorkspaceMember`, is `workspaces::mcp::members::workspace_member`). Every read goes
//! through the door, so a reference to another workspace answers like one that names nothing.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{php_string, php_trim};
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{Label, Team};

/// An issue identifier, `TEAMKEY-N` (no `u` flag in PHP, so ASCII digits).
static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Za-z]+)-([0-9]+)$").expect("a valid pattern"));

/// PHP's `findIssueByIdentifier`: a `TEAMKEY-N` issue of this workspace, or why there is none.
pub async fn find_issue_by_identifier(
    ws: &CurrentWorkspace,
    identifier: &str,
) -> laravel::Result<Result<Issue, String>> {
    let identifier = php_trim(identifier);
    let Some(parts) = IDENTIFIER.captures(identifier) else {
        return Ok(Err(format!(
            "Invalid issue identifier '{identifier}'. Expected TEAMKEY-N (e.g. \"LAM-275\")."
        )));
    };
    let key = parts[1].to_ascii_uppercase();
    let digits = &parts[2];

    let Some(team) = ws.query::<Team>().filter(Team::key.eq(&key)).first().await? else {
        return Ok(Err(format!(
            "Team '{key}' not found in workspace '{}'.",
            ws.workspace().slug
        )));
    };
    let number = digits.parse::<u64>().unwrap_or(u64::MAX);
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;

    Ok(issue.ok_or_else(|| format!("{key}-{digits} not found.")))
}

/// What [`find_issue_by_identifier`] answers for a well-formed `identifier` whose team exists and
/// whose issue does not: for a tool whose write found the issue gone since that lookup.
pub fn issue_not_found_text(identifier: &str) -> String {
    let identifier = php_trim(identifier);
    match IDENTIFIER.captures(identifier) {
        Some(parts) => format!("{}-{} not found.", parts[1].to_ascii_uppercase(), &parts[2]),
        None => format!("{identifier} not found."),
    }
}

/// PHP's `resolveProjectMilestone`: a milestone of one project, by id or case-insensitive name.
pub async fn project_milestone(
    ws: &CurrentWorkspace,
    project_id: Option<u64>,
    reference: &str,
) -> laravel::Result<Result<u64, String>> {
    let reference = php_trim(reference);
    let Some(project_id) = project_id else {
        return Ok(Err(NO_PROJECT.to_owned()));
    };
    let (project_name, milestones) = project_and_milestones(ws, project_id).await?;

    if !reference.is_empty()
        && reference.bytes().all(|byte| byte.is_ascii_digit())
        && let Some(milestone) = milestones
            .iter()
            .find(|milestone| reference.parse() == Ok(milestone.id))
    {
        return Ok(Ok(milestone.id));
    }

    let describe = |milestone: &ProjectMilestone| format!("{} (id {})", milestone.name, milestone.id);
    let wanted = reference.to_lowercase();
    let matches: Vec<&ProjectMilestone> = milestones
        .iter()
        .filter(|milestone| milestone.name.to_lowercase() == wanted)
        .collect();

    Ok(match matches.as_slice() {
        [milestone] => Ok(milestone.id),
        [] => Err(not_found(reference, &project_name, &milestones)),
        several => Err(format!(
            "Milestone name '{reference}' is ambiguous in project '{project_name}'. Pass its id instead: {}.",
            several
                .iter()
                .map(|milestone| describe(milestone))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    })
}

/// The text [`project_milestone`] answers when `reference` names no milestone of `project_id`
/// ("has no project" for none), whether or not one of that name exists there now: for a milestone
/// resolved against another project than the one the issue turned out to have (review M11).
pub async fn milestone_not_found(
    ws: &CurrentWorkspace,
    project_id: Option<u64>,
    reference: &str,
) -> laravel::Result<String> {
    let Some(project_id) = project_id else {
        return Ok(NO_PROJECT.to_owned());
    };
    let (project_name, milestones) = project_and_milestones(ws, project_id).await?;
    Ok(not_found(php_trim(reference), &project_name, &milestones))
}

const NO_PROJECT: &str = "The issue has no project, so it cannot join a milestone. Pass project_slug in the \
                          same call or set the project first.";

/// The project's name (its id when the door cannot see it) and its milestones in display order.
async fn project_and_milestones(
    ws: &CurrentWorkspace,
    project_id: u64,
) -> laravel::Result<(String, Vec<ProjectMilestone>)> {
    let project_name = ws
        .query::<Project>()
        .filter(Project::id.eq(project_id))
        .value(Project::name)
        .await?
        .unwrap_or_else(|| project_id.to_string());
    let milestones = ws
        .query::<ProjectMilestone>()
        .filter(ProjectMilestone::project_id.eq(project_id))
        .order_by(ProjectMilestone::sort_order)
        .order_by(ProjectMilestone::id)
        .get()
        .await?;
    Ok((project_name, milestones))
}

/// "Milestone '..' not found in project '..'. Available: ..", for a trimmed `reference`.
fn not_found(reference: &str, project_name: &str, milestones: &[ProjectMilestone]) -> String {
    let available: Vec<String> = milestones
        .iter()
        .map(|milestone| format!("{} (id {})", milestone.name, milestone.id))
        .collect();
    let available = if available.is_empty() {
        "none yet — create one with projects-add-milestone".to_owned()
    } else {
        available.join(", ")
    };
    format!("Milestone '{reference}' not found in project '{project_name}'. Available: {available}.")
}

#[derive(Default)]
pub struct TeamLabels {
    pub ids: Vec<u64>,
    pub applied: Vec<String>,
    pub unknown: Vec<String>,
}

/// PHP's `resolveTeamLabels`: the team's labels named in `names` (case-insensitive), and the names
/// that matched none. Unknown labels are reported, never created.
pub async fn team_labels(ws: &CurrentWorkspace, team_id: u64, names: &[&Value]) -> laravel::Result<TeamLabels> {
    let team_labels = ws
        .query::<Label>()
        .filter(Label::team_id.eq(team_id))
        .order_by(Label::id)
        .get()
        .await?;
    // A later label with the same lower-cased name wins, as in PHP's keyed array.
    let by_name: HashMap<String, &Label> = team_labels
        .iter()
        .map(|label| (label.name.to_lowercase(), label))
        .collect();

    // The list has no size limit in PHP: sets keep the deduplication linear.
    let mut labels = TeamLabels::default();
    let (mut applied, mut unknown) = (HashSet::new(), HashSet::new());
    for name in names.iter().map(|name| php_string(name)) {
        let name = php_trim(&name);
        if name.is_empty() {
            continue;
        }
        match by_name.get(&name.to_lowercase()) {
            Some(label) if applied.insert(label.id) => {
                labels.ids.push(label.id);
                labels.applied.push(label.name.clone());
            }
            Some(_) => {}
            None if unknown.insert(name.to_owned()) => labels.unknown.push(name.to_owned()),
            None => {}
        }
    }
    Ok(labels)
}
