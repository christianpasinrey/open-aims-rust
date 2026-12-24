//! The support form in a client's app and its section of the project, from HaTRuM's fork
//! (`SupportWidgetTest`, `SupportWidgetAdminTest`).

mod support;

use app::models::User;
use app::modules::clients::models::Client;
use app::modules::issues::models::{Comment, Issue};
use app::modules::projects::models::{Project, ProjectTeam};
use app::modules::support::mails::{TicketReceivedMail, TicketReplyMail};
use app::modules::support::models::{SupportTicket, SupportTicketFile, SupportWidget};
use app::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::db::Json;
use laravel::http::Method;
use laravel::http::client::Attachment;
use laravel::mail;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use sha2::Sha256;
use support::clients_world::{ClientsWorld, clients_world};
use support::join;

const ORIGIN: &str = "https://app.clinica.test";
const KEY: &str = "wk_prueba";
const SECRET: &str = "secreto-de-firma-del-cliente";
const URL: &str = "/widget/v1/wk_prueba/tickets";
const SETTINGS: &str = "/projects/web-de-reservas/support";

fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

async fn world(app: &Application) -> laravel::Result<ClientsWorld> {
    let w = clients_world(app).await?;
    create!(ProjectTeam {
        project_id: w.project.id,
        team_id: w.a.team.id
    })
    .await?;
    // The fixture numbers its issues by hand.
    update!(Team::query().filter(Team::id.eq(w.a.team.id)) { issue_counter: 1000_u64 }).await?;
    Ok(w)
}

async fn with_widget(app: &Application) -> laravel::Result<(ClientsWorld, SupportWidget)> {
    let w = world(app).await?;
    let widget = create!(SupportWidget {
        workspace_id: w.a.workspace.id,
        project_id: w.project.id,
        team_id: w.a.team.id,
        public_key: KEY,
        secret: SECRET,
        allowed_origins: Json(vec![ORIGIN.to_owned()]),
        enabled: true,
    })
    .await?;
    Ok((w, widget))
}

fn ticket() -> Value {
    json!({
        "kind": "incidencia",
        "title": "No carga la agenda",
        "description": "Al abrir la agenda se queda en blanco.",
        "name": "Lucía Martín",
        "email": "lucia@pacientes.test",
        "page_url": "https://app.clinica.test/agenda",
        "user_agent": "Mozilla/5.0",
        "app_version": "2.3.1",
        "viewport": "1280x800",
    })
}

fn without_contact(token: &str) -> Value {
    let mut signed = ticket();
    let fields = signed.as_object_mut().unwrap();
    fields.remove("name");
    fields.remove("email");
    fields.insert("identity".into(), json!(token));
    signed
}

async fn send(app: &Application, body: &Value) -> TestResponse {
    app.post(URL).header("origin", ORIGIN).json(body).await
}

async fn send_files(app: &Application, files: Vec<Attachment>) -> TestResponse {
    let fields = ticket();
    let fields = fields.as_object().unwrap();
    let mut request = app.post(URL).header("origin", ORIGIN).form(
        fields
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
            .collect::<Vec<_>>(),
    );
    for file in files {
        request = request.attach("screenshots[]", file);
    }
    request.await
}

fn token(secret: &str, claims: Value) -> String {
    let body = URL_SAFE_NO_PAD.encode(claims.to_string());
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    format!("{body}.{}", URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes()))
}

fn in_minutes(minutes: i64) -> i64 {
    laravel::now().timestamp().as_second() + minutes * 60
}

#[laravel::test]
async fn a_ticket_lands_in_triage_with_its_label_and_details(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let (w, _) = with_widget(&app).await?;

    let answer = send(&app, &ticket()).await;
    answer
        .assert_created()
        .assert_header("access-control-allow-origin", ORIGIN)
        .assert_header("vary", "Origin");
    // On somebody else's site.
    assert!(answer.headers().get("set-cookie").is_none());

    let sent = SupportTicket::query().sole().await?;
    let issue = Issue::find(sent.issue_id).await?.unwrap();
    assert_eq!(
        answer.json()["identifier"],
        format!("{}-{}", w.a.team.key, issue.number)
    );
    assert_eq!(issue.title, "No carga la agenda");
    assert_eq!(issue.project_id, Some(w.project.id));
    assert_eq!(issue.team_id, w.a.team.id);
    assert!(
        issue
            .description
            .unwrap()
            .contains("Al abrir la agenda se queda en blanco.")
    );
    let state = WorkflowState::find(issue.workflow_state_id).await?.unwrap();
    assert_eq!(state.kind, "triage");
    let label_ids = IssueLabel::query()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .pluck(IssueLabel::label_id)
        .await?;
    assert_eq!(
        Label::query()
            .filter(Label::id.is_in(label_ids))
            .pluck(Label::name)
            .await?,
        ["Soporte"]
    );

    assert_eq!(sent.kind, "incidencia");
    assert!(!sent.verified);
    assert_eq!(sent.reporter_email.as_deref(), Some("lucia@pacientes.test"));
    assert_eq!(sent.page_url.as_deref(), Some("https://app.clinica.test/agenda"));
    assert_eq!(sent.app_version.as_deref(), Some("2.3.1"));

    // The team hears of it; the address somebody typed in a public form does not.
    mail.assert_queued_to::<TicketReceivedMail>(&w.a.user.email);
    mail.assert_not_sent::<TicketReplyMail>();
    Ok(())
}

#[laravel::test]
async fn only_the_allowed_origins_use_the_form(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let (_, widget) = with_widget(&app).await?;

    app.request(Method::OPTIONS, URL)
        .header("origin", ORIGIN)
        .header("access-control-request-method", "POST")
        .await
        .assert_status(204)
        .assert_header("access-control-allow-origin", ORIGIN)
        .assert_header("vary", "Origin");
    let other = app
        .request(Method::OPTIONS, URL)
        .header("origin", "https://evil.test")
        .await;
    assert!(other.headers().get("access-control-allow-origin").is_none());

    app.post(URL)
        .header("origin", "https://evil.test")
        .json(&ticket())
        .await
        .assert_forbidden();
    app.post(URL).json(&ticket()).await.assert_forbidden();
    app.post("/widget/v1/wk_nope/tickets")
        .header("origin", ORIGIN)
        .json(&ticket())
        .await
        .assert_not_found();
    update!(SupportWidget::query().filter(SupportWidget::id.eq(widget.id)) { enabled: false }).await?;
    send(&app, &ticket()).await.assert_not_found();

    assert_eq!(SupportTicket::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn bots_and_floods_are_held_back(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    with_widget(&app).await?;

    let mut spam = ticket();
    spam["website"] = json!("http://spam.test");
    let answer = send(&app, &spam).await;
    answer.assert_created();
    assert_eq!(answer.json()["identifier"], Value::Null);
    assert_eq!(SupportTicket::query().count().await?, 0);

    for _ in 0..9 {
        send(&app, &ticket()).await.assert_created();
    }
    // Readable by the page, which tells its user to wait.
    send(&app, &ticket())
        .await
        .assert_status(429)
        .assert_header("access-control-allow-origin", ORIGIN);
    assert_eq!(SupportTicket::query().count().await?, 9);
    app.travel(11.minutes());
    send(&app, &ticket()).await.assert_created();
    Ok(())
}

#[laravel::test]
async fn what_is_missing_is_told_field_by_field(app: Application) -> laravel::Result<()> {
    with_widget(&app).await?;
    let mut bad = ticket();
    bad["kind"] = json!("queja");
    bad.as_object_mut().unwrap().remove("email");

    let answer = send(&app, &bad).await;
    answer
        .assert_unprocessable()
        .assert_header("access-control-allow-origin", ORIGIN);
    let body: Value = answer.json();
    assert!(body["errors"]["kind"][0].is_string(), "{body}");
    assert!(body["errors"]["email"][0].is_string(), "{body}");
    assert!(body["message"].is_string());
    Ok(())
}

#[laravel::test]
async fn a_signed_identity_is_taken_and_a_bad_one_refused(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    with_widget(&app).await?;
    let claims = |expires: i64| json!({ "email": "dra.perez@clinica.test", "name": "Dra. Pérez", "external_id": 42, "exp": expires });

    for bad in [
        token("otro-secreto", claims(in_minutes(10))),
        token(SECRET, claims(in_minutes(-1))),
        token(SECRET, claims(in_minutes(90))),
        token(SECRET, json!({ "email": "no es un correo", "exp": in_minutes(10) })),
        "ni-un-token".to_owned(),
    ] {
        // With a name and an email too: it is never taken as an unsigned ticket instead.
        let mut body = ticket();
        body["identity"] = json!(bad);
        let answer = send(&app, &body).await;
        answer.assert_unprocessable();
        assert!(answer.json()["errors"]["identity"][0].is_string());
    }
    assert_eq!(SupportTicket::query().count().await?, 0);

    send(&app, &without_contact(&token(SECRET, claims(in_minutes(10)))))
        .await
        .assert_created();
    let sent = SupportTicket::query().sole().await?;
    assert!(sent.verified);
    assert_eq!(sent.reporter_email.as_deref(), Some("dra.perez@clinica.test"));
    assert_eq!(sent.reporter_name.as_deref(), Some("Dra. Pérez"));
    assert_eq!(sent.reporter_external_id.as_deref(), Some("42"));
    Ok(())
}

/// A valid png of one pixel, with a text chunk as a phone would write where it was taken.
fn png_with_metadata() -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    chunk(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]);
    chunk(&mut png, b"tEXt", b"Comment\0Calle Secreta 1");
    // zlib: stored block of the filter byte and one grey pixel, with its Adler-32.
    chunk(
        &mut png,
        b"IDAT",
        &[0x78, 0x01, 0x01, 2, 0, 0xfd, 0xff, 0, 0x7f, 0, 0x81, 0, 0x80],
    );
    chunk(&mut png, b"IEND", &[]);
    png.extend_from_slice(b"<script>alert(1)</script>");
    png
}

fn huge_png() -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    let mut header = Vec::new();
    header.extend_from_slice(&30_000_u32.to_be_bytes());
    header.extend_from_slice(&30_000_u32.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &[]);
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let mut crc = 0xffff_ffff_u32;
    for byte in kind.iter().chain(data) {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    png.extend_from_slice(&(!crc).to_be_bytes());
}

#[laravel::test]
async fn screenshots_are_stored_without_their_metadata(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let disk = storage::fake("local")?;
    with_widget(&app).await?;

    send_files(
        &app,
        vec![
            Attachment::from_data(png_with_metadata(), "a.png"),
            Attachment::fake_image("b.png", 400, 300),
        ],
    )
    .await
    .assert_created();

    let files = SupportTicketFile::query().order_by(SupportTicketFile::id).get().await?;
    assert_eq!(
        files.iter().map(|file| file.mime.as_str()).collect::<Vec<_>>(),
        ["image/png", "image/png"]
    );
    assert_eq!(files[0].original_name, "a.png");
    let stored = disk.get(&files[0].path).await?;
    assert!(stored.starts_with(b"\x89PNG"));
    for hidden in [&b"Calle Secreta"[..], b"<script>"] {
        assert!(!stored.windows(hidden.len()).any(|part| part == hidden));
    }
    assert_eq!(files[0].size as usize, stored.len());
    Ok(())
}

#[laravel::test]
async fn files_that_are_no_screenshot_are_refused(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    with_widget(&app).await?;
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    let refusals = [
        vec![Attachment::from_data(svg, "x.png")],
        vec![Attachment::from_data(huge_png(), "bomb.png")],
        (0..4).map(|_| Attachment::fake_image("s.png", 10, 10)).collect(),
    ];
    for files in refusals {
        let answer = send_files(&app, files).await;
        answer.assert_unprocessable();
        let errors = answer.json()["errors"].clone();
        assert!(
            errors
                .as_object()
                .unwrap()
                .keys()
                .all(|field| field.starts_with("screenshots")),
            "{errors}"
        );
    }
    assert_eq!(SupportTicket::query().count().await?, 0);
    assert_eq!(Issue::query().filter(Issue::number.gt(1000_u64)).count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_screenshot_is_for_the_team_and_the_projects_client(app: Application) -> laravel::Result<()> {
    let _mail = mail::fake();
    let _disk = storage::fake("local")?;
    let (w, _) = with_widget(&app).await?;
    send_files(&app, vec![Attachment::fake_image("a.png", 20, 20)])
        .await
        .assert_created();
    let url = format!("/support/files/{}", SupportTicketFile::query().sole().await?.id);

    app.get(&url)
        .acting_as(&w.a.user)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("content-security-policy", "sandbox");
    app.get(&url).acting_as(&w.contact).await.assert_ok();

    let ana = create!(User::factory() { client_id: w.other_client.id }).await?;
    app.get(&url).acting_as(&ana).await.assert_not_found();
    app.get(&url).acting_as(&w.b.user).await.assert_not_found();
    app.get(&url).await.assert_redirect();

    update!(Client::query().filter(Client::id.eq(w.client.id)) { archived_at: laravel::now() }).await?;
    app.get(&url).acting_as(&w.contact).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn the_script_is_public(app: Application) -> laravel::Result<()> {
    let answer = app.get("/widget/v1.js").await;
    answer
        .assert_ok()
        .assert_header("content-type", "application/javascript; charset=UTF-8")
        .assert_header("access-control-allow-origin", "*");
    assert!(answer.headers().get("set-cookie").is_none());
    Ok(())
}

async fn save(app: &Application, by: &User, team_id: u64, origins: &str) -> TestResponse {
    app.post(SETTINGS)
        .acting_as(by)
        .json(&json!({ "team_id": team_id, "allowed_origins": origins }))
        .await
}

#[laravel::test]
async fn the_signing_key_is_shown_once_and_never_to_a_guest(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let guest = User::factory().create().await?;
    join(&w.a.workspace, &guest, "guest").await?;
    save(&app, &guest, w.a.team.id, "https://a.test")
        .await
        .assert_forbidden();

    save(
        &app,
        &w.a.user,
        w.a.team.id,
        "https://app.clinica.test/\nhttps://staging.clinica.test, https://app.clinica.test",
    )
    .await
    .assert_redirect();
    let widget = SupportWidget::query().sole().await?;
    assert_eq!(
        *widget.allowed_origins,
        ["https://app.clinica.test", "https://staging.clinica.test"]
    );
    assert!(widget.enabled);
    assert!(widget.public_key.len() > 20);

    let page = props(&app.get(SETTINGS).acting_as(&guest).await);
    assert_eq!(page["can_manage"], false);
    assert_eq!(page["widget"]["secret"], Value::Null);
    let page = props(&app.get(SETTINGS).acting_as(&w.a.user).await);
    assert_eq!(page["widget"]["public_key"], widget.public_key);
    assert_eq!(page["widget"]["secret"], widget.secret.as_str());
    let page = props(&app.get(SETTINGS).acting_as(&w.a.user).await);
    assert_eq!(page["widget"]["secret"], Value::Null);

    app.post(format!("{SETTINGS}/rotate"))
        .acting_as(&w.a.user)
        .await
        .assert_redirect();
    let rotated = SupportWidget::query().sole().await?;
    assert_ne!(rotated.secret.as_str(), widget.secret.as_str());
    let page = props(&app.get(SETTINGS).acting_as(&w.a.user).await);
    assert_eq!(page["widget"]["secret"], rotated.secret.as_str());

    // Saving again keeps both keys.
    save(&app, &w.a.user, w.a.team.id, "https://a.test")
        .await
        .assert_redirect();
    let saved = SupportWidget::query().sole().await?;
    assert_eq!(saved.public_key, widget.public_key);
    assert_eq!(saved.secret.as_str(), rotated.secret.as_str());
    app.get(SETTINGS).acting_as(&w.b.user).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_widget_takes_whole_origins_and_a_team_of_the_project(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    for bad in ["https://app.test/path", "http://app.test", "app.test", " , "] {
        save(&app, &w.a.user, w.a.team.id, bad).await.assert_unprocessable();
    }
    save(&app, &w.a.user, w.b.team.id, "https://a.test")
        .await
        .assert_unprocessable();
    assert_eq!(SupportWidget::query().count().await?, 0);

    save(&app, &w.a.user, w.a.team.id, "http://localhost:5173")
        .await
        .assert_redirect();
    Ok(())
}

async fn ticket_from(w: &ClientsWorld, verified: bool) -> laravel::Result<SupportTicket> {
    create!(SupportTicket {
        issue_id: w.issue.id,
        kind: "duda",
        reporter_name: "Dra",
        reporter_email: "dra@clinica.test",
        verified: verified,
        app_version: "2.3.1",
    })
    .await
}

async fn comment(app: &Application, w: &ClientsWorld, visibility: &str) {
    app.post(format!("/issues/{}-{}/comments", w.a.team.key, w.issue.number))
        .acting_as(&w.a.user)
        .json(&json!({ "body": "Arreglado en 2.3.2", "visibility": visibility }))
        .await
        .assert_redirect();
}

async fn finish(app: &Application, w: &ClientsWorld) -> laravel::Result<()> {
    let done = WorkflowState::query()
        .filter(WorkflowState::team_id.eq(w.a.team.id) & WorkflowState::kind.eq("completed"))
        .first()
        .await?
        .unwrap();
    app.patch(format!("/issues/{}-{}", w.a.team.key, w.issue.number))
        .acting_as(&w.a.user)
        .json(&json!({ "workflow_state_id": done.id }))
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn a_verified_reporter_hears_of_answers_and_of_the_end(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let w = world(&app).await?;
    ticket_from(&w, true).await?;

    comment(&app, &w, "internal").await;
    mail.assert_not_sent::<TicketReplyMail>();
    comment(&app, &w, "client").await;
    mail.assert_queued_where::<TicketReplyMail>(|queued| {
        queued.has_to("dra@clinica.test")
            && queued
                .html()
                .is_some_and(|html| html.contains("Arreglado en 2.3.2") && !html.contains("href"))
    });
    finish(&app, &w).await?;
    mail.assert_queued_times::<TicketReplyMail>(2);
    mail.assert_queued_where::<TicketReplyMail>(|queued| queued.subject().starts_with("Resuelto: "));
    Ok(())
}

#[laravel::test]
async fn neither_a_contacts_comment_nor_an_unverified_address_sends_mail(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let w = world(&app).await?;
    let ticket = ticket_from(&w, true).await?;

    app.post(format!(
        "/portal/tareas/{}-{}/comentarios",
        w.a.team.key, w.issue.number
    ))
    .acting_as(&w.contact)
    .json(&json!({ "body": "Sigue igual" }))
    .await
    .assert_redirect();
    assert_eq!(
        Comment::query()
            .filter(Comment::issue_id.eq(w.issue.id))
            .count()
            .await?,
        1
    );
    update!(SupportTicket::query().filter(SupportTicket::id.eq(ticket.id)) { verified: false }).await?;
    comment(&app, &w, "client").await;
    finish(&app, &w).await?;

    mail.assert_not_sent::<TicketReplyMail>();
    Ok(())
}

#[laravel::test]
async fn the_issue_and_the_project_show_the_ticket(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let ticket = ticket_from(&w, false).await?;
    let file = create!(SupportTicketFile {
        support_ticket_id: ticket.id,
        disk: "local",
        path: "support/1/a.png",
        original_name: "a.png",
        mime: "image/png",
        size: 10_u32,
    })
    .await?;

    let issue_url = format!("/issues/{}-{}", w.a.team.key, w.issue.number);
    let page = props(&app.get(&issue_url).acting_as(&w.a.user).await);
    assert_eq!(page["support_ticket"]["kind"], "duda");
    assert_eq!(page["support_ticket"]["reporter_email"], "dra@clinica.test");
    assert_eq!(page["support_ticket"]["verified"], false);
    assert_eq!(page["support_ticket"]["app_version"], "2.3.1");
    assert_eq!(
        page["support_ticket"]["files"][0]["url"],
        format!("/support/files/{}", file.id)
    );

    let page = props(&app.get(SETTINGS).acting_as(&w.a.user).await);
    assert_eq!(
        page["tickets"][0]["identifier"],
        format!("{}-{}", w.a.team.key, w.issue.number)
    );
    assert_eq!(page["tickets"][0]["reporter"], "Dra");

    // A project in the trash takes the form with it.
    update!(Project::query().filter(Project::id.eq(w.project.id)) { deleted_at: laravel::now() }).await?;
    app.get(SETTINGS).acting_as(&w.a.user).await.assert_not_found();
    Ok(())
}
