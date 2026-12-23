//! PHP's `ProjectWriteController::store` and `update`, and the two functions the MCP tools
//! (`projects-create`, `projects-update`) share with them, so the web and the tools cannot drift:
//! [`create_project`] and [`save_project_edit`].
//!
//! No granular permission, as in PHP: any member of the workspace (a guest too) may write. Each
//! write, its team links and its activity run in one transaction (decision D32), and `slug`,
//! `workspace_id` and `creator_user_id` are never in an edit.

use std::collections::HashSet;

use laravel::db;
use laravel::model::{Column, Fill};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::{self, Date};
use laravel::validation::{Field, InputValue, InvalidInput, RuleError, Sometimes, ValidationRule};

use crate::core::text::slug;
use crate::core::workspace::{CurrentWorkspace, WorkspaceOwned};
use crate::mcp::validation::wall_clock_timestamp;
use crate::modules::projects::activity;
use crate::modules::projects::lookup::{lock_project, project_by_slug};
use crate::modules::projects::models::{Project, ProjectTeam};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::models::WorkspaceMember;
use crate::palette;

/// How a new project's slug is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlugStyle {
    /// The web: `Str::slug(name)` (`project` when empty), `-`, six lower-case letters or digits;
    /// five probes against the workspace's slugs (trashed projects included), then `-YmdHis`.
    Web,
    /// `projects-create`: `Str::slug(name)`, `-`, `Str::random(6)` (mixed case), no probe: a clash
    /// with the unique index is an error, as in PHP (decision D35). A creation through this style
    /// is also PHP's tool: it never stamps `completed_at`, whatever the state.
    Mcp,
}

#[derive(Clone, Debug)]
pub struct NewProjectInput {
    pub name: String,
    pub description: Option<String>,
    pub team_ids: Vec<u64>,
    pub lead_user_id: Option<u64>,
    pub state: Option<String>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub start_date: Option<Date>,
    pub target_date: Option<Date>,
    pub slug: SlugStyle,
}

/// What an edit writes to `completed_at` under `rule`, given the requested `state` and
/// `completed_at` and the stamp `stored` on the locked row (`Missing`: leave it). One rule for the
/// project page, `projects-update` and the initiative page (`PATCH /initiatives/{slug}` follows
/// [`CompletionRule::Web`], review 3.7 M8).
pub(crate) fn completion_stamp(
    state: &Sometimes<String>,
    requested: &Sometimes<Option<Timestamp>>,
    stored: Option<Timestamp>,
    rule: CompletionRule,
) -> Sometimes<Option<Timestamp>> {
    match (state, requested, rule) {
        (_, Sometimes::Present(at), _) => Sometimes::Present(*at),
        (Sometimes::Present(state), Sometimes::Missing, CompletionRule::Web) => {
            if matches!(state.as_str(), "completed" | "canceled") {
                if stored.is_none() {
                    Sometimes::Present(Some(laravel::now().into()))
                } else {
                    Sometimes::Missing
                }
            } else {
                Sometimes::Present(None)
            }
        }
        (Sometimes::Present(state), Sometimes::Missing, CompletionRule::Mcp) => {
            if state == "completed" {
                Sometimes::Present(Some(laravel::now().into()))
            } else if stored.is_some() {
                Sometimes::Present(None)
            } else {
                Sometimes::Missing
            }
        }
        _ => Sometimes::Missing,
    }
}

#[derive(Fill)]
#[fills(Project)]
struct NewProject {
    name: String,
    slug: String,
    description: Option<String>,
    state: String,
    lead_user_id: Option<u64>,
    creator_user_id: Option<u64>,
    start_date: Option<Date>,
    target_date: Option<Date>,
    color: String,
    icon: Option<String>,
    completed_at: Option<Timestamp>,
}

/// Creates a project (slug, row, team links, `created` activity) inside the caller's transaction.
/// The caller has checked that `lead_user_id` is a member and that `team_ids` are the workspace's
/// (the door refuses what is not); the creator is the door's user.
///
/// The team links go through `ws.pivot(..).attach_new` (task 3.11): `attach`'s locking read of a
/// brand-new project id took a gap lock that concurrent creates shared, and they deadlocked
/// (framework-notes, Task 3.1, I1). Still run the caller's transaction with
/// `db::transaction_with_attempts` when it is the outermost one, as a backstop.
pub async fn create_project(ws: &CurrentWorkspace, input: NewProjectInput) -> laravel::Result<Project> {
    let style = input.slug;
    let slug = match style {
        SlugStyle::Web => unique_slug(ws, Project::slug, &input.name, "project").await?,
        SlugStyle::Mcp => format!("{}-{}", slug(&input.name), laravel::str::random(6)),
    };
    let state = input.state.unwrap_or_else(|| "backlog".to_owned());
    let completed_at =
        (style == SlugStyle::Web && matches!(state.as_str(), "completed" | "canceled")).then(|| laravel::now().into());
    let creator = ws.user_id();

    let project = ws
        .create(NewProject {
            name: input.name,
            slug,
            description: input.description,
            state,
            lead_user_id: input.lead_user_id,
            creator_user_id: Some(creator),
            start_date: input.start_date,
            target_date: input.target_date,
            color: input.color.unwrap_or_else(|| palette::ENTITY.to_owned()),
            icon: input.icon,
            completed_at,
        })
        .await?;

    if !input.team_ids.is_empty() {
        ws.pivot(ProjectTeam::project_id, project.id, ProjectTeam::team_id)
            .attach_new(&input.team_ids)
            .await?;
    }
    activity::created(ws, &project, Some(creator)).await?;
    Ok(project)
}

/// PHP's `uniqueSlug` of projects and initiatives: `Str::slug(name)` (or `fallback` when that is
/// empty), `-` and six random lower-case characters, probed up to five times against `column`, then
/// the base with the current time.
pub(crate) async fn unique_slug<M: WorkspaceOwned>(
    ws: &CurrentWorkspace,
    column: Column<M, String>,
    name: &str,
    fallback: &str,
) -> laravel::Result<String> {
    let mut base = slug(name);
    if base.is_empty() {
        base = fallback.to_owned();
    }
    for _ in 0..5 {
        let candidate = format!("{base}-{}", laravel::str::random(6).to_lowercase());
        // A trashed row still holds its slug in the unique index, so it counts (initiatives have no
        // soft deletes: for them this is `ws.query`).
        let taken = ws
            .query_with_trashed::<M>()
            .filter(column.eq(&candidate))
            .exists()
            .await?;
        if !taken {
            return Ok(candidate);
        }
    }
    Ok(format!("{base}-{}", laravel::now().strftime("%Y%m%d%H%M%S")))
}

#[laravel::input]
#[validate(authenticated)]
struct StoreProject {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: String,
    #[validate(invalid = "The description field must be a string.")]
    description: Option<String>,
    // At most 100, as `projects-create` (deviation: PHP has no cap; security review I1).
    #[validate(max_items(100), each(max_length(16)))]
    team_keys: Option<Vec<String>>,
    lead_user_id: Option<u64>,
    #[validate(one_of(["backlog", "planned", "started", "paused", "completed", "canceled"]))]
    state: Option<String>,
    #[validate(max_length(9), invalid = "The color field must be a string.")]
    color: Option<String>,
    #[validate(max_length(64), invalid = "The icon field must be a string.")]
    icon: Option<String>,
    start_date: Option<Date>,
    target_date: Option<Date>,
}

/// `POST /projects`.
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    let form: StoreProject = request.validate().await?;
    check_lead(&ws, form.lead_user_id).await?;
    let team_ids = team_ids_of(&ws, form.team_keys.unwrap_or_default()).await?;

    let input = NewProjectInput {
        name: form.name,
        description: form.description,
        team_ids,
        lead_user_id: form.lead_user_id,
        state: form.state,
        color: form.color,
        icon: form.icon,
        start_date: form.start_date,
        target_date: form.target_date,
        slug: SlugStyle::Web,
    };
    // Outermost, and safe to run again: the input is cloned on each attempt.
    let project = db::transaction_with_attempts(3, async |_| create_project(&ws, input.clone()).await).await?;

    Ok(Redirect::to(format!("/projects/{}", project.slug)))
}

/// PHP: `strtoupper`, unique, then the workspace's teams with those keys, in id order; a key that
/// names no team of this workspace is dropped without a word. The one reading of `team_keys` for
/// `POST /projects` and `projects-create`: each caps the list at 100 in its own rules, and the
/// de-duplication is linear (a set, first-seen order), whatever the input.
pub(crate) async fn team_ids_of(
    ws: &CurrentWorkspace,
    keys: impl IntoIterator<Item = String>,
) -> laravel::Result<Vec<u64>> {
    let mut seen = HashSet::new();
    let upper: Vec<String> = keys
        .into_iter()
        .map(|key| key.to_ascii_uppercase())
        .filter(|key| seen.insert(key.clone()))
        .collect();
    if upper.is_empty() {
        return Ok(Vec::new());
    }
    ws.query::<Team>()
        .filter(Team::key.is_in(upper))
        .order_by(Team::id)
        .pluck(Team::id)
        .await
}

/// PHP's `exists:users,id`, here over the members of this workspace (decision D22): another
/// workspace's user, a user who is not a member and a user nobody knows are refused alike.
async fn check_lead(ws: &CurrentWorkspace, lead: Option<u64>) -> laravel::Result<()> {
    let Some(id) = lead else { return Ok(()) };
    let member = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(id))
        .exists()
        .await?;
    if member {
        Ok(())
    } else {
        Err(InvalidInput::new()
            .with(
                "lead_user_id",
                laravel::lang::get!("The selected lead user id is invalid."),
            )
            .into())
    }
}

/// PHP's `date` rule on `completed_at`: a timestamp, or the date and time PHP's `strtotime` reads in
/// the common shapes (`Y-m-d`, `Y-m-d H:i:s`). The port narrows the rest (decision recorded in
/// framework-notes). What is stored is what PHP's datetime cast stores (D78, Task 4.2): the wall
/// clock written, the offset dropped (`2026-03-01T10:00:00+05:00` is 10:00), through the MCP rule's
/// one conversion, `wall_clock_timestamp` (it reads `+HH`, `+HHMM` and `+HH:MM`); a shape that
/// conversion does not read keeps its instant. An RFC 9557 annotation (`…+05:00[Asia/Karachi]`) is not
/// a date to `strtotime`, so it is refused (Task 4.3, review 4.2 m4).
pub(crate) fn loose_timestamp(text: &str) -> Option<Timestamp> {
    let text = text.trim();
    if text.contains('[') {
        return None;
    }
    let at_utc = |time: civil::DateTime| time.in_tz("UTC").ok().map(|zoned| zoned.timestamp());
    let at = if let Ok(at) = text.parse::<Timestamp>() {
        Some(at)
    } else if let Ok(time) = text.parse::<civil::DateTime>() {
        at_utc(time)
    } else {
        text.parse::<Date>().ok().and_then(|day| at_utc(day.at(0, 0, 0, 0)))
    };
    at.map(|at| wall_clock_timestamp(text).unwrap_or(at))
}

pub(crate) struct LooseDate;

impl ValidationRule for LooseDate {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(InputValue::as_str) {
            Some(text) if loose_timestamp(text).is_some() => Ok(()),
            _ => Err(field.reject("The :attribute field must be a valid date.")),
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
struct EditProject {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: Sometimes<String>,
    #[validate(invalid = "The description field must be a string.")]
    description: Sometimes<Option<String>>,
    lead_user_id: Sometimes<Option<u64>>,
    #[validate(required.message("The selected state is invalid."), one_of(["backlog", "planned", "started", "paused", "completed", "canceled"]))]
    state: Sometimes<String>,
    #[validate(min_value(0).message("The selected priority is invalid."), max_value(4).message("The selected priority is invalid."))]
    priority: Sometimes<i64>,
    #[validate(required.message("The color field must be a string."), max_length(9), invalid = "The color field must be a string.")]
    color: Sometimes<String>,
    #[validate(max_length(64), invalid = "The icon field must be a string.")]
    icon: Sometimes<Option<String>>,
    start_date: Sometimes<Option<Date>>,
    target_date: Sometimes<Option<Date>>,
    #[validate(LooseDate)]
    completed_at: Sometimes<Option<String>>,
}

/// What an edit may set: PHP's validated keys of `update`, and what the tools set through the same
/// function. Everything else (`slug`, `workspace_id`, `creator_user_id`, `sort_order`) is never in it.
#[derive(Clone, Default)]
pub struct ProjectEdit {
    pub name: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub state: Sometimes<String>,
    pub priority: Sometimes<u8>,
    pub lead_user_id: Sometimes<Option<u64>>,
    pub color: Sometimes<String>,
    pub icon: Sometimes<Option<String>>,
    pub start_date: Sometimes<Option<Date>>,
    pub target_date: Sometimes<Option<Date>>,
    pub completed_at: Sometimes<Option<Timestamp>>,
}

/// Which side's `completed_at` rule an edit follows (decision D34).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionRule {
    /// The page: a new state of `completed` or `canceled` stamps now when there is no stamp yet, any
    /// other state clears it, and a `completed_at` in the request wins over both.
    Web,
    /// `projects-update`: the state `completed` always stamps now; any other state clears an
    /// existing stamp (and touches nothing when there is none).
    Mcp,
}

#[derive(Fill)]
#[fills(Project)]
struct ProjectChanges {
    name: Sometimes<String>,
    description: Sometimes<Option<String>>,
    state: Sometimes<String>,
    priority: Sometimes<u8>,
    lead_user_id: Sometimes<Option<u64>>,
    color: Sometimes<String>,
    icon: Sometimes<Option<String>>,
    start_date: Sometimes<Option<Date>>,
    target_date: Sometimes<Option<Date>>,
    completed_at: Sometimes<Option<Timestamp>>,
}

/// Applies an edit to `project`, with its history, in one transaction: the project is locked
/// first, `rule` decides `completed_at` from the row as stored now, the row is saved and `record`
/// diffs it against what it was. Returns the project as saved and PHP's `updated_fields` for the
/// MCP answer: the keys of the change, in the order `projects-update` builds them (`name`,
/// `description`, `color`, `icon`, `start_date`, `target_date`, `state`, `completed_at`,
/// `lead_user_id`, then `priority`, which only the page sets).
pub async fn save_project_edit(
    ws: &CurrentWorkspace,
    project: &Project,
    edit: ProjectEdit,
    rule: CompletionRule,
) -> laravel::Result<(Project, Vec<&'static str>)> {
    let actor = ws.user_id();
    db::transaction(async |_| {
        // `404 Project not found.` (the tool: "Project '..' not found.") for one trashed meanwhile.
        let locked = lock_project(ws, project).await?;
        let before = activity::snapshot(&locked);
        let edit = edit.clone();

        let completed_at = completion_stamp(&edit.state, &edit.completed_at, locked.completed_at, rule);

        let mut fields: Vec<&'static str> = Vec::new();
        let mut note = |present: bool, name: &'static str| {
            if present {
                fields.push(name);
            }
        };
        note(matches!(edit.name, Sometimes::Present(_)), "name");
        note(matches!(edit.description, Sometimes::Present(_)), "description");
        note(matches!(edit.color, Sometimes::Present(_)), "color");
        note(matches!(edit.icon, Sometimes::Present(_)), "icon");
        note(matches!(edit.start_date, Sometimes::Present(_)), "start_date");
        note(matches!(edit.target_date, Sometimes::Present(_)), "target_date");
        note(matches!(edit.state, Sometimes::Present(_)), "state");
        note(matches!(completed_at, Sometimes::Present(_)), "completed_at");
        note(matches!(edit.lead_user_id, Sometimes::Present(_)), "lead_user_id");
        note(matches!(edit.priority, Sometimes::Present(_)), "priority");

        let updated = ws
            .update(
                &locked,
                ProjectChanges {
                    name: edit.name,
                    description: edit.description,
                    state: edit.state,
                    priority: edit.priority,
                    lead_user_id: edit.lead_user_id,
                    color: edit.color,
                    icon: edit.icon,
                    start_date: edit.start_date,
                    target_date: edit.target_date,
                    completed_at,
                },
            )
            .await?;
        activity::record(ws, &updated, &before, Some(actor)).await?;
        Ok((updated, fields))
    })
    .await
}

/// `PATCH /projects/{slug}`: the project first (404 before any validation), then the rules.
pub async fn update(ws: CurrentWorkspace, Params(slug): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let project = project_by_slug(&ws, &slug).await?;
    let form: EditProject = request.validate().await?;
    if let Sometimes::Present(lead) = form.lead_user_id {
        check_lead(&ws, lead).await?;
    }

    let completed_at = match form.completed_at {
        Sometimes::Present(Some(text)) => Sometimes::Present(loose_timestamp(&text)),
        Sometimes::Present(None) => Sometimes::Present(None),
        Sometimes::Missing => Sometimes::Missing,
    };
    let edit = ProjectEdit {
        name: form.name,
        description: form.description,
        state: form.state,
        priority: match form.priority {
            Sometimes::Present(priority) => Sometimes::Present(u8::try_from(priority).unwrap_or(0)),
            Sometimes::Missing => Sometimes::Missing,
        },
        lead_user_id: form.lead_user_id,
        color: form.color,
        icon: form.icon,
        start_date: form.start_date,
        target_date: form.target_date,
        completed_at,
    };
    save_project_edit(&ws, &project, edit, CompletionRule::Web).await?;

    Ok(Redirect::back())
}

#[cfg(test)]
mod tests {
    use super::loose_timestamp;

    #[test]
    fn reads_the_date_shapes_php_does() {
        assert_eq!(
            loose_timestamp("2026-03-05").unwrap().to_string(),
            "2026-03-05T00:00:00Z"
        );
        assert_eq!(
            loose_timestamp("2026-03-06 07:08:09").unwrap().to_string(),
            "2026-03-06T07:08:09Z"
        );
        assert_eq!(
            loose_timestamp("2026-03-06T07:08:09Z").unwrap().to_string(),
            "2026-03-06T07:08:09Z"
        );
        assert!(loose_timestamp("someday").is_none());
    }
}
