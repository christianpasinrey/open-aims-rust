//! The mockups and videos of a delivery: only what a browser shows without running anything, told
//! by the bytes and never by what the client says, so they can be served inline.

use std::collections::HashMap;

use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::storage;
use laravel::validation::invalid;
use serde_json::{Value, json};

use super::models::Delivery;
use crate::core::portal::delivery_file;
use crate::core::workspace::{CurrentWorkspace, Reads};
use crate::http::route_id::route_id_or_404;
use crate::models::User;
use crate::modules::media::files::{self, Attached, Mediable, classify_file, path_of};
use crate::modules::media::models::{DELIVERY_MEDIA, Media};

/// Said again, in kilobytes, by [`EvidenceForm`].
pub const MAX_MB: usize = 200;
const MOST_FILES: u64 = 20;
const COLLECTION: &str = "evidence";
const TYPES: [&str; 7] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "video/mp4",
    "video/webm",
    "video/quicktime",
];

impl Mediable for Delivery {
    const MORPH_CLASS: &'static str = DELIVERY_MEDIA;

    fn media_owner_id(&self) -> u64 {
        self.id
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct EvidenceForm {
    #[validate(required, file, max_kilobytes(204800))]
    pub file: UploadedFile,
    #[validate(max_length(200))]
    pub caption: Option<String>,
}

pub async fn attach(ws: &CurrentWorkspace, delivery: &Delivery, form: &EvidenceForm) -> laravel::Result<Media> {
    let mime = classify_file(&form.file).await?.mime_type;
    if !TYPES.contains(&mime.as_str()) {
        invalid!(file => laravel::lang::get!("Only images (png, jpg, webp, gif) or videos (mp4, webm, mov)."));
    }
    let caption = form.caption.as_deref().map(str::trim).filter(|text| !text.is_empty());
    let kind = mime.split('/').next().unwrap_or_default();
    files::transaction(async |written| {
        let delivery = ws.lock(delivery).await?;
        let had = ws
            .query::<Media>()
            .filter(Media::model_type.eq(DELIVERY_MEDIA) & Media::model_id.eq(delivery.id))
            .count()
            .await?;
        if had >= MOST_FILES {
            invalid!(file => laravel::lang::get!("A delivery takes at most :count files.", count = MOST_FILES));
        }
        let attached = Attached {
            collection: COLLECTION,
            name: caption
                .unwrap_or_else(|| form.file.client_name())
                .chars()
                .take(200)
                .collect(),
            properties: json!({ "mime": mime, "kind": kind }),
            order: u32::try_from(had + 1).unwrap_or(u32::MAX),
        };
        files::attach_as(ws, &delivery, &form.file, attached, written).await
    })
    .await
}

/// What the pages show of each delivery's files, by delivery.
pub async fn media_of(reads: &Reads, delivery_ids: Vec<u64>) -> laravel::Result<HashMap<u64, Vec<Value>>> {
    let rows = reads
        .query::<Media>()
        .filter(Media::model_type.eq(DELIVERY_MEDIA) & Media::model_id.is_in(delivery_ids))
        .order_by(Media::order_column)
        .order_by(Media::id)
        .get()
        .await?;
    let mut by_delivery: HashMap<u64, Vec<Value>> = HashMap::new();
    for media in rows {
        by_delivery.entry(media.model_id).or_default().push(json!({
            "id": media.id,
            "kind": media.custom_properties["kind"].as_str().unwrap_or("image"),
            "name": media.name,
            "url": path(&media),
            "size": media.size,
        }));
    }
    Ok(by_delivery)
}

/// The delivery goes in the address: it is what tells the workspace.
pub fn path(media: &Media) -> String {
    format!("/review/media/{}/{}", media.model_id, media.id)
}

/// `GET /review/media/{delivery}/{media}`, for the team and, once shared, for the client's contacts.
/// Ranges are answered, which Safari needs to play a video.
pub async fn show(
    user: Authenticated<User>,
    Params((delivery, media)): Params<(String, String)>,
) -> laravel::Result<Response> {
    let not_found = || laravel::abort(404);
    let delivery = route_id_or_404(&delivery)?.ok_or_else(not_found)?;
    let media = route_id_or_404(&media)?.ok_or_else(not_found)?;
    let media = delivery_file(&user, delivery, media).await?.ok_or_else(not_found)?;
    let mime = media
        .mime_type
        .as_deref()
        .filter(|mime| TYPES.contains(mime))
        .ok_or_else(not_found)?;

    Ok(storage::disk(&media.disk)?
        .response(&path_of(&media))?
        .content_type(mime)
        .into_response()
        .with_header("x-content-type-options", "nosniff")
        .with_header("content-security-policy", "sandbox")
        .with_header("cache-control", "private, max-age=3600"))
}
