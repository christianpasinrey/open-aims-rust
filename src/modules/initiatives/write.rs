//! PHP's `InitiativeWriteController`: `store`, `update`, `attachProject` and `detachProject`, and
//! [`create_initiative`], which the `initiatives-create` tool shares with `store` so the two cannot
//! drift.
//!
//! No granular permission, as in PHP: any member of the workspace (a guest too) may write. PHP has no
//! transaction here and no activity; the port runs each write in one, locking the initiative's row
//! first, because every write reads another row that depends on it (its stamp, its parent, its links).

use std::collections::HashSet;

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, Sometimes};

use crate::core::text::slug;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::initiatives::lookup::initiative_by_slug;
use crate::modules::initiatives::models::{Initiative, InitiativeProject};
use crate::modules::projects::models::Project;
use crate::modules::projects::write::{
    CompletionRule, LooseDate, SlugStyle, completion_stamp, loose_timestamp, unique_slug,
};
use crate::modules::workspaces::models::WorkspaceMember;
use crate::palette;

#[derive(Clone, Debug)]
pub struct NewInitiativeInput {
    pub name: String,
    pub description: Option<String>,
    pub state: Option<String>,
    pub owner_user_id: Option<u64>,
    pub parent_initiative_id: Option<u64>,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub start_date: Option<Date>,
    pub target_date: Option<Date>,
    pub slug: SlugStyle,
}

#[derive(Fill)]
#[fills(Initiative)]
struct NewInitiative {
    name: String,
    slug: String,
    description: Option<String>,
    state: String,
    owner_user_id: Option<u64>,
    parent_initiative_id: Option<u64>,
    color: String,
    icon: Option<String>,
    start_date: Option<Date>,
    target_date: Option<Date>,
    completed_at: Option<Timestamp>,
}

/// Creates an initiative. The caller has checked that `owner_user_id` is a member and that
/// `parent_initiative_id` is an initiative of the workspace (the door refuses what is not).
///
/// `SlugStyle::Web` is the page: `Str::slug(name)` (`initiative` when empty), `-`, six lower-case
/// letters or digits, five probes against the workspace's slugs, then `-YmdHis`; a state of
/// `completed` or `canceled` stamps `completed_at`. `SlugStyle::Mcp` is the tool: `Str::slug(name)`,
/// `-`, `Str::random(6)` (mixed case), no probe, and never a stamp.
pub async fn create_initiative(ws: &CurrentWorkspace, input: NewInitiativeInput) -> laravel::Result<Initiative> {
    let style = input.slug;
    let slug = match style {
        SlugStyle::Web => unique_slug(ws, Initiative::slug, &input.name, "initiative").await?,
        SlugStyle::Mcp => format!("{}-{}", slug(&input.name), laravel::str::random(6)),
    };
    let state = input.state.unwrap_or_else(|| "planned".to_owned());
    let completed_at =
        (style == SlugStyle::Web && matches!(state.as_str(), "completed" | "canceled")).then(|| laravel::now().into());

    ws.create(NewInitiative {
        name: input.name,
        slug,
        description: input.description,
        state,
        owner_user_id: input.owner_user_id,
        parent_initiative_id: input.parent_initiative_id,
        color: input.color.unwrap_or_else(|| palette::ENTITY.to_owned()),
        icon: input.icon,
        start_date: input.start_date,
        target_date: input.target_date,
        completed_at,
    })
    .await
}

/// PHP's `exists:users,id`, here over the members of this workspace (decision D22): another
/// workspace's user, a user who is not a member and a user nobody knows are refused alike.
async fn check_owner(ws: &CurrentWorkspace, owner: Option<i64>) -> laravel::Result<Option<u64>> {
    let Some(raw) = owner else { return Ok(None) };
    let member = match u64::try_from(raw) {
        Ok(id) => ws
            .query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.eq(id))
            .exists()
            .await?
            .then_some(id),
        Err(_) => None,
    };
    member.map(Some).ok_or_else(|| {
        InvalidInput::new()
            .with(
                "owner_user_id",
                laravel::lang::get!("The selected owner user id is invalid."),
            )
            .into()
    })
}

/// PHP stores a parent that is not an initiative of the workspace (or the initiative itself) as
/// `null` without a word: `not_itself` is the initiative being edited.
async fn parent_in_workspace(
    ws: &CurrentWorkspace,
    parent: Option<i64>,
    not_itself: Option<u64>,
) -> laravel::Result<Option<u64>> {
    let Some(id) = parent.and_then(|id| u64::try_from(id).ok()) else {
        return Ok(None);
    };
    if Some(id) == not_itself {
        return Ok(None);
    }
    let found = ws.query::<Initiative>().filter(Initiative::id.eq(id)).exists().await?;
    Ok(found.then_some(id))
}

#[laravel::input]
#[validate(authenticated)]
struct StoreInitiative {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: String,
    #[validate(invalid = "The description field must be a string.")]
    description: Option<String>,
    #[validate(one_of(["planned", "active", "completed", "canceled"]))]
    state: Option<String>,
    owner_user_id: Option<i64>,
    parent_initiative_id: Option<i64>,
    #[validate(max_length(9), invalid = "The color field must be a string.")]
    color: Option<String>,
    #[validate(max_length(64), invalid = "The icon field must be a string.")]
    icon: Option<String>,
    start_date: Option<Date>,
    target_date: Option<Date>,
}

/// `POST /initiatives`.
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    let form: StoreInitiative = request.validate().await?;
    let owner_user_id = check_owner(&ws, form.owner_user_id).await?;
    let parent_initiative_id = parent_in_workspace(&ws, form.parent_initiative_id, None).await?;

    let initiative = create_initiative(
        &ws,
        NewInitiativeInput {
            name: form.name,
            description: form.description,
            state: form.state,
            owner_user_id,
            parent_initiative_id,
            color: form.color,
            icon: form.icon,
            start_date: form.start_date,
            target_date: form.target_date,
            slug: SlugStyle::Web,
        },
    )
    .await?;

    Ok(Redirect::to(format!("/initiatives/{}", initiative.slug)))
}

#[laravel::input]
#[validate(authenticated)]
struct EditInitiative {
    #[validate(required, max_length(200), invalid = "The name field must be a string.")]
    name: Sometimes<String>,
    #[validate(invalid = "The description field must be a string.")]
    description: Sometimes<Option<String>>,
    #[validate(required.message("The selected state is invalid."), one_of(["planned", "active", "completed", "canceled"]))]
    state: Sometimes<String>,
    owner_user_id: Sometimes<Option<i64>>,
    parent_initiative_id: Sometimes<Option<i64>>,
    #[validate(required.message("The color field must be a string."), max_length(9), invalid = "The color field must be a string.")]
    color: Sometimes<String>,
    #[validate(max_length(64), invalid = "The icon field must be a string.")]
    icon: Sometimes<Option<String>>,
    start_date: Sometimes<Option<Date>>,
    target_date: Sometimes<Option<Date>>,
    #[validate(LooseDate)]
    completed_at: Sometimes<Option<String>>,
}

#[derive(Clone, Default, Fill)]
#[fills(Initiative)]
pub(crate) struct InitiativeChanges {
    pub name: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub state: Sometimes<String>,
    pub owner_user_id: Sometimes<Option<u64>>,
    pub parent_initiative_id: Sometimes<Option<u64>>,
    pub color: Sometimes<String>,
    pub icon: Sometimes<Option<String>>,
    pub start_date: Sometimes<Option<Date>>,
    pub target_date: Sometimes<Option<Date>>,
    pub completed_at: Sometimes<Option<Timestamp>>,
}

/// `PATCH /initiatives/{slug}`: the initiative first (404 before any validation), then the rules.
pub async fn update(ws: CurrentWorkspace, Params(slug): Params<String>, request: Request) -> laravel::Result<Redirect> {
    let initiative = initiative_by_slug(&ws, &slug).await?;
    let form: EditInitiative = request.validate().await?;
    let owner = match form.owner_user_id {
        Sometimes::Present(owner) => Sometimes::Present(check_owner(&ws, owner).await?),
        Sometimes::Missing => Sometimes::Missing,
    };
    let completed_at = match &form.completed_at {
        Sometimes::Present(Some(text)) => Sometimes::Present(loose_timestamp(text)),
        Sometimes::Present(None) => Sometimes::Present(None),
        Sometimes::Missing => Sometimes::Missing,
    };

    // The parent is resolved with a plain read in the workspace before the transaction (as the
    // owner), so only a parent of this workspace ever reaches a lock (task 4.1, 3.13 m7).
    let parent = match form.parent_initiative_id {
        Sometimes::Present(parent) => Sometimes::Present(parent_in_workspace(&ws, parent, Some(initiative.id)).await?),
        Sometimes::Missing => Sometimes::Missing,
    };

    save_initiative_edit(
        &ws,
        &initiative,
        InitiativeChanges {
            name: form.name,
            description: form.description,
            state: form.state,
            owner_user_id: owner,
            parent_initiative_id: parent,
            color: form.color,
            icon: form.icon,
            start_date: form.start_date,
            target_date: form.target_date,
            completed_at,
        },
    )
    .await?;

    Ok(Redirect::back())
}

/// Saves an edit whose owner and parent the caller has resolved in the workspace. The stamp rule reads
/// the row as stored now and the parent must still be there: the row (and the parent) are locked first.
pub(crate) async fn save_initiative_edit(
    ws: &CurrentWorkspace,
    initiative: &Initiative,
    changes: InitiativeChanges,
) -> laravel::Result<Initiative> {
    db::transaction(async |_| {
        let mut changes = changes.clone();
        let (locked, parent) = lock_with_parent(ws, initiative, changes.parent_initiative_id).await?;
        changes.parent_initiative_id = parent;
        changes.completed_at = completion_stamp(
            &changes.state,
            &changes.completed_at,
            locked.completed_at,
            CompletionRule::Web,
        );
        ws.update(&locked, changes).await
    })
    .await
}

/// The first statement of an edit: the initiative's row, and when the edit sets a parent (an
/// initiative of this workspace, resolved by the caller with a plain read), both rows in one
/// `FOR UPDATE` in id order (the issue parent pair's rule). Two edits that make A and B each other's
/// parent (a cycle PHP accepts, D43) then queue on the lower id; locking only their own rows, each
/// held it and waited for the other's foreign-key lock (a deadlock, a `500`; final review m6). A
/// parent id that is not an initiative of this workspace never gets here (the caller stores `null`),
/// so no locking read names a row of another workspace or a gap (3.13 m7). Returns the locked row and
/// the parent to store: a parent deleted since the caller read it is `null`, as PHP stores a parent
/// that is not there.
async fn lock_with_parent(
    ws: &CurrentWorkspace,
    initiative: &Initiative,
    parent: Sometimes<Option<u64>>,
) -> laravel::Result<(Initiative, Sometimes<Option<u64>>)> {
    let Sometimes::Present(Some(other)) = parent else {
        return Ok((ws.lock(initiative).await?, parent));
    };
    let rows = ws
        .query::<Initiative>()
        .filter(Initiative::id.is_in(vec![initiative.id, other]))
        .order_by(Initiative::id)
        .lock_for_update()
        .get()
        .await?;
    let kept = rows.iter().any(|row| row.id == other);
    let locked = rows
        .into_iter()
        .find(|row| row.id == initiative.id)
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Initiative not found.")))?;
    Ok((locked, Sometimes::Present(kept.then_some(other))))
}

#[laravel::input]
#[validate(authenticated)]
struct AttachProject {
    #[validate(required)]
    project_id: i64,
}

#[derive(Fill)]
#[fills(InitiativeProject)]
struct NewLink {
    initiative_id: u64,
    project_id: u64,
    sort_order: u32,
}

#[derive(Fill)]
#[fills(InitiativeProject)]
struct MovedLink {
    sort_order: u32,
}

/// `POST /initiatives/{slug}/projects`: the project goes last, `max(sort_order) + 1` among the
/// initiative's visible projects; one already attached is moved there (D42). The initiative is
/// locked first, so two requests cannot take the same place.
pub async fn attach_project(
    ws: CurrentWorkspace,
    Params(slug): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let initiative = initiative_by_slug(&ws, &slug).await?;
    let form: AttachProject = request.validate().await?;

    db::transaction(async |_| {
        let locked = ws.lock(&initiative).await?;
        let project = match u64::try_from(form.project_id) {
            Ok(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
            Err(_) => None,
        }
        .ok_or_else(|| laravel::abort_with(404, laravel::lang::get!("Project not found.")))?;
        link_last(&ws, &locked, &project).await
    })
    .await?;

    Ok(Redirect::back())
}

/// Links `projects` to `initiative`, last and in order, or unlinks them, all or none. The ids of those
/// that changed: one already as asked keeps its place.
pub(crate) async fn change_projects(
    ws: &CurrentWorkspace,
    initiative: &Initiative,
    projects: &[Project],
    link: bool,
) -> laravel::Result<Vec<u64>> {
    db::transaction(async |_| {
        let locked = ws.lock(initiative).await?;
        let linked = ws
            .query::<InitiativeProject>()
            .filter(InitiativeProject::initiative_id.eq(locked.id))
            .pluck(InitiativeProject::project_id)
            .await?;
        let changing: Vec<&Project> = projects
            .iter()
            .filter(|project| linked.contains(&project.id) != link)
            .collect();
        let ids: Vec<u64> = changing.iter().map(|project| project.id).collect();
        if link {
            for project in changing {
                link_last(ws, &locked, project).await?;
            }
        } else {
            ws.pivot(
                InitiativeProject::initiative_id,
                locked.id,
                InitiativeProject::project_id,
            )
            .detach(&ids)
            .await?;
        }
        Ok(ids)
    })
    .await
}

/// Puts `project` last in `initiative`, whose row the caller has locked.
pub(crate) async fn link_last(
    ws: &CurrentWorkspace,
    initiative: &Initiative,
    project: &Project,
) -> laravel::Result<()> {
    let links = ws
        .query::<InitiativeProject>()
        .filter(InitiativeProject::initiative_id.eq(initiative.id))
        .get()
        .await?;
    // PHP's `max` runs over `$initiative->projects()`: the links to live projects of the
    // workspace. A link to a trashed project, or to one of another workspace, does not count.
    let live: HashSet<u64> = if links.is_empty() {
        HashSet::new()
    } else {
        ws.query::<Project>()
            .filter(Project::id.is_in(links.iter().map(|link| link.project_id).collect::<Vec<_>>()))
            .pluck(Project::id)
            .await?
            .into_iter()
            .collect()
    };
    let next = links
        .iter()
        .filter(|link| live.contains(&link.project_id))
        .map(|link| link.sort_order)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or_else(|| {
            laravel::Error::from(InvalidInput::new().with(
                "project_id",
                laravel::lang::get!("The initiative cannot hold another project."),
            ))
        })?;
    match links.iter().find(|link| link.project_id == project.id) {
        Some(link) => {
            ws.update(link, MovedLink { sort_order: next }).await?;
        }
        None => {
            ws.create(NewLink {
                initiative_id: initiative.id,
                project_id: project.id,
                sort_order: next,
            })
            .await?;
        }
    }
    Ok(())
}

/// `DELETE /initiatives/{slug}/projects/{project}`: the link goes, attached or not. PHP's route has no
/// `whereNumber`, so anything but a whole number is a `TypeError` there (a 500); here a 404 (D37).
pub async fn detach_project(
    ws: CurrentWorkspace,
    Params((slug, project)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let Ok(project) = project.parse::<i64>() else {
        return Err(laravel::abort(404));
    };
    let initiative = initiative_by_slug(&ws, &slug).await?;
    // A negative id names no project.
    if let Ok(project) = u64::try_from(project) {
        ws.pivot(
            InitiativeProject::initiative_id,
            initiative.id,
            InitiativeProject::project_id,
        )
        .detach(&[project])
        .await?;
    }
    Ok(Redirect::back())
}
