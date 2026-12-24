//! Criteria, questions, deliveries, variants and ideas, from HaTRuM's fork (`ReviewTest`,
//! `IdeasTest`, `QuestionsTest`).

mod support;

use app::models::User;
use app::modules::agents::notify::DeliverAgentWebhook;
use app::modules::issues::models::{Comment, Issue};
use app::modules::review::deliveries::{self, Submission};
use app::modules::review::models::{Decision, Delivery, IssueQuestion};
use app::modules::review::{criteria, ideas, variants};
use app::modules::teams::models::{IssueLabel, Label};
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::queue;
use laravel::storage;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::agents_world::{
    AgentsWorld, BACKLOG, CANCELED, DONE, IN_PROGRESS, TODO, TRIAGE, agents_world, fresh, props, tool,
};
use support::join;
use support::mcp::{call_tool, error_text};

const CRITERIA: [&str; 2] = [
    "Dado un usuario, cuando reserva, entonces recibe email",
    "Funciona en iPad",
];
const WHY: &str = "Los clientes preguntan por esto cada semana en el soporte.";

/// An issue of the agent with two criteria.
async fn world(app: &Application) -> laravel::Result<(AgentsWorld, Issue)> {
    let w = agents_world(app).await?;
    let issue = w.issue(500, "Reservar", TODO, Some(&w.agent), 0).await?;
    let ws = w.door(w.owner()).await?;
    criteria::replace(&ws, &issue, &CRITERIA.map(str::to_owned)).await?;
    Ok((w, issue))
}

async fn refused(app: &Application, user: &User, name: &str, arguments: Value) -> String {
    error_text(&call_tool(app, user, name, arguments).await).to_owned()
}

async fn hand_in(w: &AgentsWorld, by: &User, issue: &Issue, summary: &str) -> laravel::Result<Delivery> {
    let submission = Submission {
        summary: summary.to_owned(),
        preview_url: None,
        evidence: Vec::new(),
        share_with_client: false,
    };
    Ok(deliveries::submit(&w.door(by).await?, issue, &submission)
        .await?
        .expect("nothing to match"))
}

fn png() -> Attachment {
    Attachment::fake_image("captura.png", 4, 4)
}

fn len(value: &Value) -> usize {
    value.as_array().unwrap_or_else(|| panic!("not a list: {value}")).len()
}

async fn decide_page(app: &Application, w: &AgentsWorld) -> Value {
    props(&app.get("/decide").acting_as(w.owner()).await)
}

// ---- Criteria and appetite ----

#[laravel::test]
async fn criteria_are_kept_one_by_one(app: Application) -> laravel::Result<()> {
    let (w, issue) = world(&app).await?;
    let created = tool(
        &app,
        w.owner(),
        "issues-create",
        json!({
            "team_key": "AAA", "title": "Nueva", "appetite": "tarde",
            "acceptance_criteria": ["Dado x, Cuando y, Entonces z"],
        }),
    )
    .await;
    assert!(created["identifier"].as_str().unwrap().starts_with("AAA-"));
    let new = Issue::query().filter(Issue::title.eq("Nueva")).sole().await?;
    assert_eq!(new.appetite.as_deref(), Some("tarde"));
    let ws = w.door(w.owner()).await?;
    assert_eq!(criteria::of(&ws, &new).await?.len(), 1);

    let updated = tool(
        &app,
        w.owner(),
        "issues-update",
        json!({ "identifier": "AAA-500", "acceptance_criteria": ["Funciona en iPad", "- Dos", "Tres"], "appetite": "dia" }),
    )
    .await;
    let texts: Vec<&str> = updated["acceptance_criteria"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["Funciona en iPad", "Dos", "Tres"]);
    assert_eq!(fresh(&issue).await?.appetite.as_deref(), Some("dia"));

    app.post("/issues/AAA-500/criteria")
        .acting_as(w.owner())
        .json(json!({ "criteria": ["Solo uno"] }))
        .await
        .assert_redirect();
    assert_eq!(criteria::of(&ws, &issue).await?[0].text, "Solo uno");
    app.patch("/issues/AAA-500")
        .acting_as(w.owner())
        .json(json!({ "appetite": "un mes" }))
        .await
        .assert_invalid(&["appetite"]);
    Ok(())
}

// ---- Deliveries ----

#[laravel::test]
async fn work_goes_from_the_queue_to_done_through_review(app: Application) -> laravel::Result<()> {
    let queue = queue::fake().only::<DeliverAgentWebhook>();
    let (w, issue) = world(&app).await?;
    let ws = w.door(w.owner()).await?;
    app::modules::agents::identity::set_webhook(&ws, &w.agent, Some("https://93.184.216.34/hook".to_owned())).await?;
    let next = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(len(&next["acceptance_criteria"]), 2);
    let first = next["acceptance_criteria"][0]["id"].clone();
    let second = next["acceptance_criteria"][1]["id"].clone();
    let submit = "issues-submit";

    let without = json!({ "identifier": "AAA-500", "summary": "Hecho" });
    assert!(
        refused(&app, &w.agent, submit, without)
            .await
            .contains("Funciona en iPad")
    );
    let unknown =
        json!({ "identifier": "AAA-500", "summary": "Hecho", "evidence": [{ "criterion_id": 999_999, "met": true }] });
    refused(&app, &w.agent, submit, unknown).await;
    assert_eq!(Delivery::query().count().await?, 0);

    let sent = tool(
        &app,
        &w.agent,
        submit,
        json!({
            "identifier": "AAA-500", "summary": "Hecho", "preview_url": "https://pr-1.example.com",
            "evidence": [
                { "criterion_id": first, "met": true, "note": "test verde" },
                { "criterion": "funciona en ipad", "met": false },
            ],
        }),
    )
    .await;
    assert!(
        sent["summary"].as_str().unwrap().contains("1 criterion is not met"),
        "{sent}"
    );
    assert!(sent["upload"].to_string().contains("/api/deliveries/"), "{sent}");
    assert!(fresh(&issue).await?.in_review_since.is_some());
    assert_eq!(tool(&app, &w.agent, "issues-next", json!({})).await["mode"], "empty");
    let inbox = props(&app.get("/inbox").acting_as(w.owner()).await);
    assert!(inbox["feed"].to_string().contains("Reservar"));

    let approve = json!({ "identifier": "AAA-500", "decision": "approve" });
    assert!(
        refused(&app, &w.agent, "reviews-decide", approve.clone())
            .await
            .contains("A person")
    );
    let back = json!({ "identifier": "AAA-500", "decision": "return", "feedback": "Falla en iPad" });
    tool(&app, w.owner(), "reviews-decide", back).await;
    queue.assert_pushed_where::<DeliverAgentWebhook>(|job| job.event == "delivery.returned");

    let again = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(again["mode"], "resume");
    assert_eq!(again["last_review"]["feedback"], "Falla en iPad");
    let fixed = json!({
        "identifier": "AAA-500", "summary": "Arreglado",
        "evidence": [{ "criterion_id": first }, { "criterion_id": second }],
    });
    tool(&app, &w.agent, submit, fixed).await;
    tool(&app, w.owner(), "reviews-decide", approve).await;

    let done = fresh(&issue).await?;
    assert_eq!(done.workflow_state_id, w.state(DONE));
    assert!(done.in_review_since.is_none());
    let statuses = Delivery::query().order_by(Delivery::id).pluck(Delivery::status).await?;
    assert_eq!(statuses, ["returned", "approved"]);
    let metrics = tool(&app, w.owner(), "metrics-get", json!({})).await;
    assert_eq!(metrics["approved"], 1);
    assert_eq!(metrics["first_pass_rate"].as_f64(), Some(0.0));
    assert_eq!(metrics["avg_rounds"].as_f64(), Some(2.0));
    Ok(())
}

#[laravel::test]
async fn a_delivery_is_decided_once(app: Application) -> laravel::Result<()> {
    let (w, issue) = world(&app).await?;
    let delivery = hand_in(&w, &w.agent, &issue, "Hecho").await?;
    let ws = w.door(w.owner()).await?;

    // Both reviewers have it on their screen.
    deliveries::send_back(&ws, &delivery, "Falta el pie").await?;
    assert!(deliveries::approve(&ws, &delivery, None).await.is_err());

    assert_eq!(Delivery::find_or_fail(delivery.id).await?.status, "returned");
    assert_ne!(fresh(&issue).await?.workflow_state_id, w.state(DONE));
    Ok(())
}

#[laravel::test]
async fn handing_in_again_replaces_what_was_waiting(app: Application) -> laravel::Result<()> {
    let (w, issue) = world(&app).await?;
    hand_in(&w, &w.agent, &issue, "Primera").await?;
    hand_in(&w, &w.agent, &issue, "Segunda").await?;

    let page = decide_page(&app, &w).await;

    assert_eq!(len(&page["reviews"]), 1);
    assert_eq!(page["reviews"][0]["summary"], "Segunda");
    let statuses = Delivery::query().order_by(Delivery::id).pluck(Delivery::status).await?;
    assert_eq!(statuses, ["superseded", "submitted"]);
    Ok(())
}

#[laravel::test]
async fn guests_and_other_workspaces_decide_nothing(app: Application) -> laravel::Result<()> {
    let (w, issue) = world(&app).await?;
    let delivery = hand_in(&w, &w.agent, &issue, "Hecho").await?;
    let guest = User::factory().create().await?;
    join(&w.w.a.workspace, &guest, "guest").await?;
    let page = props(&app.get("/decide").acting_as(&guest).await);
    assert_eq!(len(&page["reviews"]), 1);
    assert_eq!(page["can_decide"], false);

    for action in ["approve", "return", "share"] {
        let url = format!("/deliveries/{}/{action}", delivery.id);
        let body = json!({ "feedback": "No", "shared": true });
        app.post(&url).acting_as(&guest).json(&body).await.assert_forbidden();
        app.post(&url)
            .acting_as(&w.w.b.user)
            .json(&body)
            .await
            .assert_not_found();
    }
    app.post(format!("/deliveries/{}/media", delivery.id))
        .acting_as(&guest)
        .attach("file", png())
        .await
        .assert_forbidden();
    let kept = Delivery::find_or_fail(delivery.id).await?;
    assert_eq!(kept.status, "submitted");
    assert!(!kept.shared_with_client);

    let evidence = CRITERIA.map(|text| json!({ "criterion": text, "met": true }));
    let mut own = json!({ "identifier": "AAA-500", "summary": "Mío", "evidence": evidence, "share_with_client": true });
    refused(&app, &guest, "issues-submit", own.clone()).await;
    assert_eq!(Delivery::query().count().await?, 1);
    own["share_with_client"] = json!(false);
    tool(&app, &guest, "issues-submit", own).await;
    Ok(())
}

async fn upload(app: &Application, token: &str, delivery: &Delivery, file: Attachment) -> TestResponse {
    app.post(format!("/api/deliveries/{}/media", delivery.id))
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json")
        .form([("caption", "Final")])
        .attach("file", file)
        .await
}

#[laravel::test]
async fn an_agent_uploads_a_screenshot_with_its_token(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let (w, issue) = world(&app).await?;
    let delivery = hand_in(&w, &w.agent, &issue, "Hecho").await?;

    let sent = upload(&app, &w.token, &delivery, png()).await;
    sent.assert_created();
    // The content decides, whatever the name says.
    let fake = Attachment::from_data(b"<svg onload=\"alert(1)\"></svg>".to_vec(), "x.png");
    upload(&app, &w.token, &delivery, fake).await.assert_unprocessable();
    upload(&app, "otro", &delivery, png()).await.assert_status(401);

    let id = sent.json()["id"].clone();
    let url = format!("/review/media/{}/{id}", delivery.id);
    app.get(&url)
        .acting_as(w.owner())
        .await
        .assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("x-content-type-options", "nosniff");
    app.get(&url)
        .acting_as(w.owner())
        .header("range", "bytes=0-3")
        .await
        .assert_status(206);
    app.get(&url).acting_as(&w.w.b.user).await.assert_not_found();
    app.get(format!("/review/media/{}/{id}", delivery.id + 1))
        .acting_as(w.owner())
        .await
        .assert_not_found();
    let page = decide_page(&app, &w).await;
    assert_eq!(page["reviews"][0]["media"][0]["url"], url);
    assert_eq!(page["reviews"][0]["media"][0]["name"], "Final");
    Ok(())
}

#[laravel::test]
async fn a_client_sees_the_media_of_what_was_shared_with_them(app: Application) -> laravel::Result<()> {
    storage::fake("local")?;
    let (w, mut issue) = world(&app).await?;
    update!(issue {
        project_id: w.w.project.id
    })
    .await?;
    let delivery = hand_in(&w, &w.agent, &issue, "Hecho").await?;
    let id = upload(&app, &w.token, &delivery, png()).await.json()["id"].clone();
    let url = format!("/review/media/{}/{id}", delivery.id);
    let stranger = create!(User::factory() { client_id: w.w.other_client.id }).await?;

    app.get(&url).acting_as(&w.w.contact).await.assert_not_found();
    app.post(format!("/deliveries/{}/share", delivery.id))
        .acting_as(w.owner())
        .json(json!({ "shared": true }))
        .await
        .assert_redirect();
    app.get(&url).acting_as(&w.w.contact).await.assert_ok();
    app.get(&url).acting_as(&stranger).await.assert_not_found();

    update!(issue {
        project_id: w.w.internal_project.id
    })
    .await?;
    app.get(&url).acting_as(&w.w.contact).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_client_gives_an_opinion_and_the_team_decides(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let issue = w.w.issue.clone();
    let page = async || props(&app.get("/portal/tareas/AAA-100").acting_as(&w.w.contact).await);
    let hidden = hand_in(&w, w.owner(), &issue, "Borrador interno").await?;
    assert_eq!(page().await["deliveries"], json!([]));
    let mut shown = hand_in(&w, w.owner(), &issue, "Así queda").await?;
    update!(shown {
        shared_with_client: true
    })
    .await?;

    let seen = page().await;
    assert_eq!(len(&seen["deliveries"]), 1);
    assert_eq!(seen["deliveries"][0]["summary"], "Así queda");
    let judge = async |delivery: &Delivery, by: &User, body: Value| {
        app.post(format!("/portal/tareas/AAA-100/entregas/{}/veredicto", delivery.id))
            .acting_as(by)
            .json(&body)
            .await
    };
    let approved = json!({ "verdict": "approved" });
    judge(&hidden, &w.w.contact, approved.clone()).await.assert_not_found();
    let stranger = create!(User::factory() { client_id: w.w.other_client.id }).await?;
    judge(&shown, &stranger, approved.clone()).await.assert_not_found();
    judge(&shown, &w.w.contact, json!({ "verdict": "changes" }))
        .await
        .assert_invalid(&["note"]);
    judge(&shown, &w.w.contact, approved).await.assert_redirect();

    let delivery = Delivery::find_or_fail(shown.id).await?;
    assert_eq!(delivery.client_verdict.as_deref(), Some("approved"));
    assert_eq!(delivery.status, "submitted", "the team approves");
    assert!(fresh(&issue).await?.in_review_since.is_some());
    Ok(())
}

#[laravel::test]
async fn links_follow_the_work_but_never_reach_the_client(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    w.issue(500, "Agenda", IN_PROGRESS, Some(&w.agent), 0).await?;
    let id = "AAA-500";
    let without = tool(
        &app,
        &w.agent,
        "issues-submit",
        json!({ "identifier": id, "summary": "Sin enlace" }),
    )
    .await;
    assert!(without["tip"].as_str().unwrap().contains("probar"));

    let design = json!({ "action": "add", "identifier": id, "name": "Maqueta", "url": "https://figma.test/z", "kind": "diseno" });
    tool(&app, &w.agent, "issues-resources", design).await;
    let sent = json!({ "identifier": id, "summary": "Hecho", "preview_url": "https://pr-9.test" });
    assert_eq!(tool(&app, &w.agent, "issues-submit", sent).await["tip"], Value::Null);
    let script = json!({ "identifier": id, "summary": "Hecho", "preview_url": "javascript:alert(1)" });
    refused(&app, &w.agent, "issues-submit", script).await;

    let page = decide_page(&app, &w).await;
    assert_eq!(page["reviews"][0]["preview_url"], "https://pr-9.test");
    assert_eq!(len(&page["reviews"][0]["links"]), 1);
    assert_eq!(page["reviews"][0]["links"][0]["kind"], "diseno");

    let back = json!({ "identifier": id, "decision": "return", "feedback": "Otra vuelta" });
    tool(&app, w.owner(), "reviews-decide", back).await;
    let next = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(next["links"][0]["url"], "https://pr-9.test");
    assert_eq!(next["links"][1]["url"], "https://figma.test/z");

    let internal = json!({ "action": "add", "identifier": "AAA-100", "name": "Interno", "url": "https://interno.test", "kind": "probar" });
    tool(&app, w.owner(), "issues-resources", internal).await;
    let portal = props(&app.get("/portal/tareas/AAA-100").acting_as(&w.w.contact).await);
    assert!(!portal.to_string().contains("interno.test"));
    Ok(())
}

// ---- Variants ----

#[laravel::test]
async fn variants_are_compared_and_one_wins(app: Application) -> laravel::Result<()> {
    let (w, issue) = world(&app).await?;
    let grok = w.another_agent("Grok").await?;

    let made = tool(
        &app,
        w.owner(),
        "variants-create",
        json!({ "identifier": "AAA-500", "assignees": ["Claude Code", "Grok", "me"] }),
    )
    .await;

    let labels: Vec<&str> = made["variants"]
        .as_array()
        .unwrap()
        .iter()
        .map(|variant| variant["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["A", "B", "C"]);
    let ws = w.door(w.owner()).await?;
    let all = variants::of(&ws, &issue).await?;
    let b = &all[1];
    assert_eq!(b.assignee_user_id, Some(grok.id));
    assert_eq!(criteria::of(&ws, b).await?.len(), 2);
    let next = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert!(
        next["issue"]["title"].as_str().unwrap().ends_with("· variant A"),
        "the intent left the queue: {next}"
    );

    let delivery = hand_in(&w, &grok, b, "Versión B").await?;
    let page = decide_page(&app, &w).await;
    assert_eq!(page["reviews"], json!([]), "they are compared, not reviewed one by one");
    assert_eq!(page["comparisons"][0]["identifier"], "AAA-500");
    assert_eq!(len(&page["comparisons"][0]["variants"]), 3);

    let decision = json!({ "identifier": "AAA-500", "winner": "b", "rationale": "Se entiende mejor en el iPad" });
    refused(&app, &grok, "decisions-record", decision.clone()).await;
    tool(&app, w.owner(), "decisions-record", decision).await;

    let all = variants::of(&ws, &issue).await?;
    let states: Vec<u64> = all.iter().map(|variant| variant.workflow_state_id).collect();
    assert_eq!(states, [w.state(CANCELED), w.state(DONE), w.state(CANCELED)]);
    assert_eq!(fresh(&issue).await?.workflow_state_id, w.state(DONE));
    let kept = Decision::query().sole().await?;
    assert_eq!(kept.rationale, "Se entiende mejor en el iPad");
    assert_eq!(Delivery::find_or_fail(delivery.id).await?.status, "approved");
    Ok(())
}

#[laravel::test]
async fn variants_are_not_work_of_the_client(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let ws = w.door(w.owner()).await?;
    let made = variants::create(&ws, &w.w.a.team, &w.w.issue, 2, &[], None).await?;
    let made = made.expect("two variants");
    let see = async |uri: String| app.get(&uri).acting_as(&w.w.contact).await;

    let intent = props(&see("/portal/tareas/AAA-100".to_owned()).await);
    assert_eq!(intent["group"], Value::Null, "still a task: {intent}");
    see(format!("/portal/tareas/{}", w.id(&made[0])))
        .await
        .assert_not_found();
    app.post(format!("/portal/tareas/{}/comentarios", w.id(&made[0])))
        .acting_as(&w.w.contact)
        .json(json!({ "body": "hola" }))
        .await
        .assert_not_found();
    let project = props(&see("/portal/proyectos/web-de-reservas".to_owned()).await);
    assert!(!project.to_string().contains("variant A"));
    let home = props(&see("/portal".to_owned()).await);
    assert_eq!(home["projects"][0]["progress"]["total"], 1);

    let nested = variants::create(&ws, &w.w.a.team, &made[0], 2, &[], None).await?;
    assert!(nested.is_err(), "a variant of a variant");
    let story = json!({ "project_slug": "web-de-reservas", "title": "Reservas", "tasks": [w.id(&made[0])] });
    refused(&app, w.owner(), "stories-save", story).await;
    Ok(())
}

// ---- Ideas ----

async fn propose(app: &Application, w: &AgentsWorld, title: &str, kind: &str) -> laravel::Result<Issue> {
    let arguments = json!({ "project_slug": "web-de-reservas", "title": title, "kind": kind, "why": WHY });
    tool(app, &w.agent, "ideas-propose", arguments).await;
    Issue::query().filter(Issue::title.eq(title)).sole().await
}

async fn labels_of(issue: &Issue) -> laravel::Result<Vec<String>> {
    let ids = IssueLabel::query()
        .filter(IssueLabel::issue_id.eq(issue.id))
        .pluck(IssueLabel::label_id)
        .await?;
    Label::query()
        .filter(Label::id.is_in(ids))
        .order_by(Label::name)
        .pluck(Label::name)
        .await
}

async fn settle(app: &Application, w: &AgentsWorld, idea: &Issue, body: Value) -> TestResponse {
    app.post(format!("/ideas/{}/decide", w.id(idea)))
        .acting_as(w.owner())
        .json(&body)
        .await
}

#[laravel::test]
async fn an_idea_waits_for_a_person_out_of_every_queue(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let idea = propose(&app, &w, "Exportar facturas a CSV", "historia").await?;

    assert_eq!(idea.workflow_state_id, w.state(TRIAGE));
    assert_eq!(idea.assignee_user_id, None);
    assert_eq!(idea.project_id, Some(w.w.project.id));
    assert_eq!(labels_of(&idea).await?, ["Idea"]);
    let page = decide_page(&app, &w).await;
    let shown = &page["ideas"][0];
    assert_eq!(shown["title"], "Exportar facturas a CSV");
    assert_eq!(shown["suggested"], "historia");
    assert_eq!(shown["proposed_by_agent"], true);
    assert_eq!(shown["why"], WHY);
    Ok(())
}

#[laravel::test]
async fn a_story_goes_to_the_backlog_and_a_task_to_do(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let story = propose(&app, &w, "Exportar facturas", "tarea").await?;
    let task = propose(&app, &w, "Arreglar el pie de página", "tarea").await?;

    settle(&app, &w, &story, json!({ "decision": "historia" }))
        .await
        .assert_redirect();
    settle(&app, &w, &task, json!({ "decision": "tarea" }))
        .await
        .assert_redirect();

    assert_eq!(fresh(&story).await?.workflow_state_id, w.state(BACKLOG));
    assert_eq!(labels_of(&story).await?, ["Historia", "Idea"]);
    assert_eq!(fresh(&task).await?.workflow_state_id, w.state(TODO));
    assert_eq!(decide_page(&app, &w).await["ideas"], json!([]));
    settle(&app, &w, &task, json!({ "decision": "descartar" }))
        .await
        .assert_not_found();
    let plain = w.issue(500, "Triaje", TRIAGE, None, 0).await?;
    settle(&app, &w, &plain, json!({ "decision": "tarea" }))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_discarded_idea_is_not_proposed_again(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let idea = propose(&app, &w, "Modo oscuro para el portal", "tarea").await?;
    let reason = "Los clientes no lo usan";
    settle(&app, &w, &idea, json!({ "decision": "descartar", "reason": reason }))
        .await
        .assert_redirect();
    assert_eq!(fresh(&idea).await?.workflow_state_id, w.state(CANCELED));

    let listed = tool(&app, &w.agent, "ideas-list", json!({ "status": "descartada" })).await;
    assert_eq!(listed["ideas"][0]["title"], "Modo oscuro para el portal");
    assert_eq!(listed["ideas"][0]["discard_reason"], reason);

    let again = json!({ "project_slug": "web-de-reservas", "title": "Modo  oscuro para el portal!", "why": WHY });
    let answer = call_tool(&app, &w.agent, "ideas-propose", again).await;
    assert!(answer.to_string().contains("already an idea like it"), "{answer}");
    Ok(())
}

#[laravel::test]
async fn few_ideas_wait_at_once_and_people_decide(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let mut waiting = Vec::new();
    for n in 1..=ideas::MOST_PENDING {
        waiting.push(propose(&app, &w, &format!("Idea número {n}"), "tarea").await?);
    }
    let more = json!({ "project_slug": "web-de-reservas", "title": "Una más", "why": WHY });
    let answer = call_tool(&app, &w.agent, "ideas-propose", more).await;
    assert!(answer.to_string().contains("already has 5 ideas"), "{answer}");
    assert!(!Issue::query().filter(Issue::title.eq("Una más")).exists().await?);

    let decision = json!({ "identifier": w.id(&waiting[0]), "decision": "tarea" });
    let answer = refused(&app, &w.agent, "ideas-decide", decision.clone()).await;
    assert!(answer.contains("A person decides"));
    tool(&app, w.owner(), "ideas-decide", decision).await;
    assert_eq!(fresh(&waiting[0]).await?.workflow_state_id, w.state(TODO));
    Ok(())
}

#[laravel::test]
async fn a_client_sees_an_idea_once_it_is_accepted(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let pending = propose(&app, &w, "Idea pendiente", "tarea").await?;
    let discarded = propose(&app, &w, "Idea descartada", "tarea").await?;
    let accepted = propose(&app, &w, "Idea aceptada", "tarea").await?;
    settle(&app, &w, &discarded, json!({ "decision": "descartar" }))
        .await
        .assert_redirect();
    settle(&app, &w, &accepted, json!({ "decision": "tarea" }))
        .await
        .assert_redirect();

    let project = app
        .get("/portal/proyectos/web-de-reservas")
        .acting_as(&w.w.contact)
        .await;
    let project = props(&project).to_string();
    assert!(!project.contains("Idea pendiente") && !project.contains("Idea descartada"));
    assert!(project.contains("Idea aceptada"));
    let see = async |issue: &Issue| {
        app.get(format!("/portal/tareas/{}", w.id(issue)))
            .acting_as(&w.w.contact)
            .await
    };
    see(&pending).await.assert_not_found();
    see(&discarded).await.assert_not_found();
    see(&accepted).await.assert_ok();
    Ok(())
}

// ---- Questions ----

async fn ask(app: &Application, w: &AgentsWorld, texts: &[&str]) -> laravel::Result<Vec<IssueQuestion>> {
    let questions: Vec<Value> = texts
        .iter()
        .map(|text| json!({ "text": text, "options": ["Sí", "No"] }))
        .collect();
    let arguments = json!({ "identifier": "AAA-500", "questions": questions });
    let sent = tool(app, &w.agent, "issues-ask", arguments).await;
    assert_eq!(sent["questions"], texts.len());
    IssueQuestion::query().order_by(IssueQuestion::position).get().await
}

async fn reply(app: &Application, by: &User, question: &IssueQuestion, answer: &str) -> TestResponse {
    app.post(format!("/questions/{}/answer", question.id))
        .acting_as(by)
        .json(json!({ "answer": answer }))
        .await
}

async fn answers(issue: &Issue) -> laravel::Result<Vec<String>> {
    Comment::query()
        .filter(Comment::issue_id.eq(issue.id) & Comment::body.like("Answers:%"))
        .order_by(Comment::id)
        .pluck(Comment::body)
        .await
}

#[laravel::test]
async fn questions_are_answered_one_by_one(app: Application) -> laravel::Result<()> {
    let (w, issue) = world(&app).await?;
    let asked = ask(&app, &w, &["¿Sale del TPV?", "¿Quién puede cerrar?"]).await?;
    let shown = props(&app.get("/issues/AAA-500").acting_as(w.owner()).await);
    assert_eq!(len(&shown["review"]["questions"]), 2);
    assert_eq!(shown["review"]["questions"][0]["options"], json!(["Sí", "No"]));
    assert_eq!(len(&decide_page(&app, &w).await["questions"][0]["items"]), 2);

    reply(&app, w.owner(), &asked[0], "Sí").await.assert_redirect();
    assert!(fresh(&issue).await?.waiting_reply_since.is_some());
    assert!(answers(&issue).await?.is_empty());

    reply(&app, w.owner(), &asked[1], "Solo Admin").await.assert_redirect();
    let told = answers(&issue).await?;
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("→ Sí") && told[0].contains("→ Solo Admin"), "{told:?}");
    assert!(fresh(&issue).await?.waiting_reply_since.is_none());

    let next = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(next["questions"][1]["answer"], "Solo Admin");

    reply(&app, w.owner(), &asked[1], "También Marco")
        .await
        .assert_redirect();
    let told = &answers(&issue).await?[1];
    assert!(told.contains("→ También Marco"), "a changed answer is told again");
    assert!(!told.contains("¿Sale del TPV?"), "and it alone: {told}");
    Ok(())
}

#[laravel::test]
async fn questions_are_answered_over_mcp_by_people(app: Application) -> laravel::Result<()> {
    let (w, _) = world(&app).await?;
    let asked = ask(&app, &w, &["A", "B"]).await?;
    let listed = tool(&app, w.owner(), "questions-list", json!({})).await;
    assert_eq!(listed["summary"], "Questions waiting: 2, in AAA-500.");
    assert_eq!(listed["issues"][0]["questions"][0]["id"], asked[0].id);

    let answer = json!({ "id": asked[0].id, "answer": "Sí" });
    refused(&app, &w.agent, "questions-answer", answer.clone()).await;
    assert_eq!(tool(&app, w.owner(), "questions-answer", answer).await["open_left"], 1);
    Ok(())
}

#[laravel::test]
async fn nobody_from_outside_answers(app: Application) -> laravel::Result<()> {
    let (w, _) = world(&app).await?;
    let asked = ask(&app, &w, &["¿X?"]).await?;
    let guest = User::factory().create().await?;
    join(&w.w.a.workspace, &guest, "guest").await?;

    reply(&app, &w.w.b.user, &asked[0], "hack").await.assert_not_found();
    reply(&app, &guest, &asked[0], "hack").await.assert_forbidden();
    let other = json!({ "id": asked[0].id, "answer": "hack" });
    refused(&app, &w.w.b.user, "questions-answer", other).await;

    assert_eq!(IssueQuestion::find_or_fail(asked[0].id).await?.answer, None);
    Ok(())
}
