//! The GitHub App's webhook: PHP's `GithubWebhookHandler` and `GithubEventIngester`.
//!
//! A delivery has no member behind it. Its workspace is the one of the installation row its
//! payload names (`EventScope::for_unique`, D108), and everything is written through the door with
//! no member (`CurrentWorkspace::for_system`, D106), so a delivery can only ever touch rows of that
//! workspace.
//!
//! Where this differs from PHP on purpose:
//! - D87: the signature is checked before anything is stored. PHP stores every delivery first,
//!   signed or not.
//! - D103: a signed delivery of an installation no workspace has is not stored (it would belong to
//!   no workspace). The answer is PHP's.
//! - Rows are found inside the workspace only. A repository or a pull request another workspace
//!   already holds under the same GitHub id is not re-pointed: the derivation fails and the
//!   delivery records `processing_error`.
//! - `processing_error` holds what kind of failure it was, never the error's text.

use laravel::db;
use laravel::model::Fill;
use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde_json::Value;

use super::app::verify_webhook;
use super::link::link_pull_request;
use super::models::{
    GithubBranch, GithubInstallation, GithubLink, GithubPullRequest, GithubRepo, GithubWebhookEvent, SOURCE_BRANCH,
    SOURCE_PULL_REQUEST,
};
use crate::actions::deadlocks::{outermost, retrying_deadlocks};
use crate::config::services::GithubApp;
use crate::core::workspace::{CurrentWorkspace, EventScope};
use crate::modules::changes::sync::{SyncPullRequestFiles, is_due};
use crate::modules::telegram::php_text::string_of;

/// What the endpoint answers (PHP's `['handled' => .., 'reason' => ..]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub handled: bool,
    pub reason: Option<String>,
}

impl Outcome {
    fn handled() -> Self {
        Self {
            handled: true,
            reason: None,
        }
    }

    fn handled_because(reason: impl Into<String>) -> Self {
        Self {
            handled: true,
            reason: Some(reason.into()),
        }
    }

    fn refused(reason: &str) -> Self {
        Self {
            handled: false,
            reason: Some(reason.to_owned()),
        }
    }
}

/// The pull request actions PHP links on.
const LINKED_ACTIONS: [&str; 6] = [
    "opened",
    "edited",
    "reopened",
    "closed",
    "synchronize",
    "ready_for_review",
];

/// The most links of one installation's branches and pull requests an uninstall deletes; past it
/// the installation is kept and the delivery records the failure.
const LINKS_PER_UNINSTALL: u64 = 5000;

/// PHP's `GithubWebhookHandler::handle`. `event`, `delivery` and `signature` are the
/// `X-GitHub-Event`, `X-GitHub-Delivery` and `X-Hub-Signature-256` headers (empty when missing).
pub async fn receive(event: &str, delivery: &str, signature: &str, body: &[u8]) -> laravel::Result<Outcome> {
    let secret = laravel::config()
        .section::<GithubApp>()
        .webhook_secret
        .clone()
        .unwrap_or_default();
    if !verify_webhook(signature, body, &secret) {
        return Ok(Outcome::refused("invalid signature"));
    }
    // PHP's `json_decode($body, true) ?: []`: anything but a non-empty object or list is `[]`.
    let payload = match serde_json::from_slice::<Value>(body) {
        Ok(payload @ Value::Object(_)) => payload,
        _ => Value::Object(serde_json::Map::new()),
    };
    let delivery = if delivery.is_empty() {
        laravel::str::uuid().to_string()
    } else {
        delivery.to_owned()
    };
    let external_id = payload
        .get("installation")
        .and_then(|installation| installation.get("id"))
        .and_then(string_of);
    let scope = match &external_id {
        Some(id) => EventScope::for_unique(GithubInstallation::installation_id, id.clone()).await?,
        None => None,
    };
    if let (Some(scope), Some(external_id)) = (scope, &external_id) {
        let ws = CurrentWorkspace::for_system(scope);
        return ingest(&ws, event, &delivery, external_id, &payload).await;
    }
    // No workspace has this installation (or the payload names none): nothing to write (D103).
    Ok(answer_without_installation(event, &payload))
}

/// PHP's answer for a delivery whose installation it does not know.
fn answer_without_installation(event: &str, payload: &Value) -> Outcome {
    let installation_id = php_int(
        payload
            .get("installation")
            .and_then(|installation| installation.get("id")),
    );
    match event {
        "installation" if installation_id == 0 => Outcome::refused("missing id"),
        "installation" => Outcome::handled_because("unknown installation"),
        "pull_request" => {
            let action = text(payload.get("action")).unwrap_or_default();
            if !LINKED_ACTIONS.contains(&action.as_str()) {
                Outcome::handled_because(format!("ignored action: {action}"))
            } else if installation_id == 0 {
                Outcome::refused("missing installation")
            } else {
                Outcome::handled_because("unknown installation")
            }
        }
        "installation_repositories" | "push" | "create" | "delete" | "ping" => Outcome::handled(),
        _ => Outcome::handled_because("ignored"),
    }
}

#[derive(Fill)]
#[fills(GithubWebhookEvent)]
struct NewEvent {
    delivery_id: String,
    installation_id: Option<u64>,
    installation_external_id: Option<String>,
    event_type: String,
    action: Option<String>,
    repository_full_name: Option<String>,
    sender_login: Option<String>,
    signature_ok: bool,
    payload: Value,
    received_at: Timestamp,
}

#[derive(Fill)]
#[fills(GithubWebhookEvent)]
struct Processed {
    processed_at: Sometimes<Option<Timestamp>>,
    processing_error: Sometimes<Option<String>>,
}

fn now() -> Timestamp {
    laravel::now().timestamp()
}

/// One delivery of a known installation, in one transaction that locks the installation row first
/// and runs again after a deadlock. A delivery id seen before is answered again without a second
/// derivation (PHP's `ingest` returns the stored row).
async fn ingest(
    ws: &CurrentWorkspace,
    event: &str,
    delivery: &str,
    external_id: &str,
    payload: &Value,
) -> laravel::Result<Outcome> {
    retrying_deadlocks(|| {
        db::transaction(async |transaction| {
            outermost(transaction.level())?;
            let Some(installation) = ws
                .query::<GithubInstallation>()
                .filter(GithubInstallation::installation_id.eq(external_id))
                .first()
                .await?
            else {
                return Ok(answer_without_installation(event, payload));
            };
            let installation = ws.lock(&installation).await?;
            let seen = ws
                .query::<GithubWebhookEvent>()
                .filter(GithubWebhookEvent::delivery_id.eq(delivery))
                .exists()
                .await?;
            if seen {
                return Ok(answer(event, payload));
            }
            let stored = ws
                .create(NewEvent {
                    delivery_id: delivery.to_owned(),
                    installation_id: Some(installation.id),
                    installation_external_id: Some(external_id.to_owned()),
                    event_type: event.to_owned(),
                    action: payload
                        .get("action")
                        .and_then(Value::as_str)
                        .map(|action| action.chars().take(64).collect()),
                    repository_full_name: text(payload.get("repository").and_then(|repo| repo.get("full_name"))),
                    sender_login: text(payload.get("sender").and_then(|sender| sender.get("login"))),
                    signature_ok: true,
                    payload: payload.clone(),
                    received_at: now(),
                })
                .await?;
            // A savepoint: a derivation that fails leaves the delivery stored and nothing half done.
            let derived = db::transaction(async |_| derive(ws, &installation, event, payload).await).await;
            match derived {
                Ok(Derived::Done) => {
                    ws.update(
                        &stored,
                        Processed {
                            processed_at: Sometimes::Present(Some(now())),
                            processing_error: Sometimes::Present(None),
                        },
                    )
                    .await?;
                }
                // The installation and the delivery's own row are gone with it.
                Ok(Derived::Uninstalled) => {}
                Err(error) => {
                    tracing::warn!(
                        event_type = event,
                        error_kind = error_kind(&error),
                        "github-app: event derivation failed"
                    );
                    ws.update(
                        &stored,
                        Processed {
                            processed_at: Sometimes::Missing,
                            processing_error: Sometimes::Present(Some(error_kind(&error).to_owned())),
                        },
                    )
                    .await?;
                }
            }
            Ok(answer(event, payload))
        })
    })
    .await
}

/// PHP's answer for a delivery of a known installation.
fn answer(event: &str, payload: &Value) -> Outcome {
    match event {
        "pull_request" => {
            let action = text(payload.get("action")).unwrap_or_default();
            if !LINKED_ACTIONS.contains(&action.as_str()) {
                Outcome::handled_because(format!("ignored action: {action}"))
            } else if !payload.get("pull_request").is_some_and(|pull| {
                pull.as_object().is_some_and(|pull| !pull.is_empty())
                    || pull.as_array().is_some_and(|pull| !pull.is_empty())
            }) {
                Outcome::refused("empty pull_request")
            } else {
                Outcome::handled()
            }
        }
        "installation" | "installation_repositories" | "push" | "create" | "delete" | "ping" => Outcome::handled(),
        _ => Outcome::handled_because("ignored"),
    }
}

/// What failed, for the log and for `processing_error`: never the message, which may quote a title,
/// a branch name or SQL values.
fn error_kind(error: &laravel::Error) -> &'static str {
    if error
        .downcast_ref::<crate::core::workspace::WorkspaceViolation>()
        .is_some()
    {
        "refused by the workspace boundary"
    } else if error.downcast_ref::<laravel::db::DatabaseError>().is_some() {
        "database error"
    } else {
        "error"
    }
}

enum Derived {
    Done,
    Uninstalled,
}

/// PHP's `GithubEventIngester::process` and the handler's installation lifecycle.
async fn derive(
    ws: &CurrentWorkspace,
    installation: &GithubInstallation,
    event: &str,
    payload: &Value,
) -> laravel::Result<Derived> {
    let repo = match payload.get("repository").filter(|repo| repo.is_object()) {
        Some(repository) => upsert_repo(ws, installation, repository).await?,
        None => None,
    };
    match event {
        "push" => {
            if let Some(repo) = &repo {
                push(ws, repo, payload).await?;
            }
        }
        "pull_request" => {
            if let (Some(repo), Some(pull)) = (&repo, payload.get("pull_request").filter(|pull| pull.is_object())) {
                // D96: PHP links here and again in its handler; once is enough.
                if upsert_pull_request(ws, repo, pull).await?.is_some() {
                    link_pull_request(ws, installation, pull).await?;
                }
            }
        }
        "create" | "delete" => {
            if let Some(repo) = &repo {
                ref_lifecycle(ws, repo, event, payload).await?;
            }
        }
        "installation" => return installation_lifecycle(ws, installation, payload).await,
        _ => {}
    }
    Ok(Derived::Done)
}

#[derive(Fill)]
#[fills(GithubInstallation)]
struct Suspension {
    suspended_at: Sometimes<Option<Timestamp>>,
}

/// PHP's `handleInstallation`: `suspend`, `unsuspend` and `deleted`.
///
/// D104: an uninstall first deletes the links whose source is one of the installation's branches or
/// pull requests (PHP leaves them dangling), then the installation with everything under it. A link
/// the door will not judge (its other end is not this workspace's) refuses the delete: the
/// installation stays and the delivery records the failure.
async fn installation_lifecycle(
    ws: &CurrentWorkspace,
    installation: &GithubInstallation,
    payload: &Value,
) -> laravel::Result<Derived> {
    match text(payload.get("action")).unwrap_or_default().as_str() {
        "suspend" => {
            ws.update(
                installation,
                Suspension {
                    suspended_at: Sometimes::Present(Some(now())),
                },
            )
            .await?;
        }
        "unsuspend" => {
            ws.update(
                installation,
                Suspension {
                    suspended_at: Sometimes::Present(None),
                },
            )
            .await?;
        }
        "deleted" => {
            let repos = ws
                .query::<GithubRepo>()
                .filter(GithubRepo::installation_id.eq(installation.id))
                .pluck(GithubRepo::id)
                .await?;
            let branches = ws
                .query_with_trashed::<GithubBranch>()
                .filter(GithubBranch::repo_id.is_in(repos.clone()))
                .pluck(GithubBranch::id)
                .await?;
            let pulls = ws
                .query::<GithubPullRequest>()
                .filter(GithubPullRequest::repo_id.is_in(repos))
                .pluck(GithubPullRequest::id)
                .await?;
            // With trashed: a link of a trashed branch is deleted too.
            let links = ws
                .query_with_trashed::<GithubLink>()
                .filter(
                    (GithubLink::source_type.eq(SOURCE_BRANCH) & GithubLink::source_id.is_in(branches))
                        | (GithubLink::source_type.eq(SOURCE_PULL_REQUEST) & GithubLink::source_id.is_in(pulls)),
                )
                .limit(LINKS_PER_UNINSTALL + 1)
                .get()
                .await?;
            if links.len() as u64 > LINKS_PER_UNINSTALL {
                return Err(laravel::Error::msg("too many links to delete in one uninstall"));
            }
            for link in &links {
                ws.force_delete(link).await?;
            }
            ws.force_delete(installation).await?;
            return Ok(Derived::Uninstalled);
        }
        _ => {}
    }
    Ok(Derived::Done)
}

#[derive(Fill)]
#[fills(GithubRepo)]
struct RepoFill {
    installation_id: u64,
    github_id: u64,
    node_id: Option<String>,
    full_name: String,
    default_branch: String,
    language: Option<String>,
    private: bool,
    archived: bool,
    html_url: Option<String>,
    description: Option<String>,
    last_pushed_at: Option<Timestamp>,
}

/// PHP's `upsertRepoFromApi`: the repository row of GitHub's `id`, created or brought up to date.
/// `None` for a payload without an id.
pub async fn upsert_repo(
    ws: &CurrentWorkspace,
    installation: &GithubInstallation,
    data: &Value,
) -> laravel::Result<Option<GithubRepo>> {
    let Ok(github_id @ 1..) = u64::try_from(php_int(data.get("id"))) else {
        return Ok(None);
    };
    let fill = RepoFill {
        installation_id: installation.id,
        github_id,
        node_id: text(data.get("node_id")),
        full_name: text(data.get("full_name")).unwrap_or_default(),
        default_branch: text(data.get("default_branch")).unwrap_or_else(|| "main".to_owned()),
        language: text(data.get("language")),
        private: php_bool(data.get("private"), true),
        archived: php_bool(data.get("archived"), false),
        html_url: text(data.get("html_url")),
        description: text(data.get("description")),
        last_pushed_at: timestamp(data.get("pushed_at")),
    };
    let existing = ws
        .query::<GithubRepo>()
        .filter(GithubRepo::github_id.eq(github_id))
        .first()
        .await?;
    Ok(Some(match existing {
        Some(repo) => ws.update(&repo, fill).await?,
        None => ws.create(fill).await?,
    }))
}

#[derive(Fill)]
#[fills(GithubBranch)]
struct NewBranch {
    repo_id: u64,
    name: String,
    head_sha: Option<String>,
}

#[derive(Fill)]
#[fills(GithubBranch)]
struct BranchChanges {
    head_sha: Sometimes<Option<String>>,
    last_pusher_login: Sometimes<Option<String>>,
    last_pushed_at: Sometimes<Option<Timestamp>>,
}

async fn branch_named(ws: &CurrentWorkspace, repo: &GithubRepo, name: &str) -> laravel::Result<Option<GithubBranch>> {
    ws.query_with_trashed::<GithubBranch>()
        .filter(GithubBranch::repo_id.eq(repo.id) & GithubBranch::name.eq(name))
        .first()
        .await
}

/// PHP's `upsertBranchFromApi`: the branch of this name, created, or restored and given the new
/// head.
pub async fn upsert_branch(
    ws: &CurrentWorkspace,
    repo: &GithubRepo,
    name: &str,
    head_sha: Option<&str>,
) -> laravel::Result<GithubBranch> {
    let head_sha = head_sha.filter(|sha| !sha.is_empty());
    let Some(mut branch) = branch_named(ws, repo, name).await? else {
        return ws
            .create(NewBranch {
                repo_id: repo.id,
                name: name.to_owned(),
                head_sha: head_sha.map(str::to_owned),
            })
            .await;
    };
    if branch.deleted_at.is_some() {
        branch = ws.restore(&branch).await?;
    }
    if let Some(sha) = head_sha
        && branch.head_sha.as_deref() != Some(sha)
    {
        branch = ws
            .update(
                &branch,
                BranchChanges {
                    head_sha: Sometimes::Present(Some(sha.to_owned())),
                    last_pusher_login: Sometimes::Missing,
                    last_pushed_at: Sometimes::Missing,
                },
            )
            .await?;
    }
    Ok(branch)
}

/// PHP's `handlePush`: a push to a branch moves its head and records who pushed and when; a push
/// that deletes the branch trashes it. Tags and other refs are ignored.
async fn push(ws: &CurrentWorkspace, repo: &GithubRepo, payload: &Value) -> laravel::Result<()> {
    let reference = text(payload.get("ref")).unwrap_or_default();
    let Some(name) = reference.strip_prefix("refs/heads/") else {
        return Ok(());
    };
    let head_sha = text(payload.get("after")).unwrap_or_default();
    let pusher = text(payload.get("pusher").and_then(|pusher| pusher.get("name")))
        .or_else(|| text(payload.get("sender").and_then(|sender| sender.get("login"))));
    let pushed_at = timestamp(
        payload
            .get("head_commit")
            .and_then(|commit| commit.get("timestamp"))
            .filter(|at| !at.is_null())
            .or_else(|| payload.get("repository").and_then(|repo| repo.get("pushed_at"))),
    );
    let mut branch = upsert_branch(ws, repo, name, Some(&head_sha)).await?;
    if pusher.is_some() || pushed_at.is_some() {
        branch = ws
            .update(
                &branch,
                BranchChanges {
                    head_sha: Sometimes::Missing,
                    last_pusher_login: pusher.map_or(Sometimes::Missing, |pusher| Sometimes::Present(Some(pusher))),
                    last_pushed_at: pushed_at.map_or(Sometimes::Missing, |at| Sometimes::Present(Some(at))),
                },
            )
            .await?;
    }
    if php_bool(payload.get("deleted"), false) {
        ws.trash(&branch).await?;
    }
    Ok(())
}

/// PHP's `handleRefLifecycle`: a created branch is created or restored, a deleted one trashed.
async fn ref_lifecycle(ws: &CurrentWorkspace, repo: &GithubRepo, event: &str, payload: &Value) -> laravel::Result<()> {
    if text(payload.get("ref_type")).as_deref() != Some("branch") {
        return Ok(());
    }
    let name = text(payload.get("ref")).unwrap_or_default();
    if name.is_empty() {
        return Ok(());
    }
    let branch = branch_named(ws, repo, &name).await?;
    match (event, branch) {
        ("create", None) => {
            ws.create(NewBranch {
                repo_id: repo.id,
                name,
                head_sha: text(payload.get("after")),
            })
            .await?;
        }
        ("create", Some(branch)) if branch.deleted_at.is_some() => {
            ws.restore(&branch).await?;
        }
        ("delete", Some(branch)) if branch.deleted_at.is_none() => {
            ws.trash(&branch).await?;
        }
        _ => {}
    }
    Ok(())
}

#[derive(Fill)]
#[fills(GithubPullRequest)]
struct PullFill {
    repo_id: u64,
    github_id: u64,
    node_id: Option<String>,
    number: u32,
    title: String,
    body: Option<String>,
    state: String,
    merged: bool,
    draft: bool,
    author_login: Option<String>,
    author_id: Option<u64>,
    head_branch_name: Option<String>,
    head_branch_id: Option<u64>,
    head_sha: Option<String>,
    base_ref: Option<String>,
    merge_commit_sha: Option<String>,
    additions: u32,
    deletions: u32,
    changed_files: u32,
    commits_count: u32,
    html_url: Option<String>,
    opened_at: Option<Timestamp>,
    closed_at: Option<Timestamp>,
    merged_at: Option<Timestamp>,
}

/// PHP's `upsertPullRequestFromApi`: the pull request row of GitHub's `id`, created or brought up
/// to date, with its head branch (created when missing, found even when trashed). `None` for a
/// payload without an id.
pub async fn upsert_pull_request(
    ws: &CurrentWorkspace,
    repo: &GithubRepo,
    pull: &Value,
) -> laravel::Result<Option<GithubPullRequest>> {
    let Ok(github_id @ 1..) = u64::try_from(php_int(pull.get("id"))) else {
        return Ok(None);
    };
    let head = pull.get("head");
    let head_sha = text(head.and_then(|head| head.get("sha")));
    let head_branch_name = text(head.and_then(|head| head.get("ref")));
    let head_branch_id = match &head_branch_name {
        Some(name) => Some(match branch_named(ws, repo, name).await? {
            Some(branch) => branch.id,
            None => {
                ws.create(NewBranch {
                    repo_id: repo.id,
                    name: name.clone(),
                    head_sha: head_sha.clone(),
                })
                .await?
                .id
            }
        }),
        None => None,
    };
    let existing = ws
        .query::<GithubPullRequest>()
        .filter(GithubPullRequest::github_id.eq(github_id))
        .first()
        .await?;
    let count = |key: &str| u32::try_from(php_int(pull.get(key))).unwrap_or(0);
    // D97: GitHub's pull request lists carry no diff statistics; a row that has them keeps them
    // when the payload does not name them (PHP's sync writes zeros over what a webhook stored).
    let stat = |key: &str, kept: fn(&GithubPullRequest) -> u32| match (pull.get(key), &existing) {
        (None, Some(row)) => kept(row),
        _ => count(key),
    };
    let user = pull.get("user");
    let fill = PullFill {
        repo_id: repo.id,
        github_id,
        node_id: text(pull.get("node_id")),
        number: count("number"),
        title: text(pull.get("title")).unwrap_or_default().chars().take(500).collect(),
        body: text(pull.get("body")),
        state: text(pull.get("state")).unwrap_or_else(|| "open".to_owned()),
        merged: php_bool(pull.get("merged"), false) || pull.get("merged_at").is_some_and(|at| !at.is_null()),
        draft: php_bool(pull.get("draft"), false),
        author_login: text(user.and_then(|user| user.get("login"))),
        author_id: user
            .and_then(|user| user.get("id"))
            .filter(|id| !id.is_null())
            .and_then(|id| u64::try_from(php_int(Some(id))).ok()),
        head_branch_name,
        head_branch_id,
        head_sha,
        base_ref: text(pull.get("base").and_then(|base| base.get("ref"))),
        merge_commit_sha: text(pull.get("merge_commit_sha")),
        additions: stat("additions", |row| row.additions),
        deletions: stat("deletions", |row| row.deletions),
        changed_files: stat("changed_files", |row| row.changed_files),
        commits_count: stat("commits", |row| row.commits_count),
        html_url: text(pull.get("html_url")),
        opened_at: timestamp(pull.get("created_at")),
        closed_at: timestamp(pull.get("closed_at")),
        merged_at: timestamp(pull.get("merged_at")),
    };
    let pull = match existing {
        Some(pull) => ws.update(&pull, fill).await?,
        None => ws.create(fill).await?,
    };
    if is_due(&pull) {
        let pull_request_id = pull.id;
        SyncPullRequestFiles { pull_request_id }.dispatch().await?;
    }
    Ok(Some(pull))
}

/// PHP's `isset($x) ? (string) $x : null` for a scalar; an array or an object reads as unset.
pub(crate) fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(string_of)
}

/// PHP's `(int) ($x ?? 0)`.
pub(crate) fn php_int(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|n| i64::try_from(n).unwrap_or(i64::MAX)))
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(0),
        Some(Value::String(text)) => {
            let text = text.trim_start();
            let end = text
                .char_indices()
                .take_while(|(index, c)| c.is_ascii_digit() || (*index == 0 && matches!(c, '-' | '+')))
                .map(|(index, c)| index + c.len_utf8())
                .last()
                .unwrap_or(0);
            text[..end].parse().unwrap_or(0)
        }
        Some(Value::Bool(flag)) => i64::from(*flag),
        Some(Value::Array(items)) => i64::from(!items.is_empty()),
        Some(Value::Object(_)) => 1,
        Some(Value::Null) | None => 0,
    }
}

/// PHP's `(bool) ($x ?? $default)`.
fn php_bool(value: Option<&Value>, default: bool) -> bool {
    match value {
        None | Some(Value::Null) => default,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !matches!(text.as_str(), "" | "0"),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(_)) => true,
    }
}

/// PHP's `parseTimestamp`: Unix seconds or a date GitHub writes (ISO 8601); anything else is none.
pub(crate) fn timestamp(value: Option<&Value>) -> Option<Timestamp> {
    match value? {
        Value::Number(number) => Timestamp::from_second(number.as_i64()?).ok(),
        Value::String(text) if !text.is_empty() => text.parse().ok(),
        _ => None,
    }
}
