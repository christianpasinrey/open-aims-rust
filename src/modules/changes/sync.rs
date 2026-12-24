//! Reading from GitHub the files of a pull request. The job knows the row and nobody's session, so
//! the workspace is the one of the row (D159).

use laravel::db;
use laravel::model::Fill;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use serde_json::Value;

use super::models::PullRequestFile;
use super::paths;
use crate::core::workspace::{CurrentWorkspace, EventScope, NewRow};
use crate::modules::github::app;
use crate::modules::github::ingest::{php_int, text};
use crate::modules::github::install::{Synced, sync_installation};
use crate::modules::github::models::{GithubInstallation, GithubPullRequest, GithubRepo};

const INSERTED_AT_ONCE: usize = 500;

#[derive(Queueable)]
pub struct SyncPullRequestFiles {
    pub pull_request_id: u64,
}

/// Whether there is something new to read: commits, or the merge.
pub fn is_due(pull: &GithubPullRequest) -> bool {
    pull.files_synced_at.is_none() || pull.files_synced_sha != pull.head_sha || pull.files_synced_merged != pull.merged
}

#[derive(Fill)]
#[fills(GithubPullRequest)]
struct Read {
    files_synced_sha: Option<String>,
    files_synced_merged: bool,
    files_synced_at: Option<Timestamp>,
    files_truncated: bool,
}

#[job(tries = 3, backoff = [30.seconds(), 2.minutes()])]
impl SyncPullRequestFiles {
    async fn handle(self) -> laravel::Result<()> {
        let Some(scope) = EventScope::for_key::<GithubPullRequest>(self.pull_request_id).await? else {
            return Ok(());
        };
        let ws = &CurrentWorkspace::for_system(scope);
        let Some(pull) = ws
            .query::<GithubPullRequest>()
            .filter(GithubPullRequest::id.eq(self.pull_request_id))
            .first()
            .await?
        else {
            return Ok(());
        };
        // Several events ask for the same reading; the first one did it.
        if !is_due(&pull) {
            return Ok(());
        }
        let Some((installation_id, repo)) = where_it_is(ws, &pull).await? else {
            return Ok(());
        };
        let Some((owner, name)) = repo.full_name.split_once('/') else {
            return Ok(());
        };
        let Some(listed) = app::list_pull_files(installation_id, owner, name, pull.number).await else {
            return Err(laravel::Error::msg("GitHub did not list the files of a pull request"));
        };

        let rows: Vec<File> = listed.files.iter().filter_map(File::from_api).collect();
        db::transaction(async |_| {
            ws.lock(&pull).await?;
            ws.force_delete_all::<PullRequestFile>(PullRequestFile::pull_request_id.eq(pull.id))
                .await?;
            for chunk in rows.chunks(INSERTED_AT_ONCE) {
                ws.insert_all(chunk.iter().map(|file| file.row(&pull)).collect::<Vec<_>>())
                    .await?;
            }
            // The commit asked about, not the row's last one: a push during the call is read next.
            let read = Read {
                files_synced_sha: pull.head_sha.clone(),
                files_synced_merged: pull.merged,
                files_synced_at: Some(laravel::now().timestamp()),
                files_truncated: listed.truncated,
            };
            ws.update(&pull, read).await?;
            Ok(())
        })
        .await
    }
}

async fn where_it_is(ws: &CurrentWorkspace, pull: &GithubPullRequest) -> laravel::Result<Option<(u64, GithubRepo)>> {
    let Some(repo) = ws
        .query::<GithubRepo>()
        .filter(GithubRepo::id.eq(pull.repo_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let installation = ws
        .query::<GithubInstallation>()
        .filter(GithubInstallation::id.eq(repo.installation_id) & GithubInstallation::suspended_at.is_null())
        .first()
        .await?;
    Ok(installation
        .and_then(|installation| installation.installation_id.parse().ok())
        .map(|id| (id, repo)))
}

struct File {
    path: String,
    previous_path: Option<String>,
    status: String,
    additions: u32,
    deletions: u32,
}

impl File {
    fn from_api(file: &Value) -> Option<Self> {
        let count = |key: &str| u32::try_from(php_int(file.get(key))).unwrap_or(0);
        Some(Self {
            path: text(file.get("filename")).filter(|path| !path.is_empty())?,
            previous_path: text(file.get("previous_filename")),
            status: text(file.get("status")).unwrap_or_else(|| "modified".to_owned()),
            additions: count("additions"),
            deletions: count("deletions"),
        })
    }

    fn row(&self, pull: &GithubPullRequest) -> NewRow<PullRequestFile> {
        let cut = |text: &str, most: usize| text.chars().take(most).collect::<String>();
        NewRow::new()
            .set(PullRequestFile::pull_request_id, pull.id)
            .set(PullRequestFile::path, cut(&self.path, 1024))
            .set(PullRequestFile::path_hash, paths::hash(pull.repo_id, &self.path))
            .set(
                PullRequestFile::previous_path,
                self.previous_path.as_deref().map(|path| cut(path, 1024)),
            )
            .set(PullRequestFile::module, cut(&paths::module(&self.path), 191))
            .set(PullRequestFile::status, cut(&self.status, 16))
            .set(PullRequestFile::additions, self.additions)
            .set(PullRequestFile::deletions, self.deletions)
            .set(PullRequestFile::is_test, paths::is_test(&self.path))
            .set(PullRequestFile::is_noise, paths::is_noise(&self.path))
    }
}

/// Brings the pull requests updated since then of every connected workspace, linked to their
/// issues. Their files are read by the queue.
pub async fn backfill(since: Timestamp) -> laravel::Result<Vec<(String, Synced)>> {
    let installations = GithubInstallation::query()
        .filter(GithubInstallation::suspended_at.is_null())
        .order_by(GithubInstallation::id)
        .get()
        .await?;
    let mut done = Vec::new();
    for installation in installations {
        let Some(scope) = EventScope::for_row(&installation).await? else {
            continue;
        };
        let ws = CurrentWorkspace::for_system(scope);
        let synced = sync_installation(&ws, &installation, None, Some(since)).await?;
        done.push((installation.account_login, synced));
    }
    Ok(done)
}
