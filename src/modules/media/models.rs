use laravel::db::Condition;
use laravel::model::{Column, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::cycles::models::CycleResource;
use crate::modules::issues::models::IssueResource;
use crate::modules::projects::models::ProjectResource;

/// The `model_type` spatie/laravel-medialibrary stores for an issue resource's file. PHP has no morph
/// map, so it is the class name, byte for byte. A new mediable model must be added here, to
/// `Media::in_workspace` and to the door's `force_delete` check of polymorphic dependants.
pub const ISSUE_RESOURCE_MEDIA: &str = r"App\Modules\Issues\Models\IssueResource";
/// The `model_type` of a project resource's file.
pub const PROJECT_RESOURCE_MEDIA: &str = r"App\Modules\Projects\Models\ProjectResource";
/// The `model_type` of a cycle resource's file.
pub const CYCLE_RESOURCE_MEDIA: &str = r"App\Modules\Cycles\Models\CycleResource";

/// Every owner class `Media::in_workspace` scopes: what `media::files` accepts from a `Mediable`.
/// `tests/issues_core.rs`' `the_accepted_media_owner_classes_are_the_ones_the_door_scopes` fails when the two differ.
pub const MEDIA_OWNERS: [&str; 3] = [ISSUE_RESOURCE_MEDIA, PROJECT_RESOURCE_MEDIA, CYCLE_RESOURCE_MEDIA];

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
            disk: "public",
            conversions_disk: "public",
            size: 1024_u64,
            manipulations: serde_json::json!([]),
            custom_properties: serde_json::json!([]),
            generated_conversions: serde_json::json!([]),
            responsive_images: serde_json::json!([]),
            ..
        })
    }
}

/// PHP's `$media->getFullUrl()` for a file on the `public` disk: `{APP_URL}/storage/{id}/{file_name}`,
/// each path segment `rawurlencode`d (medialibrary's `DefaultPathGenerator` with no `MEDIA_PREFIX`,
/// and its `DefaultUrlGenerator` on a local disk whose `url` is `APP_URL/storage`). A file on any
/// other disk is an error: its URL is not this one (PHP stores every issue file on `public`).
pub fn url(media: &Media) -> laravel::Result<String> {
    if media.disk != "public" {
        return Err(laravel::Error::msg(format!(
            "media #{} is on the `{}` disk; only `public` has a URL here",
            media.id, media.disk
        )));
    }
    Ok(url_for(&laravel::config().app.url, media.id, &media.file_name))
}

/// [`url`] from its parts, for tests: `app_url`, the media's id and its `file_name`.
pub fn url_for(app_url: &str, id: u64, file_name: &str) -> String {
    let file = file_name.split('/').map(rawurlencode).collect::<Vec<_>>().join("/");
    format!("{}/storage/{id}/{file}", app_url.trim_end_matches('/'))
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

#[cfg(test)]
mod tests {
    use super::url_for;

    #[test]
    fn the_url_is_phps_get_full_url_on_the_public_disk() {
        assert_eq!(
            url_for("https://aims.example/", 42, "Informe final (v2).pdf"),
            "https://aims.example/storage/42/Informe%20final%20%28v2%29.pdf"
        );
        assert_eq!(
            url_for("http://localhost", 7, "año_ñ~x-y.txt"),
            "http://localhost/storage/7/a%C3%B1o_%C3%B1~x-y.txt"
        );
    }
}
