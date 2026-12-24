//! What spatie/laravel-medialibrary does for PHP's resources (`IssueResource` today; the project and
//! cycle resources implement [`Mediable`] too): a `media` row in the `attachment` collection and the
//! file under `{media.id}/{file_name}` on the private disk
//! (PHP kept them on the public one; ruling D126).
//!
//! The stored name is generated (40 random characters and an extension chosen from the file's
//! contents), never derived from what the client called the file; the client's name is only
//! metadata (`media.name`). Browser-executable content gets a neutral extension (decision D10).

use std::borrow::Cow;
use std::path::Path;
use std::sync::Mutex;

use laravel::db;
use laravel::http::UploadedFile;
use laravel::model::Fill;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::cycles::models::CycleResource;
use crate::modules::issues::models::IssueResource;
use crate::modules::media::models::{
    CYCLE_RESOURCE_MEDIA, ISSUE_RESOURCE_MEDIA, MEDIA_OWNERS, Media, PROJECT_RESOURCE_MEDIA,
};
use crate::modules::projects::models::ProjectResource;

// The limits of every route that takes an upload (issue, project and cycle resources), so they cannot drift.
/// PHP accepts a file of 25 MB (`max:25600`); the framework's own limit for a form is 16 MB.
pub const UPLOAD_LIMIT_MB: usize = 26;

/// The framework's 30 s handler timeout also covers reading the body, which a client on a slow
/// uplink needs minutes for (26 MB at 1 Mbit/s is about 3.5 minutes). Only the three resource upload
/// routes (issue, project, cycle) get more. The framework offers no way to read a route's middleware
/// back, so no test can see this line: `a_request_dropped_after_the_file_was_written_leaves_no_file`
/// shows that a route's `Timeout` drops the handler, and the number is pinned by this comment and
/// framework-notes.
pub const UPLOAD_TIMEOUT_SECONDS: i64 = 300;

/// The private disk: a file is only served by `media::handlers::show`.
pub const DISK: &str = "local";
pub const ATTACHMENT: &str = "attachment";

const SNIFFED: usize = 8192;
const NEUTRAL_EXTENSION: &str = "bin";
const NEUTRAL_TYPE: &str = "application/octet-stream";
/// Extensions a browser may run or render with script from the app's own origin.
const EXECUTABLE: [&str; 8] = ["html", "htm", "xhtml", "shtml", "svg", "xml", "js", "mjs"];
/// Text that starts a page or a script whatever the file is called.
const MARKUP: [&str; 6] = ["<!doctype html", "<html", "<svg", "<?xml", "<script", "<iframe"];

/// A model that owns media rows: PHP's `HasMedia`, whose class name is the rows' `model_type`.
/// `Media::in_workspace` and `MEDIA_OWNERS` must list the same class: [`attach`] and
/// [`delete_media_of`] refuse any other, since the door could never find its rows and a delete would
/// silently leave them and their files behind.
pub trait Mediable {
    const MORPH_CLASS: &'static str;

    fn media_owner_id(&self) -> u64;
}

impl Mediable for IssueResource {
    const MORPH_CLASS: &'static str = ISSUE_RESOURCE_MEDIA;

    fn media_owner_id(&self) -> u64 {
        self.id
    }
}

impl Mediable for ProjectResource {
    const MORPH_CLASS: &'static str = PROJECT_RESOURCE_MEDIA;

    fn media_owner_id(&self) -> u64 {
        self.id
    }
}

impl Mediable for CycleResource {
    const MORPH_CLASS: &'static str = CYCLE_RESOURCE_MEDIA;

    fn media_owner_id(&self) -> u64 {
        self.id
    }
}

/// How a file is stored: the extension of its stored name and the `mime_type` of its media row.
#[derive(Debug, PartialEq, Eq)]
pub struct Classified {
    pub extension: Option<String>,
    pub mime_type: String,
}

impl Classified {
    fn of(extension: &str, mime_type: &str) -> Self {
        Self {
            extension: Some(extension.to_owned()),
            mime_type: mime_type.to_owned(),
        }
    }

    fn neutral() -> Self {
        Self::of(NEUTRAL_EXTENSION, NEUTRAL_TYPE)
    }
}

/// PHP's `hashName()` extension (finfo over the contents) and `mime_content_type`, as far as the
/// framework's byte detection and a text check reproduce them, except that executable content is
/// stored as `bin` and `application/octet-stream`. `head` is the start of the file.
pub fn classify(head: &[u8], size: u64, detected: Option<(&str, &str)>) -> Classified {
    if let Some((extension, mime_type)) = detected {
        return if EXECUTABLE.contains(&extension) {
            Classified::neutral()
        } else {
            Classified::of(extension, mime_type)
        };
    }
    if size == 0 {
        return Classified {
            extension: None,
            mime_type: "application/x-empty".to_owned(),
        };
    }
    let Some(text) = text_of(head) else {
        return Classified::neutral();
    };
    let lower = text.trim_start().to_ascii_lowercase();
    if MARKUP.iter().any(|start| lower.contains(start)) {
        return Classified::neutral();
    }
    if looks_like_csv(&text) {
        Classified::of("csv", "text/csv")
    } else {
        Classified::of("txt", "text/plain")
    }
}

/// The text of `head`, unless it has a NUL (a UTF-8 character cut by the end of `head` is fine).
/// Bytes that are not UTF-8 are read as a single-byte text (Latin-1 or Windows-1252, libmagic's
/// "ISO-8859 text" and "Non-ISO extended-ASCII text", which PHP stores as `txt`/`csv`), unless they
/// hold a control character such text never has; then the file is binary.
fn text_of(head: &[u8]) -> Option<Cow<'_, str>> {
    if head.contains(&0) {
        return None;
    }
    match std::str::from_utf8(head) {
        Ok(text) => Some(Cow::Borrowed(text)),
        Err(error) if error.error_len().is_none() => std::str::from_utf8(&head[..error.valid_up_to()])
            .ok()
            .map(Cow::Borrowed),
        Err(_) if head.iter().all(|byte| single_byte_text(*byte)) => {
            Some(Cow::Owned(head.iter().map(|byte| char::from(*byte)).collect()))
        }
        Err(_) => None,
    }
}

/// libmagic's text characters for a single-byte encoding: printable ASCII, the high half, the
/// controls `\a \b \t \n \v \f \r` and escape.
fn single_byte_text(byte: u8) -> bool {
    (byte >= 0x20 && byte != 0x7f) || matches!(byte, 0x07..=0x0d | 0x1b)
}

/// At least two lines with the same number of commas, and at least one.
fn looks_like_csv(text: &str) -> bool {
    let mut counts = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.matches(',').count());
    let Some(first) = counts.next() else {
        return false;
    };
    first > 0 && counts.clone().next().is_some() && counts.all(|count| count == first)
}

pub async fn classify_file(file: &UploadedFile) -> laravel::Result<Classified> {
    let mut head = Vec::with_capacity(SNIFFED);
    tokio::fs::File::open(file.path())
        .await?
        .take(SNIFFED as u64)
        .read_to_end(&mut head)
        .await?;
    let detected = file.extension().zip(file.content_type());
    Ok(classify(&head, file.size(), detected))
}

#[derive(Fill)]
#[fills(Media)]
struct NewMedia {
    model_type: String,
    model_id: u64,
    uuid: Option<String>,
    collection_name: String,
    name: String,
    file_name: String,
    mime_type: Option<String>,
    disk: String,
    conversions_disk: Option<String>,
    size: u64,
    manipulations: Value,
    custom_properties: Value,
    generated_conversions: Value,
    responsive_images: Value,
    order_column: Option<u32>,
}

/// The files a transaction writes, and the guard that removes them unless it commits.
///
/// A path is recorded before the file is written. The guard removes the files when the transaction
/// fails ([`Written::discard`]) and also when the request's future is dropped before the end (a
/// timeout, a client that disconnects, a panic): `Drop` cannot await, so it hands the paths to a task
/// that was spawned, with the request's context, when the guard was made. [`Written::disarm`] after a
/// successful commit keeps the files. The paths are the ones this module generated (`{media id}/{random
/// name}`), never anything the client sent.
pub struct Written {
    paths: Mutex<Vec<String>>,
    cleaner: Mutex<Option<tokio::sync::oneshot::Sender<Vec<String>>>>,
}

impl Written {
    /// Fails with a 503 while the application is shutting down: the cleanup could not be admitted.
    fn new() -> laravel::Result<Self> {
        let (cleaner, removal) = tokio::sync::oneshot::channel::<Vec<String>>();
        // Waits until the guard is dropped armed (it receives the paths) or disarmed (the sender is dropped).
        // `background`, not `spawn`: graceful shutdown waits for it, so a cleanup that is pending then is not lost.
        laravel::task::background(async move {
            if let Ok(paths) = removal.await {
                remove_paths(paths).await;
            }
            Ok(())
        })?;
        Ok(Self {
            paths: Mutex::new(Vec::new()),
            cleaner: Mutex::new(Some(cleaner)),
        })
    }

    fn record(&self, path: String) {
        self.paths
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(path);
    }

    /// Keeps the files: the transaction committed.
    pub fn disarm(&self) {
        self.cleaner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }

    /// Removes every file written, now; a failure is logged, never raised.
    pub async fn discard(&self) {
        self.disarm();
        let paths = std::mem::take(&mut *self.paths.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        remove_paths(paths).await;
    }
}

impl Drop for Written {
    fn drop(&mut self) {
        let cleaner = self
            .cleaner
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(cleaner) = cleaner {
            let paths = std::mem::take(self.paths.get_mut().unwrap_or_else(|poisoned| poisoned.into_inner()));
            let _ = cleaner.send(paths);
        }
    }
}

/// PHP's `$resource->addMedia(..)->usingFileName($upload->hashName())->usingName($original)->toMediaCollection('attachment', ..)`:
/// the row first (it gives the id), then the file at `{id}/{file_name}`. Call inside the caller's
/// transaction and `discard` `written` if it is undone.
pub async fn attach<R: Mediable>(
    ws: &CurrentWorkspace,
    resource: &R,
    file: &UploadedFile,
    written: &Written,
) -> laravel::Result<Media> {
    let attached = Attached {
        collection: ATTACHMENT,
        name: file.client_name().to_owned(),
        properties: json!([]),
        // A resource holds one file (`singleFile()`), so it is always the first of its owner.
        order: 1,
    };
    attach_as(ws, resource, file, attached, written).await
}

/// How the row of a file is written, for an owner that holds several.
pub struct Attached {
    pub collection: &'static str,
    pub name: String,
    pub properties: Value,
    pub order: u32,
}

/// [`attach`] with the row told apart.
pub async fn attach_as<R: Mediable>(
    ws: &CurrentWorkspace,
    resource: &R,
    file: &UploadedFile,
    attached: Attached,
    written: &Written,
) -> laravel::Result<Media> {
    ensure_scoped::<R>()?;
    let classified = classify_file(file).await?;
    let mut file_name = laravel::str::random(40);
    if let Some(extension) = &classified.extension {
        file_name.push('.');
        file_name.push_str(extension);
    }
    let media = ws
        .create(NewMedia {
            model_type: R::MORPH_CLASS.to_owned(),
            model_id: resource.media_owner_id(),
            uuid: Some(laravel::str::uuid().to_string()),
            collection_name: attached.collection.to_owned(),
            name: attached.name,
            file_name: file_name.clone(),
            mime_type: Some(classified.mime_type),
            disk: DISK.to_owned(),
            conversions_disk: Some(DISK.to_owned()),
            size: file.size(),
            manipulations: json!([]),
            custom_properties: attached.properties,
            generated_conversions: json!([]),
            responsive_images: json!([]),
            order_column: Some(attached.order),
        })
        .await?;
    // Recorded first: a write that fails or is cut short still leaves its directory to remove.
    written.record(path_of(&media));
    file.store_as(media.id.to_string(), &file_name).disk(DISK).await?;
    Ok(media)
}

/// Deletes the media rows of `resource` through the door and returns them. Call inside the
/// caller's transaction; once it commits, remove their files with [`remove_files`].
///
/// **Call it before deleting (or trashing) `resource`**: the rows are found through their owner,
/// so once the owner row is gone they are invisible and nothing is deleted. A class that
/// `Media::in_workspace` does not list is an error, never an empty result.
///
/// The rows are found under a trashed parent too: the project force delete names the resources of a
/// project in the trash on purpose (`ws.force_delete`, which deletes them, reaches them the same way).
pub async fn delete_media_of<R: Mediable>(ws: &CurrentWorkspace, resource: &R) -> laravel::Result<Vec<Media>> {
    ensure_scoped::<R>()?;
    let media = ws
        .query_with_trashed::<Media>()
        .filter(Media::model_type.eq(R::MORPH_CLASS) & Media::model_id.eq(resource.media_owner_id()))
        .get()
        .await?;
    for row in &media {
        ws.force_delete(row).await?;
    }
    Ok(media)
}

fn ensure_scoped<R: Mediable>() -> laravel::Result<()> {
    if MEDIA_OWNERS.contains(&R::MORPH_CLASS) {
        Ok(())
    } else {
        Err(laravel::Error::msg(format!(
            "media owner class `{}` is not listed in Media::in_workspace",
            R::MORPH_CLASS
        )))
    }
}

/// The path of a media row's file on its disk: `{id}/{file_name}`.
pub fn path_of(media: &Media) -> String {
    format!("{}/{}", media.id, media.file_name)
}

/// The files of media rows that are already deleted. A file that cannot be removed is logged: the
/// rows are gone and the request has succeeded.
pub async fn remove_files(media: &[Media]) {
    remove_paths(media.iter().map(path_of).collect()).await;
}

async fn remove_paths(paths: Vec<String>) {
    for path in paths {
        let removed = async {
            laravel::storage::disk(DISK)?.delete(&path).await?;
            // The directory `{id}` is the media's own; it is empty now.
            if let Some(directory) = Path::new(&path).parent().and_then(Path::to_str) {
                laravel::storage::disk(DISK)?.delete_directory(directory).await?;
            }
            Ok::<_, laravel::Error>(())
        }
        .await;
        if let Err(error) = removed {
            tracing::warn!(%path, %error, "could not remove a stored file");
        }
    }
}

/// Runs `work` in one transaction; the files it wrote stay only if the transaction commits. When it
/// fails, or this future is dropped before it ends, they are removed.
///
/// It must be the outermost transaction: inside another one, the guard is disarmed when this one
/// ends, and a rollback of the outer one would leave the files.
pub async fn transaction<T>(work: impl AsyncFnOnce(&Written) -> laravel::Result<T>) -> laravel::Result<T> {
    let written = Written::new()?;
    let result = db::transaction(async |_| work(&written).await).await;
    match &result {
        Ok(_) => written.disarm(),
        Err(_) => written.discard().await,
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(content: &str) -> Classified {
        classify(content.as_bytes(), content.len() as u64, None)
    }

    #[test]
    fn plain_text_is_txt_and_a_table_is_csv() {
        assert_eq!(text("hello\nworld\n"), Classified::of("txt", "text/plain"));
        assert_eq!(text("id,name\n1,Ada\n2,Ben\n"), Classified::of("csv", "text/csv"));
        assert_eq!(text("one, two\nthree\n"), Classified::of("txt", "text/plain"));
    }

    #[test]
    fn markup_and_scripts_never_keep_an_executable_extension() {
        for content in [
            "<!doctype html><html></html>",
            "  <HTML><body>",
            "<svg xmlns='http://www.w3.org/2000/svg'/>",
            "<?xml version='1.0'?><root/>",
            "plain text first\n<script>alert(1)</script>",
        ] {
            assert_eq!(text(content), Classified::neutral(), "{content}");
        }
        for extension in EXECUTABLE {
            assert_eq!(
                classify(b"x", 1, Some((extension, "text/whatever"))),
                Classified::neutral(),
                "{extension}"
            );
        }
        assert_eq!(
            classify(b"%PDF", 4, Some(("pdf", "application/pdf"))),
            Classified::of("pdf", "application/pdf")
        );
    }

    /// PHP's finfo calls Windows-1252 text `text/plain` (a table `text/csv`): fixture cases
    /// `file_windows_1252_text` and `file_windows_1252_csv`.
    #[test]
    fn single_byte_text_is_text() {
        let latin = b"Caf\xe9 cr\xe8me\n";
        assert_eq!(
            classify(latin, latin.len() as u64, None),
            Classified::of("txt", "text/plain")
        );
        let table = b"id,name\n1,Jos\xe9\n2,Ren\xe9e\n";
        assert_eq!(
            classify(table, table.len() as u64, None),
            Classified::of("csv", "text/csv")
        );
        assert_eq!(classify(b"\xff\xfe\x01\x02", 4, None), Classified::neutral());
    }

    #[test]
    fn binary_and_empty_files() {
        assert_eq!(classify(b"\x00\x01binary", 8, None), Classified::neutral());
        assert_eq!(
            classify(b"", 0, None),
            Classified {
                extension: None,
                mime_type: "application/x-empty".to_owned()
            }
        );
    }
}
