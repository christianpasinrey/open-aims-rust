use laravel::crypt::Encrypted;
use laravel::db::Condition;
use laravel::model::{Column, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned};

/// What the workspace says of an agent, and where to wake it.
#[model]
pub struct AgentProfile {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: u64,
    pub description: Option<String>,
    pub webhook_url: Option<String>,
    /// Signs what is sent to `webhook_url`.
    #[serde(skip)]
    pub webhook_secret: Option<Encrypted<String>>,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for AgentProfile {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(AgentProfile::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::member(AgentProfile::user_id),
        Reference::member(AgentProfile::created_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[AgentProfile::user_id.name(), AgentProfile::created_by_user_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        AgentProfile::workspace_id.eq(workspace_id)
    }
}
