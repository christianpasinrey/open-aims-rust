//! The portal of a client's contact, from HaTRuM's fork (`PortalTest`, `PortalPreviewTest`,
//! `ClientInvitationAcceptTest`, `StaffNotificationsTest`, `CommentWriteTest`).

mod support;

use app::models::User;
use app::modules::clients::mails::ClientCommentedMail;
use app::modules::clients::models::{Client, ClientInvitation};
use app::modules::issues::models::{Comment, Issue};
use app::modules::projects::models::Project;
use app::modules::workspaces::models::WorkspaceMember;
use app::oauth::tokens;
use laravel::http::client;
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::clients_world::{ClientsWorld, clients_world};
use support::join;

const TODO: usize = 2;
const IN_PROGRESS: usize = 3;
const DONE: usize = 4;
const CANCELED: usize = 5;
const PASSWORD: &str = "una-clave-larga-123";

fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

/// The world with a story ("Reservas online", AAA-200) of one task (AAA-201) next to the loose task
/// AAA-100, and an issue of the other client (AAA-300) and of the internal project (AAA-301).
struct Portal {
    w: ClientsWorld,
    epic: Issue,
    child: Issue,
}

async fn portal(app: &Application) -> laravel::Result<Portal> {
    let w = clients_world(app).await?;
    let issue = async |number: u64, title: &str, project: &Project, parent: Option<u64>, state: usize| {
        Issue::factory()
            .in_team(&w.a.team, &w.a.states[state], &w.a.user)
            .create()
            .number(number)
            .title(title)
            .project_id(project.id)
            .parent_issue_id(parent)
            .await
    };
    let epic = issue(200, "Reservas online", &w.project, None, TODO).await?;
    let child = issue(201, "Formulario de cita", &w.project, Some(epic.id), IN_PROGRESS).await?;
    issue(300, "Cosa de Ana", &w.other_project, None, TODO).await?;
    issue(301, "Refactor interno", &w.internal_project, None, TODO).await?;
    Ok(Portal { w, epic, child })
}

async fn comment_by(user: &User, issue: &Issue, body: &str, visibility: &str) -> laravel::Result<Comment> {
    create!(Comment::factory() { issue_id: issue.id, user_id: user.id, body: body, visibility: visibility }).await
}

#[laravel::test]
async fn home_lists_only_the_clients_projects(app: Application) -> laravel::Result<()> {
    let p = portal(&app).await?;

    let page = props(&app.get("/portal").acting_as(&p.w.contact).await);

    assert_eq!(page["client"]["name"], "Clínica Ejemplo SL");
    assert_eq!(page["projects"].as_array().unwrap().len(), 1);
    assert_eq!(page["projects"][0]["slug"], "web-de-reservas");
    assert_eq!(
        page["projects"][0]["progress"],
        json!({ "total": 2, "completed": 0, "percent": 0 }),
        "the epic is not one more task"
    );
    assert_eq!(page["portal_preview"], Value::Null);
    assert_eq!(page["workspace"], Value::Null);
    assert_eq!(page["user_workspaces"], json!([]));
    Ok(())
}

#[laravel::test]
async fn an_archived_client_locks_its_contacts_out_and_the_team_goes_back_to_the_app(
    app: Application,
) -> laravel::Result<()> {
    let mut p = portal(&app).await?;
    app.get("/portal")
        .acting_as(&p.w.a.user)
        .await
        .assert_redirect_to("/issues");

    let client = &mut p.w.client;
    update!(client {
        archived_at: laravel::now()
    })
    .await?;

    app.get("/portal").acting_as(&p.w.contact).await.assert_forbidden();
    app.get("/portal/tareas/AAA-100")
        .acting_as(&p.w.contact)
        .await
        .assert_forbidden();
    app.get("/portal").await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn a_project_shows_stories_with_their_tasks_and_the_loose_ones_apart(app: Application) -> laravel::Result<()> {
    let p = portal(&app).await?;

    let page = props(
        &app.get("/portal/proyectos/web-de-reservas")
            .acting_as(&p.w.contact)
            .await,
    );

    assert_eq!(page["areas"], json!([]));
    assert_eq!(page["stories"].as_array().unwrap().len(), 1);
    assert_eq!(page["stories"][0]["title"], "Reservas online");
    assert_eq!(page["stories"][0]["status"], "En curso");
    assert_eq!(page["stories"][0]["tasks"][0]["title"], "Formulario de cita");
    assert_eq!(page["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(page["tasks"][0]["title"], "Exportar PDF");
    Ok(())
}

#[laravel::test]
async fn the_rest_of_the_workspace_does_not_exist_for_the_client(app: Application) -> laravel::Result<()> {
    let p = portal(&app).await?;

    for uri in [
        "/portal/proyectos/app-de-ana",
        "/portal/proyectos/interno",
        "/portal/tareas/AAA-300",
        "/portal/tareas/AAA-301",
        "/portal/tareas/AAA-1",
        "/portal/tareas/BBB-1",
        "/portal/tareas/nada",
    ] {
        app.get(uri).acting_as(&p.w.contact).await.assert_not_found();
    }
    app.post("/portal/tareas/AAA-300/comentarios")
        .acting_as(&p.w.contact)
        .json(json!({ "body": "x" }))
        .await
        .assert_not_found();
    assert_eq!(Comment::query().count().await?, 0);
    Ok(())
}

/// Archived or trashed work, and that of a trashed project, is not shown either.
#[laravel::test]
async fn archived_and_trashed_work_disappears(app: Application) -> laravel::Result<()> {
    let mut p = portal(&app).await?;
    let issue = &mut p.w.issue;
    update!(issue {
        archived_at: laravel::now()
    })
    .await?;
    let child = &mut p.child;
    update!(child {
        deleted_at: laravel::now()
    })
    .await?;

    for uri in ["/portal/tareas/AAA-100", "/portal/tareas/AAA-201"] {
        app.get(uri).acting_as(&p.w.contact).await.assert_not_found();
    }
    let project = &mut p.w.project;
    update!(project {
        deleted_at: laravel::now()
    })
    .await?;
    app.get("/portal/tareas/AAA-200")
        .acting_as(&p.w.contact)
        .await
        .assert_not_found();
    assert_eq!(
        props(&app.get("/portal").acting_as(&p.w.contact).await)["projects"],
        json!([])
    );
    Ok(())
}

#[laravel::test]
async fn a_task_shows_an_allow_list_and_never_what_is_internal(app: Application) -> laravel::Result<()> {
    let mut p = portal(&app).await?;
    let child = &mut p.child;
    update!(child {
        description: "Nota interna: el agente usará Redis",
        client_summary: "Ya puedes pedir cita desde la web.",
        estimate: 8.0,
        due_date: "2027-02-03".parse::<laravel::time::civil::Date>().unwrap(),
    })
    .await?;
    comment_by(&p.w.a.user, &p.child, "nota secreta", "internal").await?;
    comment_by(&p.w.a.user, &p.child, "hola cliente", "client").await?;
    comment_by(&p.w.contact, &p.child, "hola equipo", "client").await?;

    let response = app.get("/portal/tareas/AAA-201").acting_as(&p.w.contact).await;
    let text = response.text();
    for internal in ["Redis", "nota secreta", "2027-02-03", p.w.a.user.email.as_str()] {
        assert!(!text.contains(internal), "{internal} reached the client");
    }
    let page = props(&response);
    let mut keys: Vec<&str> = page["task"].as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "description",
            "epic",
            "identifier",
            "project",
            "state",
            "title",
            "updated_at"
        ]
    );
    assert_eq!(page["task"]["description"], "Ya puedes pedir cita desde la web.");
    assert_eq!(page["task"]["epic"]["title"], "Reservas online");
    assert_eq!(page["group"], Value::Null);
    let comments = page["comments"].as_array().unwrap();
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[0]["body"], "hola cliente");
    assert_eq!(comments[0]["is_mine"], false);
    assert_eq!(comments[0]["from_client"], false);
    assert_eq!(comments[0]["author"], p.w.a.user.name.split(' ').next().unwrap());
    assert_eq!(comments[1]["is_mine"], true);
    assert_eq!(comments[1]["author"], p.w.contact.name.as_str());

    // A parent in another project is not the client's to know.
    let internal = Issue::query().filter(Issue::number.eq(301_u64)).first_or_fail().await?;
    let loose = &mut p.w.issue;
    update!(loose {
        parent_issue_id: internal.id
    })
    .await?;
    let page = props(&app.get("/portal/tareas/AAA-100").acting_as(&p.w.contact).await);
    assert_eq!(page["task"]["epic"], Value::Null);
    Ok(())
}

/// Done is what its tasks say, never what someone marked on the epic.
#[laravel::test]
async fn an_epic_says_when_it_is_due_and_when_it_was_finished(app: Application) -> laravel::Result<()> {
    let mut p = portal(&app).await?;
    let states: Vec<u64> = p.w.a.states.iter().map(|state| state.id).collect();
    let contact = p.w.contact.clone();
    let story = async || {
        let page = props(&app.get("/portal/proyectos/web-de-reservas").acting_as(&contact).await);
        (
            page["stories"][0]["status"].clone(),
            page["stories"][0]["delivery"].clone(),
        )
    };
    let (epic, child) = (&mut p.epic, &mut p.child);
    assert_eq!(story().await, (json!("En curso"), Value::Null));

    update!(epic {
        due_date: "2027-01-15".parse::<laravel::time::civil::Date>().unwrap()
    })
    .await?;
    assert_eq!(story().await.1, json!({ "date": "2027-01-15", "done": false }));

    let finished: Timestamp = "2027-01-10T10:00:00Z".parse().unwrap();
    update!(epic {
        workflow_state_id: states[DONE],
        completed_at: finished
    })
    .await?;
    assert_eq!(
        story().await,
        (json!("En curso"), Value::Null),
        "it still has work to do"
    );

    update!(child {
        workflow_state_id: states[DONE]
    })
    .await?;
    assert_eq!(
        story().await,
        (json!("Terminada"), json!({ "date": "2027-01-10", "done": true }))
    );
    update!(epic {
        workflow_state_id: states[TODO]
    })
    .await?;
    assert_eq!(
        story().await,
        (json!("Terminada"), Value::Null),
        "no date still to come"
    );

    update!(epic {
        workflow_state_id: states[CANCELED]
    })
    .await?;
    update!(child {
        workflow_state_id: states[CANCELED]
    })
    .await?;
    assert_eq!(story().await, (json!("Cancelada"), Value::Null));
    Ok(())
}

#[laravel::test]
async fn a_client_comments_and_the_responsible_are_told(app: Application) -> laravel::Result<()> {
    let mut p = portal(&app).await?;
    let mail = mail::fake();
    let comment = async |body: &str| {
        app.post("/portal/tareas/AAA-100/comentarios")
            .acting_as(&p.w.contact)
            .json(json!({ "body": body, "visibility": "internal" }))
            .await
    };
    let recipients = |from: usize| -> Vec<String> {
        let mut to: Vec<String> = mail.queued::<ClientCommentedMail>()[from..]
            .iter()
            .map(|sent| sent.to()[0].email().to_owned())
            .collect();
        to.sort();
        to
    };

    comment("¿Para cuándo?").await.assert_redirect();
    let written = Comment::query().first_or_fail().await?;
    assert_eq!(written.body, "¿Para cuándo?");
    assert_eq!(written.visibility, "client");
    assert_eq!(written.user_id, p.w.contact.id);
    assert_eq!(
        recipients(0),
        [p.w.a.user.email.clone()],
        "the owner when nobody is responsible"
    );

    let assignee = User::factory().create().await?;
    let lead = User::factory().create().await?;
    for user in [&assignee, &lead] {
        join(&p.w.a.workspace, user, "member").await?;
    }
    let (issue, project) = (&mut p.w.issue, &mut p.w.project);
    update!(issue {
        assignee_user_id: assignee.id
    })
    .await?;
    update!(project { lead_user_id: lead.id }).await?;
    comment("Hola").await.assert_redirect();
    let mut expected = vec![assignee.email, lead.email];
    expected.sort();
    assert_eq!(recipients(1), expected);

    comment("").await.assert_invalid(&["body"]);
    Ok(())
}

#[laravel::test]
async fn the_team_comments_inside_or_for_the_client(app: Application) -> laravel::Result<()> {
    let p = portal(&app).await?;
    let mail = mail::fake();
    let post = async |identifier: &str, body: Value| {
        app.post(format!("/issues/{identifier}/comments"))
            .acting_as(&p.w.a.user)
            .json(body)
            .await
    };

    post("AAA-100", json!({ "body": "interno" })).await.assert_redirect();
    post("AAA-100", json!({ "body": "para ti", "visibility": "client" }))
        .await
        .assert_redirect();
    post("AAA-301", json!({ "body": "x", "visibility": "client" }))
        .await
        .assert_invalid(&["visibility"]);
    post("AAA-100", json!({ "body": "x", "visibility": "todos" }))
        .await
        .assert_invalid(&["visibility"]);
    post("BBB-1", json!({ "body": "x" })).await.assert_not_found();

    let written: Vec<(String, String)> = Comment::query()
        .order_by(Comment::id)
        .get()
        .await?
        .into_iter()
        .map(|comment| (comment.body, comment.visibility))
        .collect();
    assert_eq!(
        written,
        [
            ("interno".into(), "internal".into()),
            ("para ti".into(), "client".into())
        ]
    );
    assert!(mail.queued::<ClientCommentedMail>().is_empty());

    comment_by(&p.w.contact, &p.w.issue, "gracias", "client").await?;
    let page = props(&app.get("/issues/AAA-100").acting_as(&p.w.a.user).await);
    assert_eq!(page["issue"]["project"]["has_client"], true);
    assert_eq!(page["comments"][1]["visibility"], "client");
    assert_eq!(page["comments"][1]["from_client"], false);
    assert_eq!(page["comments"][2]["from_client"], true);
    assert_eq!(page["comments"][2]["user"]["name"], p.w.contact.name.as_str());
    Ok(())
}

#[laravel::test]
async fn the_team_writes_the_summary_and_knows_which_dates_the_client_sees(app: Application) -> laravel::Result<()> {
    let p = portal(&app).await?;
    let user = &p.w.a.user;

    app.patch("/issues/AAA-200")
        .acting_as(user)
        .json(json!({ "client_summary": "Reserva desde el móvil", "due_date": "2027-01-15" }))
        .await
        .assert_redirect();

    let issue = async |identifier: &str| {
        props(&app.get(format!("/issues/{identifier}")).acting_as(user).await)["issue"].clone()
    };
    assert_eq!(issue("AAA-200").await["client_summary"], "Reserva desde el móvil");
    assert_eq!(issue("AAA-200").await["client_sees_due_date"], true);
    assert_eq!(issue("AAA-100").await["client_sees_due_date"], false);
    assert_eq!(issue("AAA-301").await["client_sees_due_date"], false);
    let backlog = props(&app.get("/projects/web-de-reservas/backlog").acting_as(user).await);
    assert_eq!(backlog["epics"][0]["client_sees_due_date"], true);
    Ok(())
}

async fn invitation(client: &Client, email: &str, token: &str) -> laravel::Result<ClientInvitation> {
    create!(ClientInvitation {
        client_id: client.id,
        email: email,
        token_hash: tokens::hash(token),
        expires_at: laravel::now().timestamp() + 24_i64.hours(),
    })
    .await
}

fn account() -> Value {
    json!({ "name": "Gerente Clínica", "password": PASSWORD, "password_confirmation": PASSWORD })
}

#[laravel::test]
async fn an_invitation_makes_a_verified_contact_once(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let _http = client::fake().with("api.pwnedpasswords.com/*", "");
    invitation(&w.client, "gerente@clinica.test", "tok").await?;

    let page = app.get("/portal/invitacion/tok").await;
    page.assert_ok().assert_header("referrer-policy", "same-origin");
    assert_eq!(props(&page)["email"], "gerente@clinica.test");
    assert_eq!(props(&page)["client_name"], "Clínica Ejemplo SL");

    let mut form = account();
    form["email"] = json!("otro@sitio.test");
    app.post("/portal/invitacion/tok")
        .json(form)
        .await
        .assert_redirect_to("/portal")
        .assert_authenticated();
    let user = User::query()
        .filter(User::email.eq("gerente@clinica.test"))
        .first_or_fail()
        .await?;
    assert_eq!(user.client_id, Some(w.client.id));
    assert!(user.email_verified_at.is_some());
    assert!(
        !WorkspaceMember::query()
            .filter(WorkspaceMember::user_id.eq(user.id))
            .exists()
            .await?
    );

    app.post("/logout").await;
    app.get("/portal/invitacion/tok").await.assert_not_found();
    app.post("/portal/invitacion/tok")
        .json(account())
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_invitation_never_takes_over_an_account_nor_outlives_its_term(app: Application) -> laravel::Result<()> {
    let mut w = clients_world(&app).await?;
    let _http = client::fake().with("api.pwnedpasswords.com/*", "");
    invitation(&w.client, &w.a.user.email, "ajeno").await?;
    invitation(&w.client, "nueva@clinica.test", "tok").await?;

    app.post("/portal/invitacion/ajeno")
        .json(account())
        .await
        .assert_invalid(&["email"]);
    assert_eq!(User::find(w.a.user.id).await?.unwrap().client_id, None);
    // A refusal leaves the invitation as it was.
    app.get("/portal/invitacion/ajeno").await.assert_ok();

    app.get("/portal/invitacion/otro").await.assert_not_found();
    let client = &mut w.client;
    update!(client {
        archived_at: laravel::now()
    })
    .await?;
    app.get("/portal/invitacion/tok").await.assert_not_found();
    update!(client {
        archived_at: None::<Timestamp>
    })
    .await?;
    app.get("/portal/invitacion/tok").await.assert_ok();
    app.travel(25.hours());
    app.get("/portal/invitacion/tok").await.assert_not_found();
    app.post("/portal/invitacion/tok")
        .json(account())
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_member_looks_as_the_client_and_writes_nothing(app: Application) -> laravel::Result<()> {
    let p = portal(&app).await?;
    let user = &p.w.a.user;
    let start = format!("/clients/{}/preview", p.w.client.id);
    comment_by(user, &p.w.issue, "Del equipo", "client").await?;
    comment_by(&p.w.contact, &p.w.issue, "Del cliente", "client").await?;
    comment_by(user, &p.w.issue, "Secreto interno", "internal").await?;

    let started = app.post(&start).acting_as(user).await;
    started.assert_redirect_to("/portal");
    let as_client = |uri: &str| {
        app.get(uri)
            .acting_as(user)
            .with_session(json!({ "portal_preview_client_id": p.w.client.id }))
    };

    let home = props(&as_client("/portal").await);
    assert_eq!(home["client"]["name"], "Clínica Ejemplo SL");
    assert_eq!(home["portal_preview"]["client_id"], p.w.client.id);
    assert_eq!(home["portal_preview"]["contact_name"], p.w.contact.name.as_str());
    let task = as_client("/portal/tareas/AAA-100").await;
    assert!(!task.text().contains("Secreto interno"));
    assert_eq!(props(&task)["comments"][0]["is_mine"], false);
    assert_eq!(props(&task)["comments"][1]["is_mine"], true);
    as_client("/portal/tareas/AAA-300").await.assert_not_found();
    as_client("/portal/proyectos/interno").await.assert_not_found();
    as_client("/clients").await.assert_ok();

    app.post("/portal/tareas/AAA-100/comentarios")
        .acting_as(user)
        .with_session(json!({ "portal_preview_client_id": p.w.client.id }))
        .json(json!({ "body": "Hola" }))
        .await
        .assert_redirect();
    assert_eq!(Comment::query().count().await?, 3);

    app.delete(&start)
        .acting_as(user)
        .await
        .assert_redirect_to(&format!("/clients/{}", p.w.client.id));
    Ok(())
}

#[laravel::test]
async fn looking_as_a_client_needs_the_role_the_workspace_and_an_active_client(
    app: Application,
) -> laravel::Result<()> {
    let mut p = portal(&app).await?;
    let start = format!("/clients/{}/preview", p.w.client.id);
    let guest = User::factory().create().await?;
    join(&p.w.a.workspace, &guest, "guest").await?;
    let looking = async |user: &User, client_id: u64| {
        app.get("/portal")
            .acting_as(user)
            .with_session(json!({ "portal_preview_client_id": client_id }))
            .await
    };

    app.post(&start).acting_as(&guest).await.assert_forbidden();
    app.post(&start).acting_as(&p.w.b.user).await.assert_not_found();
    // A session that says so is not enough.
    looking(&guest, p.w.client.id).await.assert_redirect_to("/issues");
    looking(&p.w.b.user, p.w.client.id).await.assert_redirect_to("/issues");
    let own = looking(&p.w.contact, p.w.other_client.id).await;
    assert_eq!(props(&own)["client"]["name"], "Clínica Ejemplo SL");
    assert_eq!(props(&own)["portal_preview"], Value::Null);

    let client = &mut p.w.client;
    update!(client {
        archived_at: laravel::now()
    })
    .await?;
    app.post(&start).acting_as(&p.w.a.user).await.assert_status(409);
    looking(&p.w.a.user, p.w.client.id).await.assert_redirect_to("/issues");
    Ok(())
}
