use laravel::db::Condition;
use laravel::model::{Column, model};

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::github::models::GithubPullRequest;

/// A file a pull request touches.
#[model]
pub struct PullRequestFile {
    pub id: u64,
    pub pull_request_id: u64,
    pub path: String,
    /// Of the repository and the path: what two pull requests share.
    pub path_hash: String,
    pub previous_path: Option<String>,
    pub module: String,
    pub status: String,
    #[default]
    pub additions: u32,
    #[default]
    pub deletions: u32,
    #[default]
    pub is_test: bool,
    /// Lockfiles and generated code, which would make any two branches collide.
    #[default]
    pub is_noise: bool,
}

impl PullRequestFile {
    pub fn lines(&self) -> u64 {
        u64::from(self.additions) + u64::from(self.deletions)
    }
}

impl WorkspaceOwned for PullRequestFile {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<GithubPullRequest, _>(
        PullRequestFile::pull_request_id,
    )];
    const IMMUTABLE: &'static [&'static str] = &[PullRequestFile::pull_request_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, GithubPullRequest>(PullRequestFile::pull_request_id, workspace_id)
    }
}
