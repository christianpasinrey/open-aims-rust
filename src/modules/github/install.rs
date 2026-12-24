//! Installing the GitHub App and keeping its rows current: PHP's `GithubAppController@install`,
//! `@installCallback`, `@sync` and `@reconcile`. These routes have a member behind them, so
//! everything goes through that member's door.
//!
//! Where this differs from PHP on purpose:
//! - D86: only an owner or an admin of the workspace may use them (PHP: any member).
//! - D84: the `state` sent to GitHub is a random value kept in the session and spent by the
//!   callback (PHP sends the workspace slug and trusts whatever comes back, so a crafted callback
//!   attaches any installation id to any workspace, or moves another workspace's installation).
//!   The callback attaches to the current workspace only, refuses an installation GitHub does not
//!   confirm, never moves an installation another workspace holds, and asks GitHub whether the
//!   installing user sees the installation and administers its account (the `code` it sends back,
//!   exchanged with the App's OAuth client; D109, D110). Without that client nothing is attached.
//! - D85: reconcile refreshes this workspace's installations and adopts none (PHP attaches every
//!   installation of the App that no workspace holds to whoever presses the button).
//! - D88: the sync stays in the request, as PHP's, but with a repository cap and a time budget.

use std::time::{Duration, Instant};

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::Value;

use super::app::{self, InstallationMeta};
use super::ingest::{php_int, text, timestamp, upsert_branch, upsert_pull_request, upsert_repo};
use super::link::link_pull_request;
use super::models::GithubInstallation;
use crate::actions::github_oauth::{new_state, state_matches};
use crate::core::workspace::CurrentWorkspace;

/// The session key of the install round trip's state.
const STATE: &str = "github_app.install_state";

/// The page every action comes back to.
const SETTINGS: &str = "/workspace/github";

/// Repositories one sync reads per installation, and the time one sync request may take in all.
pub const REPOS_PER_SYNC: usize = 100;
const SYNC_BUDGET: Duration = Duration::from_secs(60);

const ADMINS_ONLY: &str = "Only workspace owners and admins can manage the GitHub App.";

fn back_with(message: &str) -> Redirect {
    Redirect::to(SETTINGS).with_errors(InvalidInput::new().with("github_app", laravel::lang::get!(message)))
}

/// `GET /gh/install`: to GitHub's install page, with a state only this session knows.
pub async fn install(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    ws.require_admin(ADMINS_ONLY)?;
    let state = new_state();
    request.session()?.put(STATE, state.as_str());
    Ok(Redirect::to(app::install_url(Some(&state))))
}

#[laravel::query]
pub struct CallbackQuery {
    installation_id: Option<String>,
    setup_action: Option<String>,
    state: Option<String>,
    code: Option<String>,
}

#[derive(Fill)]
#[fills(GithubInstallation)]
struct NewInstallation {
    installation_id: String,
    account_login: String,
    account_type: String,
    repository_selection: String,
    suspended_at: Option<Timestamp>,
}

#[derive(Fill)]
#[fills(GithubInstallation)]
struct Meta {
    account_login: Sometimes<String>,
    account_type: Sometimes<String>,
    repository_selection: Sometimes<String>,
    suspended_at: Sometimes<Option<Timestamp>>,
}

/// `GET /gh/install/callback`: GitHub sends the browser back with the installation's id.
pub async fn callback(
    ws: CurrentWorkspace,
    Query(query): Query<CallbackQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    ws.require_admin(ADMINS_ONLY)?;
    // Single use: whatever happens next, this state is spent.
    let expected: Option<String> = request.session()?.pull(STATE);
    let external = query.installation_id.unwrap_or_default();
    if external.is_empty() {
        return Ok(back_with("GitHub did not return an installation_id."));
    }
    if !state_matches(expected.as_deref(), query.state.as_deref()) {
        return Ok(back_with(
            "The installation was not started from this session. Start it again from here.",
        ));
    }
    // GitHub's ids are positive integers; anything else is not one.
    let Some(installation_id) = external
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0 && id.to_string() == external)
    else {
        return Ok(back_with("GitHub did not return an installation_id."));
    };
    let meta = app::installation_meta(installation_id).await;
    let (Some(login), Some(kind), Some(selection)) = (meta.account_login, meta.account_type, meta.repository_selection)
    else {
        return Ok(back_with("GitHub did not confirm this installation."));
    };
    // Fail closed: an installation is attached only when GitHub says the installing user sees it
    // and administers the account it is on.
    // Without the App's OAuth client that cannot be asked, and nothing is attached.
    match app::installer_administers(query.code.as_deref().unwrap_or(""), installation_id, &login, &kind).await {
        Some(true) => {}
        Some(false) => return Ok(back_with("GitHub did not confirm this installation.")),
        None => {
            return Ok(back_with(
                "The GitHub App's OAuth client is not configured (GITHUB_APP_CLIENT_ID and GITHUB_APP_CLIENT_SECRET), so an installation cannot be verified.",
            ));
        }
    }

    let existing = ws
        .query::<GithubInstallation>()
        .filter(GithubInstallation::installation_id.eq(external.clone()))
        .first()
        .await?;
    let attached = match existing {
        Some(installation) => {
            ws.update(
                &installation,
                Meta {
                    account_login: Sometimes::Present(login),
                    account_type: Sometimes::Present(kind),
                    repository_selection: Sometimes::Present(selection),
                    suspended_at: Sometimes::Present(None),
                },
            )
            .await
        }
        // Fails on the unique key when another workspace holds it: it is not moved, and the answer
        // does not say why.
        None => {
            ws.create(NewInstallation {
                installation_id: external,
                account_login: login,
                account_type: kind,
                repository_selection: selection,
                suspended_at: None,
            })
            .await
        }
    };
    let Ok(installation) = attached else {
        return Ok(back_with("GitHub did not confirm this installation."));
    };
    if sync_installation(&ws, &installation, Some(Instant::now() + SYNC_BUDGET), None)
        .await
        .is_err()
    {
        tracing::warn!("github-app: install callback sync failed");
    }
    let status = if query.setup_action.as_deref() == Some("install") {
        "installed"
    } else {
        "updated"
    };
    Ok(Redirect::to(format!("{SETTINGS}?status={status}")))
}

/// What one sync wrote (PHP's totals).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Synced {
    pub repos: u32,
    pub branches: u32,
    pub pulls: u32,
    pub linked: u32,
}

/// `POST /gh/sync`: reads every active installation's repositories, branches and pull requests
/// from GitHub and brings the rows up to date.
pub async fn sync(ws: CurrentWorkspace) -> laravel::Result<Redirect> {
    ws.require_admin(ADMINS_ONLY)?;
    let installations = ws
        .query::<GithubInstallation>()
        .filter(GithubInstallation::suspended_at.is_null())
        .order_by(GithubInstallation::id)
        .limit(50)
        .get()
        .await?;
    if installations.is_empty() {
        return Ok(back_with("No active installations for this workspace."));
    }
    let deadline = Instant::now() + SYNC_BUDGET;
    let mut totals = Synced::default();
    for installation in &installations {
        match sync_installation(&ws, installation, Some(deadline), None).await {
            Ok(synced) => {
                totals.repos += synced.repos;
                totals.branches += synced.branches;
                totals.pulls += synced.pulls;
                totals.linked += synced.linked;
            }
            Err(_) => tracing::warn!("github-app: sync failed"),
        }
    }
    Ok(Redirect::to(format!(
        "{SETTINGS}?status=synced&linked={}&branches={}&pulls={}&repos={}",
        totals.linked, totals.branches, totals.pulls, totals.repos
    )))
}

/// PHP's `syncInstallation`. GitHub is asked outside any transaction; each repository's rows are
/// then written in one transaction that locks the installation row first, as a delivery does.
/// `since` leaves out the pull requests not updated from then on.
pub async fn sync_installation(
    ws: &CurrentWorkspace,
    installation: &GithubInstallation,
    deadline: Option<Instant>,
    since: Option<Timestamp>,
) -> laravel::Result<Synced> {
    let Ok(external) = installation.installation_id.parse::<u64>() else {
        return Ok(Synced::default());
    };
    refresh_meta(ws, installation, app::installation_meta(external).await).await?;
    let mut synced = Synced::default();
    for data in app::list_repos(external).await.iter().take(REPOS_PER_SYNC) {
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            break;
        }
        let owner = text(data.get("owner").and_then(|owner| owner.get("login"))).unwrap_or_default();
        let name = text(data.get("name")).unwrap_or_default();
        if owner.is_empty() || name.is_empty() || php_int(data.get("id")) <= 0 {
            continue;
        }
        let branches = app::list_branches(external, &owner, &name).await;
        let mut pulls = app::list_pulls(external, &owner, &name).await;
        pulls.retain(|pull| since.is_none_or(|since| timestamp(pull.get("updated_at")).is_none_or(|at| at >= since)));
        let written = db::transaction(async |_| {
            let installation = ws.lock(installation).await?;
            let Some(repo) = upsert_repo(ws, &installation, data).await? else {
                return Ok(Synced::default());
            };
            let mut written = Synced {
                repos: 1,
                ..Synced::default()
            };
            for branch in &branches {
                let name = text(branch.get("name")).unwrap_or_default();
                let head = text(branch.get("commit").and_then(|commit| commit.get("sha")));
                upsert_branch(ws, &repo, &name, head.as_deref()).await?;
                written.branches += 1;
            }
            for pull in &pulls {
                upsert_pull_request(ws, &repo, pull).await?;
                written.pulls += 1;
                written.linked += link_pull_request(ws, &installation, pull).await?;
            }
            Ok(written)
        })
        .await;
        // One repository's failure (another workspace holds its id) does not cost the others.
        match written {
            Ok(written) => {
                synced.repos += written.repos;
                synced.branches += written.branches;
                synced.pulls += written.pulls;
                synced.linked += written.linked;
            }
            Err(_) => tracing::warn!("github-app: one repository was not synced"),
        }
    }
    Ok(synced)
}

/// PHP's `refreshInstallationMeta`: what GitHub says of the installation, where it says something
/// new. Returns whether anything changed.
async fn refresh_meta(
    ws: &CurrentWorkspace,
    installation: &GithubInstallation,
    meta: InstallationMeta,
) -> laravel::Result<bool> {
    let newer = |value: Option<String>, current: &str| match value {
        Some(value) if !value.is_empty() && value != current => Sometimes::Present(value),
        _ => Sometimes::Missing,
    };
    let changes = Meta {
        account_login: newer(meta.account_login, &installation.account_login),
        account_type: newer(meta.account_type, &installation.account_type),
        repository_selection: newer(meta.repository_selection, &installation.repository_selection),
        suspended_at: Sometimes::Missing,
    };
    let changed = matches!(changes.account_login, Sometimes::Present(_))
        || matches!(changes.account_type, Sometimes::Present(_))
        || matches!(changes.repository_selection, Sometimes::Present(_));
    if changed {
        ws.update(installation, changes).await?;
    }
    Ok(changed)
}

/// `POST /gh/reconcile`: refreshes what GitHub says of this workspace's installations. D85: an
/// installation of the App that this workspace does not hold is left alone, so `attached` is
/// always `0`.
pub async fn reconcile(ws: CurrentWorkspace) -> laravel::Result<Redirect> {
    ws.require_admin(ADMINS_ONLY)?;
    let Some(remote) = app::list_installations().await else {
        return Ok(back_with(
            "GitHub App is not configured (missing app id or private key).",
        ));
    };
    let mut refreshed = 0;
    for remote in &remote {
        let id = php_int(remote.get("id"));
        if id <= 0 {
            continue;
        }
        let Some(installation) = ws
            .query::<GithubInstallation>()
            .filter(GithubInstallation::installation_id.eq(id.to_string()))
            .first()
            .await?
        else {
            continue;
        };
        let account = remote.get("account");
        let field = |value: Option<&Value>, default: &str| Some(text(value).unwrap_or_else(|| default.to_owned()));
        let meta = InstallationMeta {
            account_login: field(account.and_then(|account| account.get("login")), "unknown"),
            account_type: field(account.and_then(|account| account.get("type")), "Organization"),
            repository_selection: field(remote.get("repository_selection"), "all"),
        };
        if refresh_meta(&ws, &installation, meta).await? {
            refreshed += 1;
        }
    }
    Ok(Redirect::to(format!(
        "{SETTINGS}?status=reconciled&attached=0&refreshed={refreshed}"
    )))
}

/// The GitHub App's routes behind a signed-in member.
pub fn routes(route: &mut Router) {
    route.get("/gh/install", install);
    route.get("/gh/install/callback", callback);
    route.post("/gh/sync", sync);
    route.post("/gh/reconcile", reconcile);
    route.get("/workspace/github", super::settings::show);
    // PHP's `Route::redirect` answers every verb.
    route.any("/settings/github", super::settings::moved);
    super::links::routes(route);
}
