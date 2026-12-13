//! The entity a graph belongs to (PHP: `ResolvesGraphOwner` and `GraphOwnerDescriber`). Every read
//! goes through the door: another workspace's issue, project or milestone answers like one that
//! does not exist.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use super::models::{OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT};
use crate::core::workspace::{CurrentWorkspace, WorkspaceViolation};
use crate::mcp::validation::php_trim;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::{Project, ProjectMilestone};
use crate::modules::teams::models::{Team, WorkflowState};

/// Ids bound into one owner read.
const CHUNK: usize = 500;

/// A graph owner, as the door loaded it.
#[derive(Debug, Clone)]
pub enum GraphOwner {
    Issue(Box<Issue>),
    Project(Project),
    /// The milestone and its project (locked first, see [`GraphOwner::lock`]).
    Milestone(ProjectMilestone, Box<Project>),
}

/// The owner went away (trashed, or its project trashed) between the tool's lookup and its lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the graph owner is gone")]
pub struct OwnerGone;

impl GraphOwner {
    /// The `owner_type` PHP stores (the class name; see [`super::models::GRAPH_OWNERS`]).
    pub fn owner_type(&self) -> &'static str {
        match self {
            Self::Issue(_) => OWNER_ISSUE,
            Self::Project(_) => OWNER_PROJECT,
            Self::Milestone(..) => OWNER_MILESTONE,
        }
    }

    pub fn owner_id(&self) -> u64 {
        match self {
            Self::Issue(issue) => issue.id,
            Self::Project(project) => project.id,
            Self::Milestone(milestone, _) => milestone.id,
        }
    }

    /// `ws.lock` of the owner row (`FOR UPDATE` by key), as read now. For a milestone its project is
    /// locked FIRST (Task 4.3 fix round 1, review I2/I3): every project write takes the project then
    /// its milestones (`trash_project`), and the project's lock statement has no subquery, so a second
    /// attach waits there before any read view opens (the milestone's scope has a plain subquery on
    /// `projects`, which may open the view before its lock wait ends). A row trashed since it was
    /// resolved (or a milestone whose project was) is [`OwnerGone`], which the tool answers with its
    /// "not found" text; any other error is the failure it is.
    pub async fn lock(&self, ws: &CurrentWorkspace) -> laravel::Result<GraphOwner> {
        let locked = match self {
            Self::Issue(issue) => ws.lock(issue.as_ref()).await.map(|issue| Self::Issue(Box::new(issue))),
            Self::Project(project) => ws.lock(project).await.map(Self::Project),
            Self::Milestone(milestone, project) => match ws.lock(project.as_ref()).await {
                Ok(project) => ws
                    .lock(milestone)
                    .await
                    .map(|milestone| Self::Milestone(milestone, Box::new(project))),
                Err(error) => Err(error),
            },
        };
        locked.map_err(|error| match error.downcast_ref::<WorkspaceViolation>() {
            Some(WorkspaceViolation::OutsideWorkspace) => OwnerGone.into(),
            _ => error,
        })
    }
}

/// `/^([A-Za-z]+)-(\d+)$/` (PCRE's `$` also before a final newline; the owner is trimmed first, so
/// none is left).
static ISSUE_IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z]+)-([0-9]+)\n?$").expect("a valid pattern"));

/// PHP's `resolveOwner`: the owner `owner_type` and `owner` name in the workspace, or the tool's
/// error text (`Ok(Err(text))`).
pub async fn resolve_owner(
    ws: &CurrentWorkspace,
    owner_type: &str,
    owner: &str,
    project_slug: Option<&str>,
) -> laravel::Result<Result<GraphOwner, String>> {
    let owner = php_trim(owner);
    let project_slug = project_slug.map(php_trim).filter(|slug| !slug.is_empty());
    match owner_type {
        "issue" => resolve_issue(ws, owner).await,
        "project" => Ok(ws
            .query::<Project>()
            .filter(Project::slug.eq(owner))
            .first()
            .await?
            .map(GraphOwner::Project)
            .ok_or_else(|| format!("Project '{owner}' not found."))),
        "milestone" => resolve_milestone(ws, owner, project_slug).await,
        other => Ok(Err(format!(
            "Unknown owner_type '{other}'. Use issue, project or milestone."
        ))),
    }
}

async fn resolve_issue(ws: &CurrentWorkspace, identifier: &str) -> laravel::Result<Result<GraphOwner, String>> {
    let Some(parts) = ISSUE_IDENTIFIER.captures(identifier) else {
        return Ok(Err(format!(
            "Invalid issue identifier '{identifier}'. Expected TEAMKEY-N (e.g. \"DER-69\")."
        )));
    };
    let key = parts[1].to_ascii_uppercase();
    let digits = &parts[2];
    let not_found = format!("{key}-{digits} not found.");
    let Some(team) = ws.query::<Team>().filter(Team::key.eq(&key)).first().await? else {
        return Ok(Err(not_found));
    };
    // `(int)` saturates; a number past `u64` names no issue either.
    let Ok(number) = digits.parse::<u64>() else {
        return Ok(Err(not_found));
    };
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;
    Ok(issue.map(|issue| GraphOwner::Issue(Box::new(issue))).ok_or(not_found))
}

async fn resolve_milestone(
    ws: &CurrentWorkspace,
    reference: &str,
    project_slug: Option<&str>,
) -> laravel::Result<Result<GraphOwner, String>> {
    // The door's milestones are those of the workspace's live projects (PHP plucks those ids).
    let mut milestones = ws.query::<ProjectMilestone>();
    if let Some(slug) = project_slug {
        let Some(project) = ws.query::<Project>().filter(Project::slug.eq(slug)).first().await? else {
            return Ok(Err(format!("Project '{slug}' not found.")));
        };
        milestones = milestones.filter(ProjectMilestone::project_id.eq(project.id));
    }
    if !reference.is_empty() && reference.bytes().all(|byte| byte.is_ascii_digit()) {
        let not_found = format!("Milestone {reference} not found.");
        let Ok(id) = reference.parse::<u64>() else {
            return Ok(Err(not_found));
        };
        let milestone = milestones.filter(ProjectMilestone::id.eq(id)).first().await?;
        return with_project(ws, milestone, not_found).await;
    }
    let Some(slug) = project_slug else {
        return Ok(Err(
            "A milestone name needs project_slug. Pass the milestone id otherwise.".to_owned(),
        ));
    };
    // PHP: `LOWER(name) = mb_strtolower($reference)`; the column's collation already ignores case.
    // Two rows are enough to tell one from many.
    let mut matches = milestones
        .filter(ProjectMilestone::name.eq(reference))
        .order_by(ProjectMilestone::id)
        .limit(2)
        .get()
        .await?;
    let not_found = format!("Milestone '{reference}' not found in project '{slug}'.");
    match matches.len() {
        1 => with_project(ws, Some(matches.remove(0)), not_found).await,
        0 => Ok(Err(not_found)),
        _ => Ok(Err(format!(
            "Milestone name '{reference}' is ambiguous in project '{slug}'. Pass its id."
        ))),
    }
}

/// The milestone with its project (the lock takes the project first); a project trashed since the
/// milestone was read is `not_found`, as the milestone would be.
async fn with_project(
    ws: &CurrentWorkspace,
    milestone: Option<ProjectMilestone>,
    not_found: String,
) -> laravel::Result<Result<GraphOwner, String>> {
    let Some(milestone) = milestone else {
        return Ok(Err(not_found));
    };
    let project = ws
        .query::<Project>()
        .filter(Project::id.eq(milestone.project_id))
        .first()
        .await?;
    Ok(project
        .map(|project| GraphOwner::Milestone(milestone, Box::new(project)))
        .ok_or(not_found))
}

/// What [`resolve_owner`] answers for an owner that does not exist, for an owner that went away
/// after it was resolved (`owner` and `project_slug` as the tool received them).
pub fn gone_text(owner_type: &str, owner: &str, project_slug: Option<&str>) -> String {
    let owner = php_trim(owner);
    let project_slug = project_slug.map(php_trim).filter(|slug| !slug.is_empty());
    match owner_type {
        "issue" => match ISSUE_IDENTIFIER.captures(owner) {
            Some(parts) => format!("{}-{} not found.", parts[1].to_ascii_uppercase(), &parts[2]),
            None => format!("{owner} not found."),
        },
        "project" => format!("Project '{owner}' not found."),
        _ if !owner.is_empty() && owner.bytes().all(|byte| byte.is_ascii_digit()) => {
            format!("Milestone {owner} not found.")
        }
        _ => format!(
            "Milestone '{owner}' not found in project '{}'.",
            project_slug.unwrap_or_default()
        ),
    }
}

fn ids_of<'o>(owners: &'o [(String, u64)], owner_type: &'o str) -> Vec<u64> {
    let mut ids: Vec<u64> = owners
        .iter()
        .filter(|(kind, _)| kind == owner_type)
        .map(|(_, id)| *id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// The milestones `ids` of this workspace that are not trashed themselves, their project live or
/// trashed (`filter` narrows them further). PHP's `GraphOwnerDescriber` reads them with
/// `ProjectMilestone::query()->find()`, whose only scope is the milestone's own `SoftDeletes`: a
/// project trashed alone (older rows; PHP's trash trashes the milestones too) still leaves its live
/// milestones found. `query_with_trashed` keeps the workspace scope through the project (D67: never
/// another workspace's milestone) and drops only the trashed-parent rule; the milestone's own trash is
/// filtered back.
async fn live_milestones(
    ws: &CurrentWorkspace,
    ids: &[u64],
    filter: Option<laravel::db::Condition>,
) -> laravel::Result<Vec<ProjectMilestone>> {
    let mut condition = ProjectMilestone::id.is_in(ids.to_vec()) & ProjectMilestone::deleted_at.is_null();
    if let Some(filter) = filter {
        condition &= filter;
    }
    ws.query_with_trashed::<ProjectMilestone>()
        .filter(condition)
        .get()
        .await
}

/// PHP's `GraphOwnerDescriber::describe` for many owners at once: per owner type one read per 500
/// owners, and one for their teams or projects. An owner that is trashed, of another workspace or of
/// an unknown type is absent from the map and renders `null`, as in PHP (D67: PHP also describes a
/// milestone of another workspace, which the door never does). A live milestone of a trashed project
/// is described, as PHP's describer finds it (the milestone's own `SoftDeletes` only), with the
/// project's slug `""` (final parity review I1; PHP's own project trash trashes the milestones too,
/// so only older rows hold this state).
pub async fn describe_owners(
    ws: &CurrentWorkspace,
    owners: &[(String, u64)],
) -> laravel::Result<HashMap<(String, u64), Value>> {
    let mut described = HashMap::new();
    for chunk in ids_of(owners, OWNER_ISSUE).chunks(CHUNK) {
        let issues = ws
            .query::<Issue>()
            .filter(Issue::id.is_in(chunk.to_vec()))
            .get()
            .await?;
        let team_ids: Vec<u64> = issues.iter().map(|issue| issue.team_id).collect();
        let keys: HashMap<u64, String> = ws
            .query::<Team>()
            .filter(Team::id.is_in(team_ids))
            .get()
            .await?
            .into_iter()
            .map(|team| (team.id, team.key))
            .collect();
        for issue in issues {
            let key = keys.get(&issue.team_id).map_or("?", String::as_str);
            let identifier = format!("{key}-{}", issue.number);
            described.insert(
                (OWNER_ISSUE.to_owned(), issue.id),
                json!({ "type": "issue", "identifier": identifier, "name": issue.title, "url": format!("/issues/{identifier}") }),
            );
        }
    }
    for chunk in ids_of(owners, OWNER_PROJECT).chunks(CHUNK) {
        for project in ws
            .query::<Project>()
            .filter(Project::id.is_in(chunk.to_vec()))
            .get()
            .await?
        {
            described.insert(
                (OWNER_PROJECT.to_owned(), project.id),
                json!({
                    "type": "project",
                    "identifier": project.slug,
                    "name": project.name,
                    "url": format!("/projects/{}", project.slug),
                }),
            );
        }
    }
    for chunk in ids_of(owners, OWNER_MILESTONE).chunks(CHUNK) {
        let milestones = live_milestones(ws, chunk, None).await?;
        let project_ids: Vec<u64> = milestones.iter().map(|milestone| milestone.project_id).collect();
        let slugs: HashMap<u64, String> = ws
            .query::<Project>()
            .filter(Project::id.is_in(project_ids))
            .get()
            .await?
            .into_iter()
            .map(|project| (project.id, project.slug))
            .collect();
        for milestone in milestones {
            let slug = slugs.get(&milestone.project_id).cloned().unwrap_or_default();
            described.insert(
                (OWNER_MILESTONE.to_owned(), milestone.id),
                json!({
                    "type": "milestone",
                    "identifier": milestone.id.to_string(),
                    "name": milestone.name,
                    "project_slug": slug,
                    "url": format!("/projects/{slug}/milestones/{}", milestone.id),
                }),
            );
        }
    }
    Ok(described)
}

/// PHP's `GraphOwnerDescriber::isOpen` for many owners: an issue not archived whose state is not
/// `completed` or `canceled`; a project whose state is not `completed` or `canceled`; a milestone
/// without `completed_at`, its project trashed or not (as [`describe_owners`]). Owners the door does
/// not show are not open.
pub async fn open_owners(ws: &CurrentWorkspace, owners: &[(String, u64)]) -> laravel::Result<HashSet<(String, u64)>> {
    const CLOSED: [&str; 2] = ["completed", "canceled"];
    let mut open = HashSet::new();
    for chunk in ids_of(owners, OWNER_ISSUE).chunks(CHUNK) {
        let issues = ws
            .query::<Issue>()
            .filter(Issue::id.is_in(chunk.to_vec()) & Issue::archived_at.is_null())
            .get()
            .await?;
        let state_ids: Vec<u64> = issues.iter().map(|issue| issue.workflow_state_id).collect();
        let kinds: HashMap<u64, String> = ws
            .query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(state_ids))
            .get()
            .await?
            .into_iter()
            .map(|state| (state.id, state.kind))
            .collect();
        for issue in issues {
            if !kinds
                .get(&issue.workflow_state_id)
                .is_some_and(|kind| CLOSED.contains(&kind.as_str()))
            {
                open.insert((OWNER_ISSUE.to_owned(), issue.id));
            }
        }
    }
    for chunk in ids_of(owners, OWNER_PROJECT).chunks(CHUNK) {
        for project in ws
            .query::<Project>()
            .filter(Project::id.is_in(chunk.to_vec()))
            .get()
            .await?
        {
            if !CLOSED.contains(&project.state.as_str()) {
                open.insert((OWNER_PROJECT.to_owned(), project.id));
            }
        }
    }
    for chunk in ids_of(owners, OWNER_MILESTONE).chunks(CHUNK) {
        let milestones = live_milestones(ws, chunk, Some(ProjectMilestone::completed_at.is_null())).await?;
        for milestone in milestones {
            open.insert((OWNER_MILESTONE.to_owned(), milestone.id));
        }
    }
    Ok(open)
}
