use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::cycles::models::CycleResource;
use crate::modules::issues::models::IssueResource;
use crate::modules::projects::models::ProjectResource;
use crate::modules::review::models::Delivery;

/// The `model_type` spatie/laravel-medialibrary stores for an issue resource's file. PHP has no morph
/// map, so it is the class name, byte for byte. A new mediable model must be added here, to
/// `Media::in_workspace` and to the door's `force_delete` check of polymorphic dependants.
pub const ISSUE_RESOURCE_MEDIA: &str = r"App\Modules\Issues\Models\IssueResource";
/// The `model_type` of a project resource's file.
pub const PROJECT_RESOURCE_MEDIA: &str = r"App\Modules\Projects\Models\ProjectResource";
/// The `model_type` of a cycle resource's file.
pub const CYCLE_RESOURCE_MEDIA: &str = r"App\Modules\Cycles\Models\CycleResource";

/// The `model_type` of the mockups and videos of a delivery, which `review::evidence` serves.
pub const DELIVERY_MEDIA: &str = r"App\Modules\Review\Models\Delivery";

/// Every owner class `Media::in_workspace` scopes: what `media::files` accepts from a `Mediable`.
/// `tests/issues_core.rs`' `the_accepted_media_owner_classes_are_the_ones_the_door_scopes` fails when the two differ.
pub const MEDIA_OWNERS: [&str; 4] = [
    ISSUE_RESOURCE_MEDIA,
    PROJECT_RESOURCE_MEDIA,
    CYCLE_RESOURCE_MEDIA,
    DELIVERY_MEDIA,
];

/// A file of spatie/laravel-medialibrary (`media`). The table has no foreign key and its owner is
/// polymorphic (`model_type`, `model_id`), so no reference can be declared: a media row is in a
/// workspace when its owner is, and the owner types are listed one by one in `in_workspace`. A row
/// of any other type matches nothing (fail closed): it is invisible and cannot be created.
#[model(table = "media")]
pub struct Media {
    pub id: u64,
    pub model_type: String,
    pub model_id: u64,
    pub uuid: Option<String>,
    pub collection_name: String,
    pub name: String,
    pub file_name: String,
    pub mime_type: Option<String>,
    pub disk: String,
    pub conversions_disk: Option<String>,
    pub size: u64,
    pub manipulations: serde_json::Value,
    pub custom_properties: serde_json::Value,
    pub generated_conversions: serde_json::Value,
    pub responsive_images: serde_json::Value,
    pub order_column: Option<u32>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
}

impl WorkspaceOwned for Media {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[];
    // A file never moves to another owner.
    const IMMUTABLE: &'static [&'static str] = &[Media::model_type.name(), Media::model_id.name()];

    fn in_workspace(workspace_id: u64) -> Condition {
        (Media::model_type.eq(ISSUE_RESOURCE_MEDIA)
            & owned_through::<Self, IssueResource>(Media::model_id, workspace_id))
            | (Media::model_type.eq(PROJECT_RESOURCE_MEDIA)
                & owned_through::<Self, ProjectResource>(Media::model_id, workspace_id))
            | (Media::model_type.eq(CYCLE_RESOURCE_MEDIA)
                & owned_through::<Self, CycleResource>(Media::model_id, workspace_id))
            | (Media::model_type.eq(DELIVERY_MEDIA) & owned_through::<Self, Delivery>(Media::model_id, workspace_id))
    }
}

/// The owner decides the workspace: pass `model_id` (the type defaults to an issue resource's).
#[factory(Media)]
pub struct MediaFactory;

impl MediaFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Media> {
        create!(Media {
            model_type: ISSUE_RESOURCE_MEDIA,
            uuid: fake.uuid().to_string(),
            collection_name: "attachment",
            name: "document",
            file_name: "document.pdf",
            mime_type: "application/pdf",
            disk: "local",
            conversions_disk: "local",
            size: 1024_u64,
            manipulations: serde_json::json!([]),
            custom_properties: serde_json::json!([]),
            generated_conversions: serde_json::json!([]),
            responsive_images: serde_json::json!([]),
            ..
        })
    }
}

/// The `{kind}` of each owner class in `/files/{kind}/{id}`.
const KINDS: [(&str, &str); 3] = [
    ("issue", ISSUE_RESOURCE_MEDIA),
    ("project", PROJECT_RESOURCE_MEDIA),
    ("cycle", CYCLE_RESOURCE_MEDIA),
];

/// The class of the resources `kind` names in a file's URL.
pub fn owner_class(kind: &str) -> Option<&'static str> {
    KINDS.iter().find(|(name, _)| *name == kind).map(|(_, class)| *class)
}

/// Where the UI downloads the file from: `{APP_URL}/files/{kind}/{resource id}`. `None` for an owner
/// class that has no such route.
pub fn url(media: &Media) -> Option<String> {
    let (kind, _) = KINDS.iter().find(|(_, class)| *class == media.model_type)?;
    let app_url = &laravel::config().app.url;

    Some(format!(
        "{}/files/{kind}/{}",
        app_url.trim_end_matches('/'),
        media.model_id
    ))
}

/// PHP's `rawurlencode`: every byte but `A-Z a-z 0-9 - _ . ~` as `%XX` (upper case).
pub fn rawurlencode(segment: &str) -> String {
    segment
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}
