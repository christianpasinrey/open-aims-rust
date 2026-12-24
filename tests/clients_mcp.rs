//! The client tools, `stories-save` and what the fork added to the issue tools (`ClientsWriteToolsTest`,
//! `ClientsReadToolsTest`, `PlanAndPortalToolsTest`, `StoriesTest`).

mod support;

use app::models::User;
use app::modules::clients::models::{Client, ClientInvitation};
use app::modules::issues::models::{Comment, Issue};
use app::modules::projects::models::Project;
use app::modules::teams::models::Team;
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::clients_world::{ClientsWorld, clients_world};
use support::offers_world::offers_world;
use support::{join, mcp};

async fn done(app: &Application, by: &User, tool: &str, arguments: Value) -> Value {
    let result = mcp::call_tool(app, by, tool, arguments).await;
    assert_ne!(result["isError"], true, "{tool}: {result}");
    mcp::payload(&result)
}

async fn refused(app: &Application, by: &User, tool: &str, arguments: Value, why: &str) {
    let result = mcp::call_tool(app, by, tool, arguments).await;
    assert_eq!(result["isError"], true, "{tool}: {result}");
    let text = mcp::error_text(&result);
    assert!(text.contains(why), "{tool}: {text}");
}

async fn janus(w: &ClientsWorld) -> laravel::Result<Team> {
    create!(Team::factory() { workspace_id: w.a.workspace.id, key: "JAN", name: "Janus" }).await
}

/// The fixtures number their issues by hand.
async fn number_from_1000(w: &ClientsWorld) -> laravel::Result<()> {
    update!(Team::query().filter(Team::id.eq(w.a.team.id)) { issue_counter: 1000_u64 }).await?;
    Ok(())
}

async fn reload(project: &Project) -> laravel::Result<Project> {
    Project::query()
        .filter(Project::id.eq(project.id))
        .first_or_fail()
        .await
}

#[laravel::test]
async fn creates_clients_and_leads(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let me = &w.a.user;
    janus(&w).await?;
    let made = done(
        &app,
        me,
        "clients-create",
        json!({
            "name": "Hotel Mar Azul", "type": "empresa", "status": "lead", "contact_name": "Lucía Gómez",
            "projects": ["interno"], "teams": ["aaa", "Janus"],
        }),
    )
    .await;
    assert_eq!(made["client"]["contact_name"], "Lucía Gómez");
    assert_eq!(made["client"]["email"], Value::Null);
    assert_eq!(
        made["summary"],
        "Lead “Hotel Mar Azul” created — projects: interno; teams: AAA, JAN."
    );
    assert_eq!(
        reload(&w.internal_project).await?.client_id,
        made["client"]["id"].as_u64()
    );

    let person = json!({ "name": "María José  Ruiz Sanz", "email": "mj@ruiz.test", "contact_name": "ignorado" });
    let person = done(&app, me, "clients-create", person).await;
    let id = person["client"]["id"].as_u64().unwrap();
    let person = Client::query().filter(Client::id.eq(id)).first_or_fail().await?;
    assert_eq!(person.status, "cliente");
    assert_eq!(person.first_name.as_deref(), Some("María"));
    assert_eq!(person.last_name.as_deref(), Some("José Ruiz Sanz"));
    assert_eq!(person.contact_name, None);

    let before = Client::query().count().await?;
    for (arguments, why) in [
        (json!({ "name": "Sin Email" }), "needs an email"),
        (json!({ "name": "X", "email": "no-es-un-email" }), "email"),
        (json!({ "name": "Otra", "email": "ana@otra.test" }), "email"),
        (
            json!({ "name": "X", "status": "lead", "projects": ["web-de-reservas"] }),
            "another client's",
        ),
        (json!({ "name": "X", "status": "lead", "teams": ["BBB"] }), "BBB"),
    ] {
        refused(&app, me, "clients-create", arguments, why).await;
    }
    assert_eq!(Client::query().count().await?, before);
    assert_eq!(reload(&w.project).await?.client_id, Some(w.client.id));
    Ok(())
}

#[laravel::test]
async fn changes_only_what_it_is_given(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let me = &w.a.user;
    janus(&w).await?;
    let lead = json!({ "name": "Bodega Sol", "type": "empresa", "status": "lead" });
    let lead = done(&app, me, "clients-create", lead).await;
    let to_client = json!({ "client": "Bodega", "status": "cliente" });
    refused(&app, me, "clients-update", to_client, "needs an email").await;
    let to_client = json!({
        "client": lead["client"]["id"], "status": "cliente", "email": "hola@bodegasol.test", "add_teams": ["AAA", "JAN"],
    });
    let changed = done(&app, me, "clients-update", to_client).await;
    assert_eq!(changed["client"]["status"], "cliente");
    assert_eq!(changed["client"]["teams"].as_array().unwrap().len(), 2);
    let changed = done(
        &app,
        me,
        "clients-update",
        json!({ "client": "bodega sol", "remove_teams": ["aaa"] }),
    )
    .await;
    assert_eq!(changed["client"]["teams"], json!([{ "key": "JAN", "name": "Janus" }]));

    done(
        &app,
        me,
        "clients-update",
        json!({ "client": "clinica ejemplo", "phone": "981 000 000", "contact_name": "Dra. Mateo" }),
    )
    .await;
    let clinic = Client::query()
        .filter(Client::id.eq(w.client.id))
        .first_or_fail()
        .await?;
    assert_eq!(clinic.phone.as_deref(), Some("981 000 000"));
    assert_eq!(clinic.company_name.as_deref(), Some("Clínica Ejemplo SL"));
    assert_eq!(clinic.email.as_deref(), Some("contacto@clinica.test"));
    Ok(())
}

#[laravel::test]
async fn archives_a_client_and_moves_projects_only_by_unlinking_first(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let me = &w.a.user;
    let names = async |arguments: Value| -> Vec<String> {
        let list = done(&app, me, "clients-list", arguments).await;
        let clients = list["clients"].as_array().unwrap();
        clients
            .iter()
            .map(|client| client["name"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names(json!({})).await, ["Ana Pérez", "Clínica Ejemplo SL"]);
    assert_eq!(names(json!({ "query": "clinica" })).await, ["Clínica Ejemplo SL"]);

    done(
        &app,
        me,
        "clients-update",
        json!({ "client": "Ana Pérez", "status": "archivado" }),
    )
    .await;
    assert_eq!(names(json!({})).await, ["Clínica Ejemplo SL"]);
    assert_eq!(names(json!({ "include_archived": true })).await.len(), 2);
    let back = done(
        &app,
        me,
        "clients-update",
        json!({ "client": "Ana Pérez", "status": "lead" }),
    )
    .await;
    assert_eq!(back["client"]["status"], "lead");

    let take = json!({ "client": "Ana", "add_projects": ["web-de-reservas"] });
    refused(&app, me, "clients-update", take.clone(), "another client's").await;
    let drop = json!({ "client": "Ana", "remove_projects": ["web-de-reservas"] });
    refused(&app, me, "clients-update", drop, "Not linked to Ana Pérez").await;
    let drop = json!({ "client": "Clínica", "remove_projects": ["web-de-reservas"] });
    done(&app, me, "clients-update", drop).await;
    done(&app, me, "clients-update", take).await;
    assert_eq!(reload(&w.project).await?.client_id, Some(w.other_client.id));
    Ok(())
}

#[laravel::test]
async fn the_client_tools_ask_when_unsure_and_keep_to_their_workspace(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let _mail = mail::fake();
    let guest = User::factory().create().await?;
    join(&w.a.workspace, &guest, "guest").await?;
    let member = User::factory().create().await?;
    join(&w.a.workspace, &member, "member").await?;
    create!(Client::factory() { workspace_id: w.a.workspace.id, company_name: "Ana Hermanos", email: "h@ana.test" })
        .await?;
    create!(Client::factory() { workspace_id: w.b.workspace.id, company_name: "Ajena SA", email: "a@ajena.test" })
        .await?;

    for (tool, arguments) in [
        ("clients-update", json!({ "phone": "1" })),
        ("clients-invite", json!({ "email": "n@n.test", "confirm": true })),
        (
            "clients-revoke-contact",
            json!({ "contact": "portal@clinica.test", "confirm": true }),
        ),
    ] {
        let of = |client: &str| {
            let mut arguments = arguments.clone();
            arguments["client"] = json!(client);
            arguments
        };
        refused(&app, &w.a.user, tool, of("Ana"), "Several clients match").await;
        refused(&app, &w.a.user, tool, of("Ajena"), "No client matches").await;
        assert_eq!(mcp::call_tool(&app, &guest, tool, of("Clínica")).await["isError"], true);
        if tool != "clients-update" {
            assert_eq!(
                mcp::call_tool(&app, &member, tool, of("Clínica")).await["isError"],
                true
            );
        }
    }
    let new = json!({ "name": "X", "status": "lead" });
    assert_eq!(
        mcp::call_tool(&app, &guest, "clients-create", new).await["isError"],
        true
    );
    assert_eq!(ClientInvitation::query().count().await?, 0);
    assert_eq!(User::query().filter(User::disabled_at.is_not_null()).count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn invites_and_revokes_only_once_confirmed(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let me = &w.a.user;
    let sent = mail::fake();
    let mut invite = json!({ "client": "clinica", "email": "Dra@Clinica.test" });
    refused(
        &app,
        me,
        "clients-invite",
        invite.clone(),
        "Nothing has been sent. dra@clinica.test",
    )
    .await;
    assert_eq!(ClientInvitation::query().count().await?, 0);
    invite["confirm"] = json!(true);
    let invited = done(&app, me, "clients-invite", invite).await;
    assert_eq!(invited["expires_in_days"], 7);
    let invitation = ClientInvitation::query().first_or_fail().await?;
    assert_eq!(
        (invitation.client_id, invitation.email.as_str()),
        (w.client.id, "dra@clinica.test")
    );
    drop(sent);
    let known = json!({ "client": "clinica", "email": "portal@clinica.test" });
    refused(&app, me, "clients-invite", known, "account").await;

    let mut revoke = json!({ "client": "clinica", "contact": "portal@clinica.test" });
    refused(
        &app,
        me,
        "clients-revoke-contact",
        revoke.clone(),
        "Nothing has changed",
    )
    .await;
    let contact = async || User::query().filter(User::id.eq(w.contact.id)).first_or_fail().await;
    assert!(contact().await?.disabled_at.is_none());
    let of_other = json!({ "client": "Ana", "contact": "portal@clinica.test", "confirm": true });
    refused(&app, me, "clients-revoke-contact", of_other, "Nobody of “Ana Pérez”").await;
    revoke["confirm"] = json!(true);
    done(&app, me, "clients-revoke-contact", revoke).await;
    assert!(contact().await?.disabled_at.is_some());
    Ok(())
}

#[laravel::test]
async fn comments_reach_the_client_only_when_asked(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let inside = done(
        &app,
        me,
        "issues-comment",
        json!({ "identifier": "AAA-100", "body": "interno" }),
    )
    .await;
    assert_eq!(
        (&inside["visibility"], &inside["client"]),
        (&json!("internal"), &Value::Null)
    );
    let told = json!({ "identifier": "AAA-100", "body": "Listo", "visibility": "client" });
    let told = done(&app, me, "issues-comment", told).await;
    assert_eq!(told["client"], "Clínica Ejemplo SL");
    let shared = Comment::query().order_by(Comment::id.desc()).first_or_fail().await?;
    assert_eq!(shared.visibility, "client");

    let nobody = json!({ "identifier": "AAA-301", "body": "x", "visibility": "client" });
    refused(&app, me, "issues-comment", nobody, "in no client's project").await;
    update!(Issue::query().filter(Issue::id.eq(o.task.id)) { archived_at: laravel::now().timestamp() }).await?;
    let archived = json!({ "identifier": "AAA-201", "body": "x", "visibility": "client" });
    refused(&app, me, "issues-comment", archived, "is archived").await;
    assert_eq!(Comment::query().count().await?, 2);
    Ok(())
}

#[laravel::test]
async fn agents_write_what_the_client_reads_of_an_issue(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let me = &w.a.user;
    let summary = async || -> Value {
        let read = done(&app, me, "issues-get", json!({ "identifier": "AAA-100" })).await;
        read["client_summary"].clone()
    };
    let write = json!({ "identifier": "AAA-100", "client_summary": "Formulario listo.", "skip_plan": true });
    done(&app, me, "issues-update", write).await;
    assert_eq!(summary().await, "Formulario listo.");
    let clear = json!({ "identifier": "AAA-100", "client_summary": "", "skip_plan": true });
    done(&app, me, "issues-update", clear).await;
    assert_eq!(summary().await, Value::Null);

    number_from_1000(&w).await?;
    let new = json!({
        "team_key": "AAA", "title": "Avisos", "client_summary": "Te avisamos.", "skip_plan": true, "skip_scrum": true,
    });
    let new = done(&app, me, "issues-create", new).await;
    let read = done(&app, me, "issues-get", json!({ "identifier": new["identifier"] })).await;
    assert_eq!(read["client_summary"], "Te avisamos.");
    Ok(())
}

#[laravel::test]
async fn a_story_gathers_tasks_in_one_call(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    number_from_1000(&o.w).await?;
    let epic = o.issue(400, "Agenda", &o.w.project, None).await?;
    let made = json!({
        "project_slug": "web-de-reservas", "title": "Pedir cita desde el móvil", "client_summary": "Podrás pedir cita.",
        "epic": "AAA-400", "tasks": ["AAA-100", "AAA-201", "AAA-201"],
    });
    let made = done(&app, me, "stories-save", made).await;
    assert_eq!((&made["tasks"], &made["epic"]), (&json!(2), &json!("AAA-400")));
    assert_eq!(made["moved_from"], json!({ "AAA-200": ["AAA-201"] }));
    assert_eq!(made["warning"], Value::Null);
    let read = done(&app, me, "issues-get", json!({ "identifier": made["identifier"] })).await;
    assert_eq!(read["labels"], json!(["Historia"]));
    assert_eq!(read["children"].as_array().unwrap().len(), 2);
    assert_eq!(read["state_type"], "backlog");

    // What it is not given stays.
    let again = json!({ "story": made["identifier"], "title": "Pedir cita" });
    let again = done(&app, me, "stories-save", again).await;
    assert_eq!(
        (&again["client_summary"], &again["tasks"]),
        (&json!("Podrás pedir cita."), &json!(2))
    );
    let bare = done(&app, me, "stories-save", json!({ "story": "AAA-200" })).await;
    assert!(bare["warning"].is_string());

    let issues = Issue::query().count().await?;
    for (arguments, why) in [
        (json!({ "title": "Sin proyecto" }), "project slug"),
        (
            json!({ "story": made["identifier"], "tasks": ["AAA-201", "AAA-301"] }),
            "another project",
        ),
        (
            json!({ "story": made["identifier"], "tasks": ["AAA-400"] }),
            "is above it",
        ),
        (
            json!({ "story": made["identifier"], "tasks": [made["identifier"]] }),
            "the story itself",
        ),
        (json!({ "story": "AAA-400", "epic": made["identifier"] }), "is above it"),
        (
            json!({ "project_slug": "app-de-ana", "title": "a", "client_summary": "b", "tasks": ["AAA-100"] }),
            "another project",
        ),
    ] {
        refused(&app, me, "stories-save", arguments, why).await;
    }
    assert_eq!(Issue::query().count().await?, issues);
    let epic = Issue::query().filter(Issue::id.eq(epic.id)).first_or_fail().await?;
    assert_eq!(epic.parent_issue_id, None);

    let guest = User::factory().create().await?;
    join(&o.w.a.workspace, &guest, "guest").await?;
    assert_eq!(
        mcp::call_tool(&app, &guest, "stories-save", json!({ "story": "AAA-200" })).await["isError"],
        true
    );
    Ok(())
}
