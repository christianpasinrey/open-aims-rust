//! PHP's `OnboardingController`, `WorkspaceWriteController`, `WorkspaceSettingsController` and
//! `WorkspaceMembersPageController`.

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{
    Field, InputValue, RuleError, Sometimes, ValidRequest, ValidatesRequest, ValidationRule, invalid,
};
use serde_json::{Map, Value, json};

use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::core::workspace::{CurrentWorkspace, SESSION_KEY, memberships_of};
use crate::http::handlers::auth::intended_or;
use crate::http::middleware::workspace_color;
use crate::models::{User, php_date};
use crate::modules::issues::handlers as issues;
use crate::modules::teams::provisioner::{DEFAULT_STATES, DefaultState, NewTeam, create_team_with};
use crate::modules::workspaces::models::{Workspace, WorkspaceMember};

/// `WorkspaceProvisioner::DEFAULT_JOIN_POLICY`.
const DEFAULT_JOIN_POLICY: &str = "request";
/// The workspaces module's `max_workspaces_per_user`.
const MAX_OWNED_WORKSPACES: usize = 10;
const NOT_FOUND: &str = "Workspace not found.";

/// The JSON body as sent. The framework reads a number into an `Option<String>` as its text, where
/// PHP's `string` rule refuses it, so those fields are checked on the raw value.
fn raw_body(request: &Request) -> Value {
    request.json::<Value>().unwrap_or(Value::Null)
}

pub async fn onboarding() -> Page {
    inertia::render("workspace/Onboarding", props! {})
}

#[laravel::input]
pub struct NewWorkspace {
    #[validate(required, max_length(60), invalid = "The name field must be a string.")]
    name: String,
    #[validate(required.message("The selected join policy is invalid."), one_of("open", "request", "private"))]
    join_policy: Sometimes<String>,
    #[validate(max_length(80), invalid = "The team name field must be a string.")]
    team_name: Sometimes<Option<String>>,
    #[validate(max_length(8), invalid = "The team key field must be a string.")]
    team_key: Sometimes<Option<String>>,
}

impl ValidatesRequest for NewWorkspace {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        if !request.authenticated().await? {
            return Ok(false);
        }
        let body = raw_body(request);
        if body["team_name"].is_number() {
            invalid!(team_name => "The team name field must be a string.");
        }
        if body["team_key"].is_number() {
            invalid!(team_key => "The team key field must be a string.");
        }
        Ok(true)
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    request: ValidRequest<NewWorkspace>,
) -> laravel::Result<Response> {
    let (form, request) = request.into_parts();

    let owned = memberships_of(user.id)
        .await?
        .iter()
        .filter(|membership| membership.workspace.owner_user_id == user.id)
        .count();
    if owned >= MAX_OWNED_WORKSPACES {
        invalid!(name => format!("You already own the maximum of {MAX_OWNED_WORKSPACES} workspaces."));
    }

    let name = form.name.trim();
    let name = if name.is_empty() { "Workspace" } else { name };
    let policy = match &form.join_policy {
        Sometimes::Present(policy) => policy.as_str(),
        Sometimes::Missing => DEFAULT_JOIN_POLICY,
    };
    let team_name = match &form.team_name {
        Sometimes::Present(Some(team_name)) if !team_name.trim().is_empty() => team_name.trim().to_owned(),
        _ => name.to_owned(),
    };
    let team_key = match &form.team_key {
        Sometimes::Present(team_key) => team_key.clone().filter(|key| !key.is_empty()),
        Sometimes::Missing => None,
    };

    let team = NewTeam {
        name: team_name,
        key: team_key,
        color: None,
        icon: None,
    };
    let ws = create_with_first_team(user.id, name, policy, team, &DEFAULT_STATES).await?;

    request.session()?.put(SESSION_KEY, ws.workspace().id);

    Ok(Redirect::route(issues::index, ()).into_response())
}

/// PHP's `WorkspaceProvisioner::create`: the workspace, its owner membership and its first team with
/// the default workflow states, in one transaction, so a failure in any step leaves nothing behind.
/// `states` is a seam for the rollback test; the route passes `DEFAULT_STATES`.
pub async fn create_with_first_team(
    owner_user_id: u64,
    name: &str,
    join_policy: &str,
    team: NewTeam,
    states: &[DefaultState],
) -> laravel::Result<CurrentWorkspace> {
    // Run again after a deadlock, as every root of team creation (task 3.11, review I1): the whole
    // onboarding rolls back and starts again from the same input (a new workspace row and slug); the
    // session is written by the caller after the commit.
    retrying_deadlocks(|| {
        let team = team.clone();
        async move {
            db::transaction(async |transaction| {
                outermost(transaction.level())?;
                let ws = CurrentWorkspace::create_workspace(owner_user_id, name, join_policy).await?;
                create_team_with(&ws, team.clone(), states).await?;
                Ok(ws)
            })
            .await
        }
    })
    .await
}

#[laravel::input]
struct SwitchInput {
    workspace: Option<String>,
}

pub async fn switch(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let from_query = request
        .query::<SwitchQuery>()
        .await?
        .workspace
        .filter(|slug| !slug.is_empty());
    let slug = match from_query {
        Some(slug) => Some(slug),
        None => request.parse::<SwitchInput>()?.workspace,
    };
    let Some(slug) = slug.filter(|slug| !slug.is_empty()) else {
        return Err(laravel::abort_with(404, "Missing workspace slug."));
    };
    let Some(ws) = CurrentWorkspace::for_member_by_slug(&slug, user.id).await? else {
        return Err(laravel::abort_with(404, NOT_FOUND));
    };

    request.session()?.put(SESSION_KEY, ws.workspace().id);

    Ok(intended_or(&request, || Redirect::route(issues::index, ())).into_response())
}

#[laravel::query]
pub struct SwitchQuery {
    workspace: Option<String>,
}

const BOOLEAN: &str = "The telegram enabled field must be true or false.";

/// Laravel's `boolean` rule: `true`, `false`, `1`, `0`, `"1"` or `"0"`. The framework's own `bool`
/// also takes `"yes"`, `"on"` and `"true"`, which PHP refuses.
struct PhpBoolean;

impl ValidationRule for PhpBoolean {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let accepted = match field.value {
            Some(InputValue::Bool(_)) => true,
            Some(InputValue::Number(number)) => matches!(number.as_i64(), Some(0 | 1)),
            Some(InputValue::String(text)) => matches!(text.as_str(), "0" | "1"),
            _ => false,
        };
        if accepted { Ok(()) } else { Err(field.reject(BOOLEAN)) }
    }
}

#[laravel::input]
pub struct EditWorkspace {
    #[validate(required, max_length(60), invalid = "The name field must be a string.")]
    name: Sometimes<String>,
    #[validate(
        max_length(9),
        regex(r"\A#?[0-9A-Fa-f]{3,8}\z"),
        invalid = "The color field must be a string."
    )]
    color: Sometimes<Option<String>>,
    #[validate(
        required.message("The telegram enabled field must be true or false."),
        PhpBoolean,
        invalid = "The telegram enabled field must be true or false.",
    )]
    telegram_enabled: Sometimes<bool>,
    #[validate(max_length(64), invalid = "The telegram chat id field must be a string.")]
    telegram_chat_id: Sometimes<Option<String>>,
}

/// Who may edit is checked before the input is, as PHP's controller does: an unknown slug or a
/// workspace the user is not in is a `404`, a member who is not owner or admin a `403`.
impl ValidatesRequest for EditWorkspace {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        editable_workspace(request).await?;
        let body = raw_body(request);
        if body["color"].is_number() {
            invalid!(color => "The color field must be a string.");
        }
        if body["telegram_chat_id"].is_number() {
            invalid!(telegram_chat_id => "The telegram chat id field must be a string.");
        }
        Ok(true)
    }
}

async fn editable_workspace(request: &Request) -> laravel::Result<CurrentWorkspace> {
    let user: Option<User> = request.user().await?;
    let slug = request.route("slug").unwrap_or_default();
    let ws = match user {
        Some(user) => CurrentWorkspace::for_member_by_slug(slug, user.id).await?,
        None => None,
    };
    let Some(ws) = ws else {
        return Err(laravel::abort_with(404, NOT_FOUND));
    };
    if !matches!(ws.role(), "owner" | "admin") {
        return Err(laravel::abort_with(
            403,
            "Only owners or admins can edit the workspace.",
        ));
    }
    Ok(ws)
}

pub async fn update(request: ValidRequest<EditWorkspace>) -> laravel::Result<Response> {
    let (edit, request) = request.into_parts();
    let ws = editable_workspace(&request).await?;

    ws.update_workspace_with(move |locked| edit.apply(locked)).await?;

    Ok(Redirect::back().into_response())
}

#[derive(Fill)]
#[fills(Workspace)]
struct WorkspaceEdit {
    name: String,
    settings: Option<Value>,
}

impl EditWorkspace {
    /// The workspace as PHP's `update` leaves it: only the keys the request sent change, and the
    /// rest of `settings` stays.
    fn apply(self, locked: &Workspace) -> WorkspaceEdit {
        let name = match self.name {
            Sometimes::Present(name) => name,
            Sometimes::Missing => locked.name.clone(),
        };
        let mut settings = match &locked.settings {
            Some(Value::Object(settings)) => settings.clone(),
            _ => Map::new(),
        };
        let mut touched = false;

        if let Sometimes::Present(color) = self.color {
            touched = true;
            match color.filter(|color| !color.is_empty()) {
                Some(color) if color.starts_with('#') => settings.insert("color".to_owned(), json!(color)),
                Some(color) => settings.insert("color".to_owned(), json!(format!("#{color}"))),
                None => settings.remove("color"),
            };
        }

        let telegram_touched = !matches!(
            (&self.telegram_enabled, &self.telegram_chat_id),
            (Sometimes::Missing, Sometimes::Missing)
        );
        if telegram_touched {
            touched = true;
            let mut telegram = match settings.get("telegram") {
                Some(Value::Object(telegram)) => telegram.clone(),
                _ => Map::new(),
            };
            if let Sometimes::Present(enabled) = self.telegram_enabled {
                telegram.insert("enabled".to_owned(), json!(enabled));
            }
            if let Sometimes::Present(chat_id) = self.telegram_chat_id {
                let chat_id = chat_id.filter(|chat_id| !chat_id.is_empty());
                telegram.insert("chat_id".to_owned(), json!(chat_id));
            }
            settings.insert("telegram".to_owned(), Value::Object(telegram));
        }

        let settings = match (touched, settings.is_empty()) {
            (false, _) => locked.settings.clone(),
            // PHP stores an emptied `settings` array as `[]`.
            (true, true) => Some(json!([])),
            (true, false) => Some(Value::Object(settings)),
        };
        WorkspaceEdit { name, settings }
    }
}

pub async fn settings(door: Result<CurrentWorkspace, laravel::Error>) -> laravel::Result<Page> {
    let Some(ws) = open(door)? else {
        return Ok(inertia::render("workspace/Settings", props! { ws => Value::Null }));
    };
    let workspace = ws.workspace();
    let telegram = workspace
        .settings
        .as_ref()
        .and_then(|settings| settings.get("telegram"));

    Ok(inertia::render(
        "workspace/Settings",
        props! {
            ws => json!({
                "id": workspace.id,
                "name": workspace.name,
                "slug": workspace.slug,
                "logo_url": workspace.logo_url,
                "color": workspace_color(workspace),
                "telegram": {
                    "enabled": telegram.and_then(|telegram| telegram.get("enabled")).is_some_and(php_truthy),
                    "chat_id": telegram.and_then(|telegram| telegram.get("chat_id")).cloned().unwrap_or(Value::Null),
                },
                "current_role": ws.role(),
            }),
        },
    ))
}

/// PHP's `(bool) $value`.
fn php_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty() && text != "0",
        Value::Array(items) => !items.is_empty(),
        Value::Object(items) => !items.is_empty(),
    }
}

/// The door, or `None` for a request that has no workspace but got past `require_workspace`
/// (one that expects JSON), where PHP's controllers answer with an empty page or list.
fn open(door: Result<CurrentWorkspace, laravel::Error>) -> laravel::Result<Option<CurrentWorkspace>> {
    match door {
        Ok(ws) => Ok(Some(ws)),
        Err(error) if error.status() == 403 => Ok(None),
        Err(error) => Err(error),
    }
}

#[laravel::query]
pub struct MembersQuery {
    pub json: Option<String>,
}

pub async fn members(
    door: Result<CurrentWorkspace, laravel::Error>,
    Query(query): Query<MembersQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let wants_json =
        query.json.as_deref() == Some("1") || (request.wants_json() && request.header("x-inertia").is_none());
    let Some(ws) = open(door)? else {
        return Ok(if wants_json {
            Json(json!({ "data": [] })).into_response()
        } else {
            inertia::render(
                "workspace/Members",
                props! { members => Vec::<Value>::new(), count => 0 },
            )
            .into_response()
        });
    };

    let members = ws
        .query::<WorkspaceMember>()
        .order_by(WorkspaceMember::id)
        .get()
        .await?;
    let user_ids: Vec<u64> = members.iter().map(|member| member.user_id).collect();
    let users = User::query()
        .filter(User::id.is_in(user_ids))
        .order_by(User::name)
        .get()
        .await?;

    if wants_json {
        let data: Vec<Value> = users.iter().map(user_json).collect();
        return Ok(Json(json!({ "data": data })).into_response());
    }

    let by_id: HashMap<u64, &User> = users.iter().map(|user| (user.id, user)).collect();
    let rows: Vec<Value> = members
        .iter()
        .filter_map(|member| {
            by_id.get(&member.user_id).map(|user| {
                json!({
                    "id": member.id,
                    "role": member.role,
                    "joined_at": member.joined_at.as_ref().map(php_date::iso8601),
                    "user": user_json(user),
                })
            })
        })
        .collect();

    let count = rows.len();

    Ok(inertia::render(
        "workspace/Members",
        props! { members => rows, count => count, currentRole => ws.role() },
    )
    .into_response())
}

fn user_json(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name, "email": user.email })
}
