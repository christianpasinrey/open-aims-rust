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
use laravel::time::Timestamp;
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
        let disk = storage::fake("public")?;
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
    let path = format!("{}/tests/fixtures/php/issues-resources.json", env!("CARGO_MANIFEST_DIR"));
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
    Text { extension: &'static str, mime: &'static str },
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
        "file_11mb" |"file_exactly_25600_kb" => Some(PhpFailsStored),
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
    if expected["message"].as_str().is_some_and(|m| m.starts_with("The route ")) {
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
            .map(|row| {
                json!({ "issue": world.identifier_of(row.issue_id), "type": row.kind, "name": row.name })
            })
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
                for key in ["manipulations", "custom_properties", "generated_conversions", "responsive_images"] {
                    row[key] = serde_json::from_str(row[key].as_str().unwrap()).unwrap();
                }
                row
            })
            .collect();
        // Only the stored name and type differ from PHP's in these cases, and they are pinned here.
        match &deviation {
            Some(Deviation::Neutral) => {
                let php_name = expected_media[0]["file_name"].as_str().unwrap();
                assert!(
                    [".html", ".svg", ".xml"].iter().any(|extension| php_name.ends_with(extension)),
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
        assert_eq!(gone_media.len(), case["media_removed"].as_array().unwrap().len(), "{name}");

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

/// The page the dump's request came from: the issue the URI names.
fn referer(uri: &str) -> String {
    let identifier = uri.trim_start_matches("/issues/").split('/').next().unwrap();
    let valid = identifier.split_once('-').is_some_and(|(key, number)| {
        !key.is_empty() && key.chars().all(|c| c.is_ascii_alphabetic()) && number.chars().all(|c| c.is_ascii_digit())
    });
    format!("/issues/{}", if valid { identifier } else { "ENG-1" })
}

