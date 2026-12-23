//! Task 3.5: adding and removing the resources of a project and of a cycle (links and uploaded
//! files), replayed against what the PHP app answered and left behind (`projects-resources.json`
//! and `cycles-resources.json`, from `tools/reference/sections/p3-5-resources.php`): the HTTP answer
//! of every case, the resource, `media` and (projects) activity rows it wrote, and the files on the
//! `public` disk.
//!
//! The upload code is the issue resources' own (`media::files`, `media::forms`), so the tests that
//! Phase 2 wrote for it are repeated here for both owners. Where the port deliberately differs from
//! PHP, `deviation` says how (docs/framework-notes.md, "Task 2.4" and "Task 3.5").

mod support;

use std::collections::HashMap;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::media::files::path_of;
use app::modules::media::models::{CYCLE_RESOURCE_MEDIA, Media, PROJECT_RESOURCE_MEDIA};
use app::modules::projects::models::{Project, ProjectActivity, ProjectResource};
use app::modules::teams::models::Team;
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

#[derive(Clone, Copy, Debug)]
enum Owner {
    Project,
    Cycle,
}

impl Owner {
    fn fixture(self) -> &'static str {
        match self {
            Owner::Project => "projects-resources.json",
            Owner::Cycle => "cycles-resources.json",
        }
    }

    fn class(self) -> &'static str {
        match self {
            Owner::Project => PROJECT_RESOURCE_MEDIA,
            Owner::Cycle => CYCLE_RESOURCE_MEDIA,
        }
    }

    /// `POST` here adds a resource to the first owner of workspace A.
    fn route(self) -> String {
        match self {
            Owner::Project => "/projects/platform/resources".to_owned(),
            Owner::Cycle => "/cycles/1/resources?team=ENG".to_owned(),
        }
    }

    /// `DELETE` here removes resource `id` from the same owner.
    fn item(self, id: u64) -> String {
        match self {
            Owner::Project => format!("/projects/platform/resources/{id}"),
            Owner::Cycle => format!("/cycles/1/resources/{id}?team=ENG"),
        }
    }
}

struct World {
    a: DumpWorkspace,
    b: DumpWorkspace,
    gus: User,
    disk: FakeDisk,
    old: Project,
    /// Owner names as the dump writes them: a project's slug, a cycle's `KEY#number`.
    projects: HashMap<u64, String>,
    cycles: HashMap<u64, String>,
}

impl World {
    async fn new(app: &Application) -> laravel::Result<Self> {
        let disk = storage::fake("local")?;
        let (a, b) = php_dump_dataset(app).await?;
        let gus = create!(User::factory() {
            name: "Gus Example",
            email: "p35-gus@example.test",
            email_verified_at: laravel::now(),
        })
        .await?;
        join(&a.workspace, &gus, "guest").await?;

        let mut projects = HashMap::new();
        projects.insert(a.project.id, "platform".to_owned());
        projects.insert(b.project.id, "rollout".to_owned());
        let mut old = None;
        for (name, slug) in [("Website", "website"), ("Old", "old")] {
            let project = create!(Project::factory() {
                workspace: &a.workspace,
                name: name,
                slug: slug,
                creator_user_id: a.user.id,
                color: "#0ea5e9",
                icon: "rocket",
            })
            .await?;
            projects.insert(project.id, slug.to_owned());
            if slug == "old" {
                old = Some(project);
            }
        }
        let second = create!(Cycle::factory() {
            team: &a.team,
            name: "Cycle 2",
            number: 2_u32,
            starts_at: "2026-01-26T00:00:00Z".parse::<Timestamp>().unwrap(),
            ends_at: "2026-02-09T00:00:00Z".parse::<Timestamp>().unwrap(),
        })
        .await?;
        // A second team with a cycle numbered like ENG's first: only the team tells them apart.
        let design = create!(Team::factory() { workspace: &a.workspace, key: "DES", name: "Design" }).await?;
        let design_cycle = create!(Cycle::factory() {
            team: &design,
            name: "Design cycle",
            number: 1_u32,
            starts_at: "2026-01-12T00:00:00Z".parse::<Timestamp>().unwrap(),
            ends_at: "2026-01-26T00:00:00Z".parse::<Timestamp>().unwrap(),
        })
        .await?;
        let mut cycles = HashMap::new();
        cycles.insert(design_cycle.id, "DES#1".to_owned());
        cycles.insert(a.cycle.id, "ENG#1".to_owned());
        cycles.insert(second.id, "ENG#2".to_owned());
        cycles.insert(b.cycle.id, "OPS#1".to_owned());

        Ok(Self {
            a,
            b,
            gus,
            disk,
            old: old.unwrap(),
            projects,
            cycles,
        })
    }

    fn user(&self, who: &str) -> &User {
        match who {
            "ada" => &self.a.user,
            "ben" => &self.b.user,
            "gus" => &self.gus,
            other => panic!("no user {other}"),
        }
    }

    fn owner_name(&self, owner: Owner, id: u64) -> String {
        match owner {
            Owner::Project => self.projects[&id].clone(),
            Owner::Cycle => self.cycles[&id].clone(),
        }
    }

    /// The dump's `@email` of a user: its own users carry a `p35-` prefix, Ada and Ben of the shared
    /// dataset are the same people.
    async fn email_of(&self, id: Option<u64>) -> laravel::Result<Value> {
        let Some(id) = id else { return Ok(Value::Null) };
        let email = User::find_or_fail(id).await?.email;
        Ok(json!(match email.as_str() {
            "ada@example.test" => "p35-ada@example.test".to_owned(),
            "ben@example.test" => "p35-ben@example.test".to_owned(),
            _ => email,
        }))
    }
}

async fn door(workspace: &DumpWorkspace) -> laravel::Result<CurrentWorkspace> {
    Ok(
        CurrentWorkspace::for_member(workspace.workspace.clone(), workspace.user.id)
            .await?
            .expect("the owner is a member"),
    )
}

fn fixture(owner: Owner) -> Vec<Value> {
    let path = format!("{}/tests/fixtures/php/{}", env!("CARGO_MANIFEST_DIR"), owner.fixture());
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
    .from(case["referer"].as_str().unwrap());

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

/// A resource row of either owner type.
#[derive(Clone)]
struct ResourceRow {
    id: u64,
    owner_id: u64,
    kind: String,
    is_plan: Option<bool>,
    name: String,
    url: Option<String>,
    created_by: Option<u64>,
}

struct ActivityRow {
    id: u64,
    project_id: u64,
    kind: String,
    payload: Option<Value>,
    actor: Option<u64>,
}

/// What the replayed requests can change, by id.
#[derive(Clone)]
struct Rows {
    resources: Vec<ResourceRow>,
    media: Vec<Media>,
}

async fn resource_rows(owner: Owner) -> laravel::Result<Vec<ResourceRow>> {
    Ok(match owner {
        Owner::Project => ProjectResource::query()
            .order_by(ProjectResource::id)
            .get()
            .await?
            .into_iter()
            .map(|row| ResourceRow {
                id: row.id,
                owner_id: row.project_id,
                kind: row.kind,
                is_plan: Some(row.is_plan),
                name: row.name,
                url: row.url,
                created_by: row.created_by_user_id,
            })
            .collect(),
        Owner::Cycle => CycleResource::query()
            .order_by(CycleResource::id)
            .get()
            .await?
            .into_iter()
            .map(|row| ResourceRow {
                id: row.id,
                owner_id: row.cycle_id,
                kind: row.kind,
                is_plan: None,
                name: row.name,
                url: row.url,
                created_by: row.created_by_user_id,
            })
            .collect(),
    })
}

async fn media_rows(owner: Owner) -> laravel::Result<Vec<Media>> {
    Media::query()
        .filter(Media::model_type.eq(owner.class()))
        .order_by(Media::id)
        .get()
        .await
}

async fn rows(owner: Owner) -> laravel::Result<Rows> {
    Ok(Rows {
        resources: resource_rows(owner).await?,
        media: media_rows(owner).await?,
    })
}

async fn activity_rows() -> laravel::Result<Vec<ActivityRow>> {
    Ok(ProjectActivity::query()
        .order_by(ProjectActivity::id)
        .get()
        .await?
        .into_iter()
        .map(|row| ActivityRow {
            id: row.id,
            project_id: row.project_id,
            kind: row.kind,
            payload: row.payload,
            actor: row.actor_user_id,
        })
        .collect())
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

async fn replay(app: &Application, owner: Owner) -> laravel::Result<()> {
    let world = World::new(app).await?;
    let mut made: HashMap<String, u64> = HashMap::new();

    for case in fixture(owner) {
        let name = case["name"].as_str().unwrap();
        if case.get("action").is_some() {
            // `trash_project`: the project goes to the trash at the case's instant.
            app.travel_to(case["at"].as_str().unwrap().parse::<Timestamp>().unwrap());
            assert_eq!(case["target"], "old", "{name}");
            door(&world.a).await?.trash(&world.old).await?;
            continue;
        }
        let before = rows(owner).await?;
        let before_activities = activity_rows().await?;
        let response = send(app, &world, &case, &made).await;
        let after = rows(owner).await?;
        let after_activities = activity_rows().await?;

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
        let new_activities: Vec<_> = after_activities
            .iter()
            .filter(|row| before_activities.iter().all(|old| old.id != row.id))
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
                "owner": world.owner_name(owner, row.owner_id),
                "type": row.kind,
                "is_plan": row.is_plan,
                "name": row.name,
                "url": row.url,
                "created_by": world.email_of(row.created_by).await?,
                "created_at": at,
                "updated_at": at,
            }));
        }
        assert_eq!(json!(resources), case["resources_added"], "{name}: resources added");
        let removed: Vec<_> = gone_resources
            .iter()
            .map(|row| json!({ "owner": world.owner_name(owner, row.owner_id), "type": row.kind, "name": row.name }))
            .collect();
        let expected_removed: Vec<_> = case["resources_removed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| json!({ "owner": row["owner"], "type": row["type"], "name": row["name"] }))
            .collect();
        assert_eq!(removed, expected_removed, "{name}: resources removed");

        // The media rows and their files.
        let mut media = Vec::new();
        for row in &new_media {
            let stored = world.disk.exists(&path_of(row)).await?;
            media.push(json!({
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
            }));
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

        // The activity: projects record it, cycles do not (decision D52).
        match case.get("activities_added") {
            Some(expected) => {
                let mut activities = Vec::new();
                for row in &new_activities {
                    activities.push(json!({
                        "owner": world.owner_name(Owner::Project, row.project_id),
                        "kind": row.kind,
                        "payload": row.payload.as_ref().map_or(Value::Null, blind),
                        "actor": world.email_of(row.actor).await?,
                        "occurred_at": at,
                    }));
                }
                assert_eq!(json!(activities), *expected, "{name}: activities");
            }
            None => assert!(
                new_activities.is_empty(),
                "{name}: a cycle resource records no activity"
            ),
        }
    }
    Ok(())
}

#[laravel::test(app = app_named_like_php)]
async fn the_project_resource_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    replay(&app, Owner::Project).await
}

#[laravel::test(app = app_named_like_php)]
async fn the_cycle_resource_routes_answer_and_write_like_php(app: Application) -> laravel::Result<()> {
    replay(&app, Owner::Cycle).await
}

// ---- Beyond PHP's fixture ----

async fn upload(app: &Application, user: &User, owner: Owner, name: &str, bytes: Vec<u8>) -> TestResponse {
    app.post(owner.route())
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

const OWNERS: [Owner; 2] = [Owner::Project, Owner::Cycle];

/// Hard requirement, not PHP parity: whatever the client calls the file, it lands in
/// `{media id}/{generated name}` on the public disk and nowhere else (the 19 names of Task 2.4).
#[laravel::test]
async fn a_client_file_name_never_reaches_the_stored_path(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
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
    let mut uploads = 0;
    for owner in OWNERS {
        for name in hostile {
            let response = upload(&app, &world.a.user, owner, name, b"plain text\n".to_vec()).await;
            assert_eq!(response.status().as_u16(), 302, "{owner:?} {name:?}");
            uploads += 1;

            let media = media_rows(owner).await?;
            let row = media.last().unwrap();
            let (stem, extension) = row
                .file_name
                .split_once('.')
                .expect("a generated name has an extension");
            assert!(
                stem.len() == 40 && stem.chars().all(|c| c.is_ascii_alphanumeric()) && extension == "txt",
                "{owner:?} {name:?}: the stored name is 40 random characters and the neutral extension: {}",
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
    }

    let files = all_files(&world.disk).await?;
    let media = Media::query().get().await?;
    assert_eq!(media.len(), uploads);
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

#[laravel::test]
async fn a_client_file_name_over_the_column_is_a_validation_error(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        let name = format!("{}.txt", "n".repeat(260));
        let response = upload(&app, &world.a.user, owner, &name, b"text\n".to_vec()).await;

        assert_eq!(response.status().as_u16(), 422, "{owner:?}");
        assert_eq!(
            response.json()["errors"]["file"][0],
            json!("The file name must not be greater than 255 characters.")
        );
        assert!(resource_rows(owner).await?.is_empty(), "{owner:?}");
    }
    assert!(all_files(&world.disk).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_body_over_the_route_limit_is_refused_before_it_is_validated(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        // PHP's 25 MB rule needs the route's own limit: the framework's default for a form is 16 MB.
        let large = app
            .post(owner.route())
            .acting_as(&world.a.user)
            .attach("file", Attachment::fake("large.bin", 20 * 1024))
            .form([("type", "file")])
            .header("accept", "application/json")
            .await;
        assert_eq!(large.status().as_u16(), 302, "{owner:?}: 20 MB is accepted");
        let response = app
            .post(owner.route())
            .acting_as(&world.a.user)
            .attach("file", Attachment::fake("big.bin", 30 * 1024))
            .form([("type", "file")])
            .header("accept", "application/json")
            .await;

        assert_eq!(
            response.status().as_u16(),
            413,
            "{owner:?}: 30 MB is over the route's 26 MB"
        );
        assert_eq!(resource_rows(owner).await?.len(), 1, "{owner:?}: only the 20 MB file");
    }
    assert_eq!(
        all_files(&world.disk).await?.len(),
        2,
        "one file per owner, none for the big body"
    );
    Ok(())
}

/// Decision D21: PHP checks no role here, so every member adds and removes, a guest too.
#[laravel::test]
async fn the_resource_routes_by_role_follow_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        for role in ["owner", "admin", "member", "guest"] {
            let user = if role == "owner" {
                world.a.user.clone()
            } else {
                let user = User::factory().create().await?;
                join(&world.a.workspace, &user, role).await?;
                user
            };
            let link = app
                .post(owner.route())
                .acting_as(&user)
                .header("accept", "application/json")
                .json(json!({ "type": "link", "name": format!("by {role}"), "url": "https://example.test/x" }))
                .await;
            assert_eq!(link.status().as_u16(), 302, "{owner:?} {role}: add a link");
            let file = upload(&app, &user, owner, "notes.txt", b"hello\n".to_vec()).await;
            assert_eq!(file.status().as_u16(), 302, "{owner:?} {role}: add a file");

            for resource in resource_rows(owner)
                .await?
                .into_iter()
                .filter(|row| row.created_by == Some(user.id))
            {
                let removed = app
                    .delete(owner.item(resource.id))
                    .acting_as(&user)
                    .header("accept", "application/json")
                    .await;
                assert_eq!(
                    removed.status().as_u16(),
                    302,
                    "{owner:?} {role}: remove a {}",
                    resource.kind
                );
            }
        }
        assert!(resource_rows(owner).await?.is_empty(), "{owner:?}");
        assert!(media_rows(owner).await?.is_empty(), "{owner:?}");
    }
    assert!(
        all_files(&world.disk).await?.is_empty(),
        "every file went with its resource"
    );
    Ok(())
}

#[laravel::test]
async fn deleting_a_file_resource_removes_the_row_the_media_and_the_file(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        upload(&app, &world.a.user, owner, "keep.txt", b"keep\n".to_vec()).await;
        upload(&app, &world.a.user, owner, "drop.txt", b"drop\n".to_vec()).await;
        let resources = resource_rows(owner).await?;
        let media = media_rows(owner).await?;
        assert_eq!((resources.len(), media.len()), (2, 2), "{owner:?}");

        app.delete(owner.item(resources[1].id))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .await
            .assert_redirect();

        let left = resource_rows(owner).await?;
        assert_eq!(left.iter().map(|row| row.id).collect::<Vec<_>>(), vec![resources[0].id]);
        let left_media = media_rows(owner).await?;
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

        // Clean up for the next owner.
        app.delete(owner.item(resources[0].id))
            .acting_as(&world.a.user)
            .await
            .assert_redirect();
        assert!(all_files(&world.disk).await?.is_empty());
    }
    Ok(())
}

/// A resource of another project or cycle, of another workspace and one that does not exist are
/// indistinguishable, and a file of another owner is never removed through these routes.
#[laravel::test]
async fn a_resource_of_another_owner_is_not_found_and_its_file_stays(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        // B's own resource (file and link), through B's route.
        let b_route = match owner {
            Owner::Project => "/projects/rollout/resources",
            Owner::Cycle => "/cycles/1/resources?team=OPS",
        };
        app.post(b_route)
            .acting_as(&world.b.user)
            .attach("file", Attachment::from_data(b"b file\n".to_vec(), "b.txt"))
            .form([("type", "file")])
            .header("accept", "application/json")
            .await
            .assert_redirect();
        let b_row = resource_rows(owner).await?.pop().unwrap();
        let b_media = media_rows(owner).await?.pop().unwrap();

        let foreign = app
            .delete(owner.item(b_row.id))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .await;
        let unknown = app
            .delete(owner.item(9_999_999))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .await;
        assert_eq!(foreign.status().as_u16(), 404, "{owner:?}");
        assert_eq!(foreign.status(), unknown.status(), "{owner:?}");
        assert_eq!(foreign.json(), unknown.json(), "{owner:?}");
        assert_eq!(foreign.json()["message"], "Resource not found.");

        assert_eq!(resource_rows(owner).await?.len(), 1, "{owner:?}: B's row stays");
        assert_eq!(media_rows(owner).await?.len(), 1, "{owner:?}: B's media row stays");
        world.disk.assert_exists(&path_of(&b_media)).await;

        // Clean up for the next owner.
        app.delete(match owner {
            Owner::Project => format!("/projects/rollout/resources/{}", b_row.id),
            Owner::Cycle => format!("/cycles/1/resources/{}?team=OPS", b_row.id),
        })
        .acting_as(&world.b.user)
        .await
        .assert_redirect();
    }
    Ok(())
}

/// A route that exists only in this test: it runs the media layer's own transaction (`files::attach`
/// inside `files::transaction`) for a resource of either owner type and fails after the file was
/// written, which no request to the real route can make happen.
mod probe {
    use app::core::workspace::CurrentWorkspace;
    use app::modules::cycles::models::CycleResource;
    use app::modules::media::files;
    use app::modules::projects::models::ProjectResource;
    use laravel::http::UploadedFile;
    use laravel::model::create;
    use laravel::prelude::*;

    #[laravel::input]
    #[validate(anyone)]
    pub struct Form {
        workspace_id: u64,
        user_id: u64,
        owner: String,
        owner_id: u64,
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
            if form.owner == "project" {
                let resource = create!(ProjectResource::factory() {
                    project_id: form.owner_id,
                    kind: "file",
                    url: None::<String>,
                })
                .await?;
                files::attach(&ws, &resource, &form.file, written).await?;
            } else {
                let resource = create!(CycleResource::factory() {
                    cycle_id: form.owner_id,
                    kind: "file",
                    url: None::<String>,
                })
                .await?;
                files::attach(&ws, &resource, &form.file, written).await?;
            }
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
                route.post("/p35-probe", probe::attach);
                route
                    .post("/p35-probe-slow", probe::attach)
                    .middleware(laravel::http::middleware::Timeout::after(400.milliseconds()));
            });
        })
        .create()
}

fn probe_request(
    app: &Application,
    world: &World,
    uri: &'static str,
    owner: Owner,
    fail: bool,
    pause: bool,
) -> laravel::testing::TestRequest {
    let (kind, id) = match owner {
        Owner::Project => ("project", world.a.project.id),
        Owner::Cycle => ("cycle", world.a.cycle.id),
    };
    app.post(uri)
        .attach("file", Attachment::from_data("hello\n", "notes.txt"))
        .form([
            ("workspace_id", world.a.workspace.id.to_string()),
            ("user_id", world.a.user.id.to_string()),
            ("owner", kind.to_owned()),
            ("owner_id", id.to_string()),
            ("fail", u8::from(fail).to_string()),
            ("pause", u8::from(pause).to_string()),
        ])
        .header("accept", "application/json")
}

/// A request that is dropped after the file was written (a timeout here; a client disconnect or a
/// panic in the handler drop the future the same way) rolls the rows back and must not leave the file.
async fn dropped_request_leaves_no_file(app: &Application, owner: Owner) -> laravel::Result<()> {
    let world = World::new(app).await?;
    let dropped = probe_request(app, &world, "/p35-probe-slow", owner, false, true).await;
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
    let after = rows(owner).await?;
    assert_eq!((after.resources.len(), after.media.len()), (0, 0), "no rows");

    let kept = probe_request(app, &world, "/p35-probe", owner, false, false).await;
    assert_eq!(kept.status().as_u16(), 302);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        all_files(&world.disk).await?.len(),
        1,
        "a committed upload keeps its file"
    );
    assert_eq!(rows(owner).await?.media.len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_the_probe)]
async fn a_request_dropped_after_a_project_file_was_written_leaves_no_file(app: Application) -> laravel::Result<()> {
    dropped_request_leaves_no_file(&app, Owner::Project).await
}

#[laravel::test(app = app_with_the_probe)]
async fn a_request_dropped_after_a_cycle_file_was_written_leaves_no_file(app: Application) -> laravel::Result<()> {
    dropped_request_leaves_no_file(&app, Owner::Cycle).await
}

/// A failure after the file was written undoes the rows and removes the stored file.
async fn failed_request_leaves_no_file(app: &Application, owner: Owner) -> laravel::Result<()> {
    let world = World::new(app).await?;
    let failed = probe_request(app, &world, "/p35-probe", owner, true, false).await;
    assert_eq!(failed.status().as_u16(), 500);
    let after = rows(owner).await?;
    assert_eq!(after.resources.len(), 0, "no resource row");
    assert_eq!(after.media.len(), 0, "no media row");
    assert!(
        all_files(&world.disk).await?.is_empty(),
        "no file, no directory left behind"
    );

    let kept = probe_request(app, &world, "/p35-probe", owner, false, false).await;
    assert_eq!(kept.status().as_u16(), 302, "the same work commits when nothing fails");
    assert_eq!(all_files(&world.disk).await?.len(), 1);
    assert_eq!(rows(owner).await?.media.len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_the_probe)]
async fn a_failure_after_a_project_file_was_written_leaves_no_file(app: Application) -> laravel::Result<()> {
    failed_request_leaves_no_file(&app, Owner::Project).await
}

#[laravel::test(app = app_with_the_probe)]
async fn a_failure_after_a_cycle_file_was_written_leaves_no_file(app: Application) -> laravel::Result<()> {
    failed_request_leaves_no_file(&app, Owner::Cycle).await
}

/// Browser-executable content is stored under a neutral extension and served so it cannot run in
/// the app's origin, for both owners.
#[laravel::test]
async fn an_uploaded_page_is_served_as_a_download_not_as_a_page(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        for (name, content) in [
            ("plan.html", "<!doctype html><script>alert(document.domain)</script>"),
            (
                "logo.svg",
                "<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>",
            ),
            ("data.xml", "<?xml version='1.0'?><root/>"),
        ] {
            assert_eq!(
                upload(&app, &world.a.user, owner, name, content.as_bytes().to_vec())
                    .await
                    .status()
                    .as_u16(),
                302,
                "{owner:?} {name}"
            );
            let media = media_rows(owner).await?.pop().unwrap();
            assert!(media.file_name.ends_with(".bin"), "{name}: {}", media.file_name);
            assert_eq!(media.mime_type.as_deref(), Some("application/octet-stream"), "{name}");
            let url = app::modules::media::url(&media).expect("a resource's file has a URL");
            let served = app.get(path_of_location(&url)).acting_as(&world.a.user).await;
            assert_eq!(served.status().as_u16(), 200, "{name}: {url}");
            assert_eq!(
                served.header("content-type"),
                Some("application/octet-stream"),
                "{name}: a neutralised file downloads"
            );
            assert_eq!(served.header("x-content-type-options"), Some("nosniff"), "{name}");
        }
    }
    Ok(())
}

/// Media of a project or cycle resource is invisible from another workspace: the door finds no row.
#[laravel::test]
async fn the_media_of_a_resource_is_invisible_from_another_workspace(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        upload(&app, &world.a.user, owner, "mine.txt", b"mine\n".to_vec())
            .await
            .assert_redirect();
        let media = media_rows(owner).await?.pop().unwrap();
        let seen_by = |door: CurrentWorkspace| async move {
            door.query::<Media>()
                .filter(Media::id.eq(media.id))
                .first()
                .await
                .map(|row| row.is_some())
        };
        assert!(seen_by(door(&world.a).await?).await?, "{owner:?}: A sees its file");
        assert!(!seen_by(door(&world.b).await?).await?, "{owner:?}: B does not");
    }
    Ok(())
}

/// A resource of ANOTHER project or cycle of the same workspace, named through this owner's URL,
/// answers like an id that does not exist: the row, its media row and its file stay, and no activity
/// is written on either project.
#[laravel::test]
async fn a_resource_of_a_sibling_owner_is_not_found_and_nothing_changes(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        let (sibling_route, sibling_item): (&str, fn(u64) -> String) = match owner {
            Owner::Project => ("/projects/website/resources", |id| {
                format!("/projects/website/resources/{id}")
            }),
            Owner::Cycle => ("/cycles/2/resources?team=ENG", |id| {
                format!("/cycles/2/resources/{id}?team=ENG")
            }),
        };
        app.post(sibling_route)
            .acting_as(&world.a.user)
            .attach("file", Attachment::from_data(b"sibling\n".to_vec(), "s.txt"))
            .form([("type", "file")])
            .header("accept", "application/json")
            .await
            .assert_redirect();
        let sibling = resource_rows(owner).await?.pop().unwrap();
        let media = media_rows(owner).await?.pop().unwrap();
        let activities = activity_rows().await?.len();

        let through_main = app
            .delete(owner.item(sibling.id))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .await;
        let unknown = app
            .delete(owner.item(9_999_999))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .await;
        assert_eq!(through_main.status().as_u16(), 404, "{owner:?}");
        assert_eq!(through_main.json(), unknown.json(), "{owner:?}");

        assert!(
            resource_rows(owner).await?.iter().any(|row| row.id == sibling.id),
            "{owner:?}: the row stays"
        );
        assert!(
            media_rows(owner).await?.iter().any(|row| row.id == media.id),
            "{owner:?}: the media row stays"
        );
        world.disk.assert_exists(&path_of(&media)).await;
        assert_eq!(
            activity_rows().await?.len(),
            activities,
            "{owner:?}: no activity written"
        );

        // Through its own owner it goes.
        app.delete(sibling_item(sibling.id))
            .acting_as(&world.a.user)
            .await
            .assert_redirect();
        world.disk.assert_missing(&path_of(&media)).await;
    }
    Ok(())
}

/// The team of a DELETE comes from the query or the body, whatever the middleware read first: a
/// same-origin browser sends no token, so nothing but the handler loads the body. Teams ENG and DES
/// both have a cycle 3; a body `team: DES` names DES#3, which holds no such resource.
#[laravel::test]
async fn a_delete_reads_the_team_of_its_body(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let design = Team::query()
        .filter(Team::key.eq("DES"))
        .first()
        .await?
        .expect("the design team");
    create!(Cycle::factory() { team: &world.a.team, number: 3_u32 }).await?;
    create!(Cycle::factory() { team: &design, number: 3_u32 }).await?;
    app.post("/cycles/3/resources?team=ENG")
        .acting_as(&world.a.user)
        .header("accept", "application/json")
        .json(json!({ "type": "link", "name": "x", "url": "https://example.test/x" }))
        .await
        .assert_redirect();
    let resource = resource_rows(Owner::Cycle).await?.pop().unwrap();

    let sibling = app
        .delete(format!("/cycles/3/resources/{}", resource.id))
        .acting_as(&world.a.user)
        .header("accept", "application/json")
        .json(json!({ "team": "DES" }))
        .await;
    assert_eq!(sibling.status().as_u16(), 404, "DES#3 has no such resource");
    assert_eq!(sibling.json()["message"], "Resource not found.");
    assert_eq!(resource_rows(Owner::Cycle).await?.len(), 1, "ENG#3's resource stays");

    let own = app
        .delete(format!("/cycles/3/resources/{}", resource.id))
        .acting_as(&world.a.user)
        .header("accept", "application/json")
        .json(json!({ "team": "ENG" }))
        .await;
    assert_eq!(own.status().as_u16(), 302);
    assert!(resource_rows(Owner::Cycle).await?.is_empty());
    Ok(())
}

/// A second delete of the same resource answers 404 and writes no second activity: the delete runs
/// under the owner's lock (PHP, with no lock, answers 302 twice and writes two `resource_removed`
/// rows when the two requests overlap). One connection cannot overlap them; this pins the outcome
/// the lock gives.
#[laravel::test]
async fn a_second_delete_of_the_same_resource_is_not_found_and_records_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for owner in OWNERS {
        app.post(owner.route())
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .json(json!({ "type": "link", "name": "x", "url": "https://example.test/x" }))
            .await
            .assert_redirect();
        let resource = resource_rows(owner).await?.pop().unwrap();
        let removed = || async {
            let rows = activity_rows().await?;
            Ok::<_, laravel::Error>(rows.iter().filter(|row| row.kind == "resource_removed").count())
        };
        let before = removed().await?;

        let first = app.delete(owner.item(resource.id)).acting_as(&world.a.user).await;
        assert_eq!(first.status().as_u16(), 302, "{owner:?}");
        let second = app
            .delete(owner.item(resource.id))
            .acting_as(&world.a.user)
            .header("accept", "application/json")
            .await;
        assert_eq!(second.status().as_u16(), 404, "{owner:?}");
        assert_eq!(second.json()["message"], "Resource not found.");
        let expected = match owner {
            Owner::Project => before + 1,
            Owner::Cycle => before,
        };
        assert_eq!(removed().await?, expected, "{owner:?}: one activity row at most");
    }
    Ok(())
}

/// Upload through the route, trash the project, force-delete it: the resource row, its media row and
/// its file are gone, and a sibling project's file is untouched.
#[laravel::test]
async fn a_force_deleted_project_takes_its_uploaded_files_and_nobody_elses(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    for slug in ["platform", "website"] {
        app.post(format!("/projects/{slug}/resources"))
            .acting_as(&world.a.user)
            .attach(
                "file",
                Attachment::from_data(format!("{slug}\n").into_bytes(), "spec.txt"),
            )
            .form([("type", "file")])
            .await
            .assert_redirect();
    }
    let rows = resource_rows(Owner::Project).await?;
    let media = media_rows(Owner::Project).await?;
    assert_eq!((rows.len(), media.len()), (2, 2));
    let platform = rows.iter().find(|row| row.owner_id == world.a.project.id).unwrap();
    let platform_media = media
        .iter()
        .find(|row| row.model_id == platform.id)
        .expect("the media row of the platform file");
    let website_media = media.iter().find(|row| row.model_id != platform.id).unwrap();

    app.delete("/projects/platform")
        .acting_as(&world.a.user)
        .await
        .assert_redirect();
    app.delete("/projects/platform/force")
        .acting_as(&world.a.user)
        .await
        .assert_redirect();

    let left = resource_rows(Owner::Project).await?;
    assert_eq!(left.len(), 1, "only the sibling's resource is left");
    assert_ne!(left[0].owner_id, world.a.project.id);
    let left_media = media_rows(Owner::Project).await?;
    assert_eq!(
        left_media.iter().map(|row| row.id).collect::<Vec<_>>(),
        vec![website_media.id]
    );
    world.disk.assert_missing(&path_of(platform_media)).await;
    world.disk.assert_exists(&path_of(website_media)).await;
    assert_eq!(all_files(&world.disk).await?, vec![path_of(website_media)]);
    Ok(())
}
