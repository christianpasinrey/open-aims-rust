use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};

/// A workspace's pending Telegram digest (PHP's `TelegramBatch`): at most one per workspace, flushed
/// at `flush_at`.
#[model]
pub struct TelegramBatch {
    pub id: u64,
    pub workspace_id: u64,
    pub chat_id: String,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub first_event_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub flush_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for TelegramBatch {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(TelegramBatch::workspace_id);
    // PHP keeps the first event's instant while the batch lives.
    const IMMUTABLE: &'static [&'static str] = &[TelegramBatch::first_event_at.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        TelegramBatch::workspace_id.eq(workspace_id)
    }
}

/// The workspace comes from the door.
#[factory(TelegramBatch)]
pub struct TelegramBatchFactory;

impl TelegramBatchFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TelegramBatch> {
        let now = laravel::now().timestamp();
        create!(TelegramBatch {
            chat_id: "-100123",
            first_event_at: now,
            flush_at: now,
            ..
        })
    }
}

/// One message waiting in a batch (PHP's `TelegramPendingEvent`, which has no `updated_at`). Owned
/// through its batch.
#[model]
pub struct TelegramPendingEvent {
    pub id: u64,
    pub telegram_batch_id: u64,
    pub html: String,
    pub mention: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
}

impl WorkspaceOwned for TelegramPendingEvent {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<TelegramBatch, _>(
        TelegramPendingEvent::telegram_batch_id,
    )];
    // PHP inserts pending events and deletes them with their batch; it never changes one.
    const IMMUTABLE: &'static [&'static str] = &[
        TelegramPendingEvent::telegram_batch_id.name(),
        TelegramPendingEvent::html.name(),
        TelegramPendingEvent::mention.name(),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, TelegramBatch>(TelegramPendingEvent::telegram_batch_id, workspace_id)
    }
}

/// The batch decides the workspace: pass `telegram_batch_id`.
#[factory(TelegramPendingEvent)]
pub struct TelegramPendingEventFactory;

impl TelegramPendingEventFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TelegramPendingEvent> {
        create!(TelegramPendingEvent {
            html: fake.sentence(),
            ..
        })
    }
}
