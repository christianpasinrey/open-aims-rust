//! Task 2.4: adding and removing the resources of an issue (links and uploaded files), replayed
//! against what the PHP app answered and left behind (`issues-resources.json`, from
//! `tools/reference/sections/p2-4-issues-resources.php`): the HTTP answer of every case, the
//! `issue_resources`, `media` and `issue_activities` rows it wrote, and the files on the `public` disk.
//!
//! Where the port deliberately differs, `deviation` says how, and the case is checked against that
//! instead (docs/framework-notes.md, "Task 2.4").

mod support;

use std::collections::HashMap;

use app::models::User;
use app::modules::issues::models::{IssueActivity, IssueResource};
use app::modules::media::files::path_of;
use app::modules::media::models::Media;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage::{self, FakeDisk};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::join;
use support::php_dump::{DumpWorkspace, php_dump_dataset};

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear")])
        .create()
}

struct World {
    a: DumpWorkspace,
    b: DumpWorkspace,
    gus: User,
    disk: FakeDisk,
}

impl World {
    async fn new(app: &Application) -> laravel::Result<Self> {
        let disk = storage::fake("local")?;
        let (a, b) = php_dump_dataset(app).await?;
        let gus = create!(User::factory() {
            name: "Gus Example",
            email: "p24-gus@example.test",
            email_verified_at: laravel::now(),
        })
        .await?;
        join(&a.workspace, &gus, "guest").await?;
        Ok(Self { a, b, gus, disk })
    }

    fn user(&self, who: &str) -> &User {
        match who {
            "ada" => &self.a.user,
            "ben" => &self.b.user,
            "gus" => &self.gus,
            other => panic!("no user {other}"),
        }
    }

    /// `ENG-1` of the dump is the dataset's first issue of Alpha Lab, `OPS-1` Beta Works'.
    fn identifier_of(&self, issue_id: u64) -> String {
        for (key, workspace) in [("ENG", &self.a), ("OPS", &self.b)] {
            if let Some(index) = workspace.issues.iter().position(|issue| issue.id == issue_id) {
                return format!("{key}-{}", index + 1);
            }
        }
        panic!("issue {issue_id} is in neither workspace");
    }

    /// The dump's `@email` of a user: its own users carry a `p24-` prefix, Ada and Ben of the shared
    /// dataset are the same people.
    async fn email_of(&self, id: Option<u64>) -> laravel::Result<Value> {
        let Some(id) = id else { return Ok(Value::Null) };
        let email = User::find_or_fail(id).await?.email;
        Ok(json!(match email.as_str() {
            "ada@example.test" => "p24-ada@example.test".to_owned(),
            "ben@example.test" => "p24-ben@example.test".to_owned(),
            _ => email,
        }))
    }
}

fn fixture() -> Vec<Value> {
    let path = format!(
        "{}/tests/fixtures/php/issues-resources.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture exists")).expect("valid JSON")
}

fn bytes_of(file: &Value) -> Vec<u8> {
    use base64::Engine as _;
    match file["zeros"].as_u64() {
        Some(size) => vec![0; usize::try_from(size).unwrap()],
        None => base64::engine::general_purpose::STANDARD
            .decode(file["content_b64"].as_str().unwrap())
            .unwrap(),
    }
}

/// The `{made:name}` of a URI: the resource the case of that name created.
fn resolve_uri(uri: &str, made: &HashMap<String, u64>) -> String {
    let Some(start) = uri.find("{made:") else {
        return uri.to_owned();
    };
    let end = uri[start..].find('}').unwrap() + start;
    let name = &uri[start + 6..end];
    format!("{}{}{}", &uri[..start], made[name], &uri[end + 1..])
}

/// Fields as a form sends them: a list is `name[0]`, `name[1]`.
fn form_fields(fields: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (key, value) in fields.as_object().into_iter().flatten() {
        match value {
            Value::String(text) => out.push((key.clone(), text.clone())),
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    out.push((format!("{key}[{index}]"), item.as_str().unwrap().to_owned()));
                }
            }
            other => panic!("unexpected field {other}"),
        }
    }
    out
}

async fn send(app: &Application, world: &World, case: &Value, made: &HashMap<String, u64>) -> TestResponse {
    app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
    let uri = resolve_uri(case["uri"].as_str().unwrap(), made);
    let user = world.user(case["as"].as_str().unwrap());
    let request = match case["method"].as_str().unwrap() {
        "POST" => app.post(&uri),
        "DELETE" => app.delete(&uri),
        other => panic!("no {other}"),
    }
    .acting_as(user)
    .from(&referer(&uri));

    if let Some(file) = case.get("file") {
        let attachment = Attachment::from_data(bytes_of(file), file["client_name"].as_str().unwrap());
        return request
            .attach("file", attachment)
            .form(form_fields(&case["fields"]))
            .header("accept", "application/json")
            .await;
    }
    let request = match case["fields"].as_object() {
        Some(fields) if !fields.is_empty() => request.json(case["fields"].clone()),
        _ => request,
    };
    request.header("accept", "application/json").await
}

/// What the replayed requests can change, by id.
#[derive(Clone)]
struct Rows {
    resources: Vec<IssueResource>,
    media: Vec<Media>,
    activities: Vec<IssueActivity>,
}

async fn rows() -> laravel::Result<Rows> {
    Ok(Rows {
        resources: IssueResource::query().order_by(IssueResource::id).get().await?,
        media: Media::query().order_by(Media::id).get().await?,
        activities: IssueActivity::query().order_by(IssueActivity::id).get().await?,
    })
}

fn path_of_location(location: &str) -> String {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]).to_owned(),
        None => location.to_owned(),
    }
}

/// `<hash>.pdf` for a stored name of 40 random characters and an extension.
fn hash_name(file_name: &str) -> String {
    let (stem, extension) = file_name.split_once('.').map_or((file_name, ""), |(s, e)| (s, e));
    assert_eq!(stem.len(), 40, "the stored name starts with 40 characters: {file_name}");
    assert!(stem.chars().all(|c| c.is_ascii_alphanumeric()), "{file_name}");
    if extension.is_empty() {
        "<hash>".to_owned()
    } else {
        format!("<hash>.{extension}")
    }
}

fn blind(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| {
                    let hide = item.is_u64() && (key == "id" || key.ends_with("_id"));
                    (key.clone(), if hide { json!("<id>") } else { blind(item) })
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// How the port differs from PHP in a case, or `None` when it answers and writes the same.
enum Deviation {
    /// PHP stores the file under an executable extension and type; the port stores `bin`.
    Neutral,
    /// PHP answers this with another status; the port refuses with a 422 on `field`.
    Refused { field: &'static str, message: &'static str },
    /// PHP fails with a 500 on medialibrary's own 10 MiB limit; the port stores the file.
    PhpFailsStored,
    /// PHP's finfo type of this file is not one the framework's detection reproduces.
    Text {
        extension: &'static str,
        mime: &'static str,
    },
    /// PHP's 500 on a name over the column; the port cuts the display name to 200 characters.
    CutName,
}

fn deviation(name: &str) -> Option<Deviation> {
    use Deviation::*;
    match name {
        "file_html" | "file_svg" | "file_svg_bare" | "file_xml" => Some(Neutral),
        "link_url_ftp" => Some(Refused {
            field: "url",
            message: "The url field must be a valid URL.",
        }),
        "file_11mb" | "file_exactly_25600_kb" => Some(PhpFailsStored),
        "file_php_content" => Some(Text {
            extension: "txt",
            mime: "text/plain",
        }),
        "file_original_name_246_chars_without_a_display_name" => Some(CutName),
        _ => None,
    }
}

fn assert_answer(name: &str, response: &TestResponse, case: &Value) {
    let status = case["status"].as_u64().unwrap();
    assert_eq!(u64::from(response.status().as_u16()), status, "{name}: status");
    if status == 302 {
        assert_eq!(
            path_of_location(response.header("location").unwrap_or_default()),
            path_of_location(case["location"].as_str().unwrap()),
            "{name}: where it goes back to"
        );
        return;
    }
    let expected = &case["response"];
    let actual = response.json();
    // The framework's own "route not found" text is not PHP's.
    if expected["message"]
        .as_str()
        .is_some_and(|m| m.starts_with("The route "))
    {
        return;
    }
    assert_eq!(actual["message"], expected["message"], "{name}: message");
    if expected.get("errors").is_some() {
        assert_eq!(
            serde_json::to_string(&actual["errors"]).unwrap(),
            serde_json::to_string(&expected["errors"]).unwrap(),
            "{name}: errors, in PHP's order"
        );
    }
}

#[laravel::test(app = app_named_like_php)]
async fn the_resource_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mut made: HashMap<String, u64> = HashMap::new();

    for case in fixture() {
        let name = case["name"].as_str().unwrap();
        let before = rows().await?;
        let response = send(&app, &world, &case, &made).await;
        let after = rows().await?;

        let deviation = deviation(name);
        match &deviation {
            Some(Deviation::Refused { field, message }) => {
                assert_eq!(response.status().as_u16(), 422, "{name}: status");
                assert_eq!(response.json()["errors"][field][0], json!(message), "{name}");
                assert_eq!(after.resources.len(), before.resources.len(), "{name}: nothing written");
                continue;
            }
            Some(Deviation::PhpFailsStored) | Some(Deviation::CutName) => {
                assert_eq!(response.status().as_u16(), 302, "{name}: the port stores it");
            }
            _ => assert_answer(name, &response, &case),
        }

        let new_resources: Vec<_> = after
            .resources
            .iter()
            .filter(|row| before.resources.iter().all(|old| old.id != row.id))
            .collect();
        let new_media: Vec<_> = after
            .media
            .iter()
            .filter(|row| before.media.iter().all(|old| old.id != row.id))
            .collect();
        let new_activities: Vec<_> = after
            .activities
            .iter()
            .filter(|row| before.activities.iter().all(|old| old.id != row.id))
            .collect();
        let gone_resources: Vec<_> = before
            .resources
            .iter()
            .filter(|row| after.resources.iter().all(|new| new.id != row.id))
            .collect();
        let gone_media: Vec<_> = before
            .media
            .iter()
            .filter(|row| after.media.iter().all(|new| new.id != row.id))
            .collect();

        if let Some(row) = new_resources.last() {
            made.insert(name.to_owned(), row.id);
        }
        let at = case["at"].as_str().unwrap();

        if matches!(deviation, Some(Deviation::PhpFailsStored) | Some(Deviation::CutName)) {
            assert_eq!((new_resources.len(), new_media.len()), (1, 1), "{name}");
            if matches!(deviation, Some(Deviation::CutName)) {
                assert_eq!(new_resources[0].name.chars().count(), 200, "{name}: cut to the column");
            }
            world.disk.assert_exists(&path_of(new_media[0])).await;
            continue;
        }

        // The resource rows.
        let mut resources = Vec::new();
        for row in &new_resources {
            resources.push(json!({
                "issue": world.identifier_of(row.issue_id),
                "type": row.kind,
                "is_plan": row.is_plan,
                "name": row.name,
                "url": row.url,
                "created_by": world.email_of(row.created_by_user_id).await?,
                "created_at": at,
                "updated_at": at,
            }));
        }
        assert_eq!(json!(resources), case["resources_added"], "{name}: resources added");
        let removed: Vec<_> = gone_resources
            .iter()
            .map(|row| json!({ "issue": world.identifier_of(row.issue_id), "type": row.kind, "name": row.name }))
            .collect();
        let expected_removed: Vec<_> = case["resources_removed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| json!({ "issue": row["issue"], "type": row["type"], "name": row["name"] }))
            .collect();
        assert_eq!(removed, expected_removed, "{name}: resources removed");

        // The media rows and their files.
        let mut media = Vec::new();
        for row in &new_media {
            let stored = world.disk.exists(&path_of(row)).await?;
            let row_json = json!({
                "model_type": row.model_type,
                "uuid_is_v4": row.uuid.as_deref().is_some_and(|uuid| uuid.as_bytes()[14] == b'4'),
                "collection_name": row.collection_name,
                "name": row.name,
                "file_name": hash_name(&row.file_name),
                "file_name_hash_is_40_chars": true,
                "mime_type": row.mime_type,
                "disk": row.disk,
                "conversions_disk": row.conversions_disk,
                "size": row.size,
                "manipulations": row.manipulations,
                "custom_properties": row.custom_properties,
                "generated_conversions": row.generated_conversions,
                "responsive_images": row.responsive_images,
                "order_column": row.order_column,
                "created_at": at,
                "updated_at": at,
                "stored": stored,
                "stored_size": if stored { json!(world.disk.size(&path_of(row)).await?) } else { Value::Null },
            });
            media.push(row_json);
        }
        let mut expected_media: Vec<Value> = case["media_added"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let mut row = row.clone();
                for key in [
                    "manipulations",
                    "custom_properties",
                    "generated_conversions",
                    "responsive_images",
                ] {
                    row[key] = serde_json::from_str(row[key].as_str().unwrap()).unwrap();
                }
                row
            })
            .collect();
        // PHP kept attachments on the public disk (ruling D126).
        for row in &mut expected_media {
            assert_eq!(
                (&row["disk"], &row["conversions_disk"]),
                (&json!("public"), &json!("public"))
            );
            row["disk"] = json!("local");
            row["conversions_disk"] = json!("local");
        }
        // Only the stored name and type differ from PHP's in these cases, and they are pinned here.
        match &deviation {
            Some(Deviation::Neutral) => {
                let php_name = expected_media[0]["file_name"].as_str().unwrap();
                assert!(
                    [".html", ".svg", ".xml"]
                        .iter()
                        .any(|extension| php_name.ends_with(extension)),
                    "{name}: PHP keeps the executable extension"
                );
                expected_media[0]["file_name"] = json!("<hash>.bin");
                expected_media[0]["mime_type"] = json!("application/octet-stream");
            }
            Some(Deviation::Text { extension, mime }) => {
                expected_media[0]["file_name"] = json!(format!("<hash>.{extension}"));
                expected_media[0]["mime_type"] = json!(mime);
            }
            _ => {}
        }
        if media != expected_media {
            panic!(
                "{name}: the media rows differ from PHP's\nport: {}\nPHP:  {}",
                serde_json::to_string_pretty(&media).unwrap(),
                serde_json::to_string_pretty(&expected_media).unwrap()
            );
        }
        for row in &gone_media {
            assert!(
                !world.disk.exists(&path_of(row)).await?,
                "{name}: the file of a deleted resource is removed"
            );
        }
        assert_eq!(
            gone_media.len(),
            case["media_removed"].as_array().unwrap().len(),
            "{name}"
        );

        // The activity.
        let mut activities = Vec::new();
        for row in &new_activities {
            activities.push(json!({
                "issue": world.identifier_of(row.issue_id),
                "kind": row.kind,
                "payload": row.payload.as_ref().map_or(Value::Null, blind),
                "actor": world.email_of(row.actor_user_id).await?,
                "occurred_at": at,
            }));
        }
        assert_eq!(json!(activities), case["activities_added"], "{name}: activities");
    }
    Ok(())
}

// ---- Beyond PHP's fixture ----

async fn upload(app: &Application, user: &User, identifier: &str, name: &str, bytes: Vec<u8>) -> TestResponse {
    app.post(format!("/issues/{identifier}/resources"))
        .acting_as(user)
        .attach("file", Attachment::from_data(bytes, name))
        .form([("type", "file")])
        .header("accept", "application/json")
        .await
}

async fn all_files(disk: &FakeDisk) -> laravel::Result<Vec<String>> {
    use laravel::stream::TryStreamExt;
    let mut files: Vec<String> = disk.all_files("").try_collect().await?;
    files.sort();
    Ok(files)
}

/// Hard requirement, not PHP parity: whatever the client calls the file, it lands in
/// `{media id}/{generated name}` on the public disk and nowhere else.
#[laravel::test]
async fn a_client_file_name_never_reaches_the_stored_path(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    // The framework's multipart reader already keeps only what follows the last `/` or `\`, so what
    // reaches the handler is a plausible file name (`x.php`, `evil.txt`) or something odd (`..`, `CON.txt`,
    // a trailing dot or space): none of it may shape the stored name or its place.
    let hostile = [
        "../../x.php",
        "..\\..\\evil.txt",
        "/etc/passwd",
        "C:\\Windows\\system.ini",
        "C:evil.txt",
        "\\\\server\\share\\x.txt",
        "....//....//x",
        "..",
        ".",
        "a/../../b.txt",
        "%2e%2e%2fencoded.txt",
        "CON.txt",
        "NUL",
        "aux.txt",
        "evil.txt.",
        "evil.txt ",
        "evil.html",
        ".htaccess",
        "index.php",
    ];
    for (index, name) in hostile.into_iter().enumerate() {
        let response = upload(&app, &world.a.user, "ENG-1", name, b"plain text\n".to_vec()).await;
        assert_eq!(response.status().as_u16(), 302, "{name:?}");

        let media = Media::query().order_by(Media::id).get().await?;
        assert_eq!(media.len(), index + 1, "{name:?}");
        let row = media.last().unwrap();
        let (stem, extension) = row
            .file_name
            .split_once('.')
            .expect("a generated name has an extension");
        assert!(
            stem.len() == 40 && stem.chars().all(|c| c.is_ascii_alphanumeric()) && extension == "txt",
            "{name:?}: the stored name is 40 random characters and the neutral extension: {}",
            row.file_name
        );
        assert!(!name.contains(stem), "{name:?}");
        assert!(
            !row.name.contains(['/', '\\']),
            "{name:?}: the display name is only the last part: {}",
            row.name
        );
        world.disk.assert_exists(&format!("{}/{}", row.id, row.file_name)).await;
    }

    let files = all_files(&world.disk).await?;
    let media = Media::query().get().await?;
    assert_eq!(
        files.len(),
        media.len(),
        "one file per upload and nothing else: {files:?}"
    );
    for path in &files {
        let (directory, file) = path.split_once('/').expect("{id}/{name}");
        assert!(
            media
                .iter()
                .any(|row| row.id.to_string() == directory && row.file_name == file),
            "{path} belongs to a media row"
        );
        assert!(!file.contains('/'), "{path}");
    }
    Ok(())
}

/// PHP stores the client name in `media.name` (`varchar(255)`) and answers a 500 above it; the
/// message is this port's own, not Laravel's.
#[laravel::test]
async fn a_client_file_name_over_the_column_is_a_validation_error(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let name = format!("{}.txt", "n".repeat(260));
    let response = upload(&app, &world.a.user, "ENG-1", &name, b"text\n".to_vec()).await;

    assert_eq!(response.status().as_u16(), 422);
    assert_eq!(
        response.json()["errors"]["file"][0],
        json!("The file name must not be greater than 255 characters.")
    );
    assert_eq!(rows().await?.resources.len(), 0);
    assert!(all_files(&world.disk).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_body_over_the_route_limit_is_refused_before_it_is_validated(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let before = rows().await?;

    let response = app
        .post("/issues/ENG-1/resources")
        .acting_as(&world.a.user)
        .attach("file", Attachment::fake("big.bin", 30 * 1024))
        .form([("type", "file")])
        .header("accept", "application/json")
        .await;

    assert_eq!(response.status().as_u16(), 413, "30 MB is over the route's 26 MB");
    assert_eq!(rows().await?.resources.len(), before.resources.len());
    assert!(all_files(&world.disk).await?.is_empty());
    Ok(())
}

/// Decision D1: PHP checks no role here, so every member adds and removes, a guest too.
#[laravel::test]
async fn the_resource_routes_by_role_follow_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for role in ["owner", "admin", "member", "guest"] {
        let user = if role == "owner" {
            world.a.user.clone()
        } else {
            let user = User::factory().create().await?;
            join(&world.a.workspace, &user, role).await?;
            user
        };
        let link = app
            .post("/issues/ENG-1/resources")
            .acting_as(&user)
            .header("accept", "application/json")
            .json(json!({ "type": "link", "name": format!("by {role}"), "url": "https://example.test/x" }))
            .await;
        assert_eq!(link.status().as_u16(), 302, "{role}: add a link");
        let file = upload(&app, &user, "ENG-1", "notes.txt", b"hello\n".to_vec()).await;
        assert_eq!(file.status().as_u16(), 302, "{role}: add a file");

        for resource in IssueResource::query()
            .filter(IssueResource::created_by_user_id.eq(user.id))
            .get()
            .await?
        {
            let removed = app
                .delete(format!("/issues/ENG-1/resources/{}", resource.id))
                .acting_as(&user)
                .header("accept", "application/json")
                .await;
            assert_eq!(removed.status().as_u16(), 302, "{role}: remove a {}", resource.kind);
        }
    }
    assert_eq!(IssueResource::query().count().await?, 0);
    assert_eq!(Media::query().count().await?, 0);
    assert!(
        all_files(&world.disk).await?.is_empty(),
        "every file went with its resource"
    );
    Ok(())
}

#[laravel::test]
async fn deleting_a_file_resource_removes_the_row_the_media_and_the_file(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    upload(&app, &world.a.user, "ENG-1", "keep.txt", b"keep\n".to_vec()).await;
    upload(&app, &world.a.user, "ENG-1", "drop.txt", b"drop\n".to_vec()).await;
    let resources = IssueResource::query().order_by(IssueResource::id).get().await?;
    let media = Media::query().order_by(Media::id).get().await?;
    assert_eq!((resources.len(), media.len()), (2, 2));

    app.delete(format!("/issues/ENG-1/resources/{}", resources[1].id))
        .acting_as(&world.a.user)
        .header("accept", "application/json")
        .await
        .assert_redirect();

    let left = IssueResource::query().get().await?;
    assert_eq!(left.iter().map(|row| row.id).collect::<Vec<_>>(), vec![resources[0].id]);
    let left_media = Media::query().get().await?;
    assert_eq!(
        left_media.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec![media[0].id]
    );
    world.disk.assert_exists(&path_of(&media[0])).await;
    world.disk.assert_missing(&path_of(&media[1])).await;
    assert_eq!(
        all_files(&world.disk).await?,
        vec![path_of(&media[0])],
        "the other file is untouched"
    );
    Ok(())
}

/// Task 4.1 (D76): a second delete of the same resource answers `404 Resource not found.` and records
/// no second `resource_removed`. The pair is sent overlapping (both requests in flight on the test
/// harness's one connection), then once more one after the other. This pins that the resource is read
/// INSIDE the delete's transaction (the old lookup before it let both requests pass and the second
/// refused with a `403`); whether the second waits here depends on how the harness shares its
/// connection, not on InnoDB, so it does not prove the issue lock. The lock is pinned by
/// `issues_write_queries.rs::an_issue_resource_delete_locks_the_issue_first` and the real-server probe
/// `two_deletes_of_one_issue_resource_give_one_removal` (review m2). Phase 2's M8 accepted two
/// activities as PHP parity (PHP, with no lock, answers 302 twice when the requests overlap): changed,
/// recorded as a deviation.
#[laravel::test]
async fn a_second_delete_of_the_same_resource_is_not_found_and_records_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let removed = || async {
        let rows = rows().await?;
        Ok::<_, laravel::Error>(
            rows.activities
                .iter()
                .filter(|row| row.kind == "resource_removed")
                .count(),
        )
    };
    for overlapping in [true, false] {
        app.post("/issues/ENG-1/resources")
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .json(json!({ "type": "link", "name": "x", "url": "https://example.test/x" }))
            .await
            .assert_redirect();
        let resource = IssueResource::query()
            .order_by(IssueResource::id)
            .get()
            .await?
            .pop()
            .expect("the resource");
        let before = removed().await?;
        let uri = format!("/issues/ENG-1/resources/{}", resource.id);
        let send = || {
            app.delete(&uri)
                .acting_as(&world.a.user)
                .header("accept", "application/json")
        };
        let (first, second) = if overlapping {
            tokio::join!(send(), send())
        } else {
            let first = send().await;
            (first, send().await)
        };
        let mut statuses = [first.status().as_u16(), second.status().as_u16()];
        statuses.sort_unstable();
        assert_eq!(statuses, [302, 404], "overlapping: {overlapping}");
        let refused = if first.status().as_u16() == 404 {
            &first
        } else {
            &second
        };
        assert_eq!(refused.json()["message"], "Resource not found.");
        assert_eq!(
            removed().await?,
            before + 1,
            "overlapping: {overlapping}: one activity row"
        );
    }
    Ok(())
}

/// PHP's route has `whereNumber('id')`: only ASCII digits name a resource. The port read `{id}` as a
/// `u64`, whose parse also takes `+5` (task 3.5 review M-2, aligned at the Phase 3 close-out with the
/// project and cycle routes through `media::forms::route_id`). Digits past `u64` name nothing (D37).
#[laravel::test]
async fn a_resource_id_is_ascii_digits_only(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    app.post("/issues/ENG-1/resources")
        .acting_as(&world.a.user)
        .header("accept", "application/json")
        .json(json!({ "type": "link", "name": "kept", "url": "https://example.test/x" }))
        .await
        .assert_redirect();
    let resource = IssueResource::query().first().await?.expect("the link");

    let delete = |id: String| {
        app.delete(format!("/issues/ENG-1/resources/{id}"))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
    };
    for id in [
        format!("+{}", resource.id),
        format!("-{}", resource.id),
        format!("{}.0", resource.id),
        "99999999999999999999999".to_owned(),
    ] {
        let response = delete(id.clone()).await;
        assert_eq!(response.status().as_u16(), 404, "{id}");
        assert_eq!(IssueResource::query().count().await?, 1, "{id}: nothing removed");
    }
    // Leading zeros are digits: PHP's `\d+` then `(int)` names the same resource.
    delete(format!("00{}", resource.id)).await.assert_redirect();
    assert_eq!(IssueResource::query().count().await?, 0);
    Ok(())
}

/// A route that exists only in this test: it runs the media layer's own transaction (`files::attach`
/// inside `files::transaction`) and fails after the file was written, which no request to the real
/// route can make happen. `?fail=0` lets the same work commit.
mod probe {
    use app::core::workspace::CurrentWorkspace;
    use app::modules::issues::models::IssueResource;
    use app::modules::media::files;
    use laravel::http::UploadedFile;
    use laravel::model::create;
    use laravel::prelude::*;

    #[laravel::input]
    #[validate(anyone)]
    pub struct Form {
        workspace_id: u64,
        user_id: u64,
        issue_id: u64,
        fail: bool,
        #[serde(default)]
        pause: bool,
        file: UploadedFile,
    }

    pub async fn attach(Valid(form): Valid<Form>) -> laravel::Result<Redirect> {
        let workspace = app::modules::workspaces::models::Workspace::find_or_fail(form.workspace_id).await?;
        let ws = CurrentWorkspace::for_member(workspace, form.user_id)
            .await?
            .expect("a member");
        files::transaction(async |written| {
            let resource =
                create!(IssueResource::factory() { issue_id: form.issue_id, kind: "file", url: None::<String> })
                    .await?;
            files::attach(&ws, &resource, &form.file, written).await?;
            if form.fail {
                return Err(laravel::abort(500));
            }
            if form.pause {
                // Long enough for the route's timeout to drop this future after the file was written.
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            }
            Ok(())
        })
        .await?;
        Ok(Redirect::to("/"))
    }
}

fn app_with_the_probe() -> Application {
    app::testing::configure()
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.post("/p24-probe", probe::attach);
                route
                    .post("/p24-probe-slow", probe::attach)
                    .middleware(laravel::http::middleware::Timeout::after(400.milliseconds()));
            });
        })
        .create()
}

/// A request that is dropped after the file was written (a timeout here; a client disconnect or a
/// panic in the handler drop the future the same way) rolls the rows back and must not leave the file.
#[laravel::test(app = app_with_the_probe)]
async fn a_request_dropped_after_the_file_was_written_leaves_no_file(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let attempt = |uri: &'static str, pause: bool| {
        app.post(uri)
            .attach("file", Attachment::from_data("hello\n", "notes.txt"))
            .form([
                ("workspace_id", world.a.workspace.id.to_string()),
                ("user_id", world.a.user.id.to_string()),
                ("issue_id", world.a.issues[0].id.to_string()),
                ("fail", "0".to_owned()),
                ("pause", u8::from(pause).to_string()),
            ])
            .header("accept", "application/json")
    };

    let dropped = attempt("/p24-probe-slow", true).await;
    assert_eq!(
        dropped.status().as_u16(),
        503,
        "the route's timeout answered: {}",
        dropped.text()
    );
    // The removal runs on a task of its own, a moment after the future was dropped.
    let mut listed = Vec::new();
    for _ in 0..50 {
        // Listing while the removal is deleting the directory can fail: look again.
        match all_files(&world.disk).await {
            Ok(files) if files.is_empty() => {
                listed = files;
                break;
            }
            Ok(files) => listed = files,
            Err(_) => {}
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(
        listed.is_empty(),
        "no file left after the request was dropped: {listed:?}"
    );
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let after = rows().await?;
    assert_eq!((after.resources.len(), after.media.len()), (0, 0), "no rows");

    let kept = attempt("/p24-probe", false).await;
    assert_eq!(kept.status().as_u16(), 302);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        all_files(&world.disk).await?.len(),
        1,
        "a committed upload keeps its file"
    );
    assert_eq!(rows().await?.media.len(), 1);
    Ok(())
}

/// A failure after the file was written undoes the rows and removes the stored file.
#[laravel::test(app = app_with_the_probe)]
async fn a_failure_after_the_file_was_written_leaves_no_file(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let attempt = |fail: bool| {
        app.post("/p24-probe")
            .attach("file", Attachment::from_data("hello\n", "notes.txt"))
            .form([
                ("workspace_id", world.a.workspace.id.to_string()),
                ("user_id", world.a.user.id.to_string()),
                ("issue_id", world.a.issues[0].id.to_string()),
                ("fail", u8::from(fail).to_string()),
            ])
            .header("accept", "application/json")
    };

    let failed = attempt(true).await;
    assert_eq!(failed.status().as_u16(), 500);
    let after = rows().await?;
    assert_eq!(after.resources.len(), 0, "no resource row");
    assert_eq!(after.media.len(), 0, "no media row");
    assert!(
        all_files(&world.disk).await?.is_empty(),
        "no file, no directory left behind"
    );

    let kept = attempt(false).await;
    assert_eq!(kept.status().as_u16(), 302, "the same work commits when nothing fails");
    assert_eq!(all_files(&world.disk).await?.len(), 1);
    assert_eq!(rows().await?.media.len(), 1);
    Ok(())
}

/// Browser-executable content is stored under a neutral extension and served so it cannot run in
/// the app's origin: an octet stream, `nosniff`, and the framework's sandboxing policy.
#[laravel::test]
async fn an_uploaded_page_is_served_as_a_download_not_as_a_page(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for (name, content) in [
        ("plan.html", "<!doctype html><script>alert(document.domain)</script>"),
        (
            "logo.svg",
            "<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>",
        ),
        ("data.xml", "<?xml version='1.0'?><root/>"),
        ("page.html", "just text that is called html"),
    ] {
        assert_eq!(
            upload(&app, &world.a.user, "ENG-1", name, content.as_bytes().to_vec())
                .await
                .status()
                .as_u16(),
            302,
            "{name}"
        );
        let media = Media::query().order_by(Media::id).get().await?.pop().unwrap();
        let served_html = !content.starts_with("just");
        if served_html {
            assert!(media.file_name.ends_with(".bin"), "{name}: {}", media.file_name);
            assert_eq!(media.mime_type.as_deref(), Some("application/octet-stream"), "{name}");
        } else {
            assert!(
                media.file_name.ends_with(".txt"),
                "plain text keeps a text name: {}",
                media.file_name
            );
        }
        let url = app::modules::media::url(&media).expect("a resource's file has a URL");
        let served = app.get(path_of_location(&url)).acting_as(&world.a.user).await;
        assert_eq!(served.status().as_u16(), 200, "{name}: {url}");
        let content_type = served.header("content-type").unwrap_or_default().to_owned();
        assert!(
            !content_type.contains("html") && !content_type.contains("svg") && !content_type.contains("xml"),
            "{name}: served as {content_type}"
        );
        if served_html {
            assert_eq!(
                content_type, "application/octet-stream",
                "{name}: a neutralised file downloads"
            );
        }
        assert_eq!(served.header("x-content-type-options"), Some("nosniff"), "{name}");
    }
    Ok(())
}

/// The page the dump's request came from: the issue the URI names.
fn referer(uri: &str) -> String {
    let identifier = uri.trim_start_matches("/issues/").split('/').next().unwrap();
    let valid = identifier.split_once('-').is_some_and(|(key, number)| {
        !key.is_empty() && key.chars().all(|c| c.is_ascii_alphabetic()) && number.chars().all(|c| c.is_ascii_digit())
    });
    format!("/issues/{}", if valid { identifier } else { "ENG-1" })
}
