use laravel::db::Condition;
use laravel::model::{Column, model};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Serialize};

use crate::core::workspace::{JoinRow, Reference, WorkspaceOwned, owned_through};
use crate::modules::clients::models::Client;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

pub const DRAFT: &str = "draft";
pub const SENT: &str = "sent";

pub const PENDING: &str = "pending";
pub const ACCEPTED: &str = "accepted";
pub const REJECTED: &str = "rejected";

#[model]
pub struct Offer {
    pub id: u64,
    pub workspace_id: u64,
    pub client_id: u64,
    pub project_id: Option<u64>,
    /// `2026-001`, one series per workspace and year.
    pub number: String,
    pub title: String,
    pub intro: Option<String>,
    #[default]
    pub status: String,
    #[default]
    pub vat_rate: u8,
    pub valid_until: Option<Date>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub sent_at: Option<Timestamp>,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl Offer {
    pub fn is_draft(&self) -> bool {
        self.status == DRAFT
    }

    /// Sent and still taking decisions: the last day counts whole.
    pub fn is_open(&self) -> bool {
        let today = laravel::now().timestamp().to_zoned_datetime(TimeZone::UTC).date();
        self.status == SENT && self.valid_until.is_none_or(|last| last >= today)
    }
}

impl WorkspaceOwned for Offer {
    const WORKSPACE_ID: Option<Column<Self, u64>> = Some(Offer::workspace_id);
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Client, _>(Offer::client_id),
        Reference::parent::<Project, _>(Offer::project_id),
        Reference::member(Offer::created_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[Offer::client_id.name(), Offer::number.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        Offer::workspace_id.eq(workspace_id)
    }
}

/// Part of an offer, owned through it.
#[model]
pub struct OfferPackage {
    pub id: u64,
    pub offer_id: u64,
    pub title: String,
    pub description: Option<String>,
    /// Before VAT.
    pub price_cents: u64,
    pub lead_time_days: Option<u16>,
    #[default]
    pub position: u32,
    /// The team's order among the accepted packages.
    pub dev_priority: Option<u32>,
    #[default]
    pub status: String,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub decided_at: Option<Timestamp>,
    pub decided_by_user_id: Option<u64>,
    /// A [`Snapshot`], taken when the offer is sent.
    pub snapshot: Option<serde_json::Value>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl OfferPackage {
    /// Rounded half up, like the fork's.
    pub fn vat_cents(&self, rate: u8) -> u64 {
        (self.price_cents * u64::from(rate) + 50) / 100
    }

    pub fn frozen(&self) -> Snapshot {
        self.snapshot
            .clone()
            .and_then(|snapshot| serde_json::from_value(snapshot).ok())
            .unwrap_or_default()
    }
}

impl WorkspaceOwned for OfferPackage {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    // `decided_by_user_id` is a contact, no member: only the portal's own function writes it.
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Offer, _>(OfferPackage::offer_id)];
    const IMMUTABLE: &'static [&'static str] = &[OfferPackage::offer_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Offer>(OfferPackage::offer_id, workspace_id)
    }
}

/// What the client was offered, as it read the day it was sent: later edits of the issues never
/// change what they accept.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub title: String,
    pub description: Option<String>,
    pub price_cents: u64,
    pub vat_rate: u8,
    pub lead_time_days: Option<u16>,
    /// The packages it needs first.
    pub depends_on: Vec<u64>,
    pub stories: Vec<FrozenStory>,
    pub tasks: Vec<FrozenTask>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrozenStory {
    pub id: u64,
    pub title: String,
    pub summary: Option<String>,
    pub area: Option<String>,
    /// The whole story is in, with whatever is added to it later.
    pub whole: bool,
    /// How many tasks the story had.
    pub of: usize,
    pub tasks: Vec<FrozenTask>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrozenTask {
    pub id: u64,
    pub title: String,
}

/// The `offer_package_issue` join table: the issues put in a package. Those below them come along.
#[model(table = "offer_package_issue")]
pub struct OfferPackageIssue {
    pub id: u64,
    pub offer_package_id: u64,
    pub issue_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for OfferPackageIssue {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<OfferPackage, _>(OfferPackageIssue::offer_package_id),
        Reference::parent::<Issue, _>(OfferPackageIssue::issue_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, OfferPackage>(OfferPackageIssue::offer_package_id, workspace_id)
    }
}

impl JoinRow for OfferPackageIssue {
    const JOINED: [&'static str; 2] = [
        OfferPackageIssue::offer_package_id.name(),
        OfferPackageIssue::issue_id.name(),
    ];
}

/// The `offer_package_dependencies` join table: the packages one needs accepted and finished first.
#[model(table = "offer_package_dependencies")]
pub struct OfferPackageDependency {
    pub id: u64,
    pub offer_package_id: u64,
    pub depends_on_package_id: u64,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for OfferPackageDependency {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<OfferPackage, _>(OfferPackageDependency::offer_package_id),
        Reference::parent::<OfferPackage, _>(OfferPackageDependency::depends_on_package_id),
    ];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, OfferPackage>(OfferPackageDependency::offer_package_id, workspace_id)
    }
}

impl JoinRow for OfferPackageDependency {
    const JOINED: [&'static str; 2] = [
        OfferPackageDependency::offer_package_id.name(),
        OfferPackageDependency::depends_on_package_id.name(),
    ];
}

/// A slide of a presentation: `html` is content only, checked on saving.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Slide {
    pub title: String,
    pub layout: String,
    pub html: String,
}

/// One version of an offer's presentation, owned through the offer.
#[model]
pub struct OfferDeck {
    pub id: u64,
    pub offer_id: u64,
    pub version: u32,
    pub title: String,
    /// A JSON list of [`Slide`].
    pub slides: String,
    pub css: Option<String>,
    pub created_by_user_id: Option<u64>,
    /// Set on the one version the client sees.
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub shared_at: Option<Timestamp>,
    pub shared_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl OfferDeck {
    pub fn slide_list(&self) -> laravel::Result<Vec<Slide>> {
        Ok(serde_json::from_str(&self.slides)?)
    }
}

impl WorkspaceOwned for OfferDeck {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Offer, _>(OfferDeck::offer_id),
        Reference::member(OfferDeck::created_by_user_id),
        Reference::member(OfferDeck::shared_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[OfferDeck::offer_id.name(), OfferDeck::version.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Offer>(OfferDeck::offer_id, workspace_id)
    }
}

/// An image uploaded for an offer's presentation, owned through the offer.
#[model]
pub struct OfferImage {
    pub id: u64,
    pub offer_id: u64,
    pub path: String,
    pub mime: String,
    pub name: String,
    pub size: u32,
    pub created_by_user_id: Option<u64>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for OfferImage {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[
        Reference::parent::<Offer, _>(OfferImage::offer_id),
        Reference::member(OfferImage::created_by_user_id),
    ];
    const IMMUTABLE: &'static [&'static str] = &[OfferImage::offer_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Offer>(OfferImage::offer_id, workspace_id)
    }
}
