//! The team's pages about clients, from HaTRuM's fork (`ClientManagementTest`).

mod support;

use app::models::User;
use app::modules::clients::mails::ClientInvitationMail;
use app::modules::clients::models::{Client, ClientInvitation};
use app::modules::issues::models::Comment;
use app::modules::projects::models::Project;
use app::oauth::{personal_tokens, tokens};
use laravel::mail;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::clients_world::{ClientsWorld, clients_world, project_for};
use support::join;

fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

async fn with_role(w: &ClientsWorld, role: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    join(&w.a.workspace, &user, role).await?;
    Ok(user)
}

async fn client_with(email: &str) -> laravel::Result<Client> {
    Client::query().filter(Client::email.eq(email)).first_or_fail().await
}

#[laravel::test]
async fn lists_the_clients_of_the_workspace_by_name(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    create!(Client::factory() { workspace_id: w.b.workspace.id, company_name: "Ajena SA" }).await?;

    let page = props(&app.get("/clients").acting_as(&w.a.user).await);

    let rows = page["clients"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "Ana Pérez");
    assert_eq!(rows[0]["contacts_count"], 0);
    assert_eq!(rows[1]["name"], "Clínica Ejemplo SL");
    assert_eq!(rows[1]["type"], "empresa");
    assert_eq!(rows[1]["projects_count"], 1);
    assert_eq!(rows[1]["contacts_count"], 1);
    assert_eq!(page["can_manage"], true);
    Ok(())
}

#[laravel::test]
async fn creates_a_person_or_a_company_and_keeps_only_its_name(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;

    app.post("/clients")
        .acting_as(&w.a.user)
        .json(json!({ "type": "persona", "first_name": "Luis", "last_name": "García Ruiz", "company_name": "Sobra SL", "email": "luis@example.test" }))
        .await
        .assert_redirect();
    let person = client_with("luis@example.test").await?;
    assert_eq!(person.display_name(), "Luis García Ruiz");
    assert_eq!(person.company_name, None);
    assert_eq!(person.workspace_id, w.a.workspace.id);
    assert_eq!(person.status, "cliente");

    app.post("/clients")
        .acting_as(&w.a.user)
        .json(
            json!({ "type": "empresa", "company_name": "Dermo SL", "tax_id": "B12345678", "email": "info@dermo.test" }),
        )
        .await
        .assert_redirect();
    assert_eq!(client_with("info@dermo.test").await?.display_name(), "Dermo SL");
    Ok(())
}

#[laravel::test]
async fn refuses_missing_names_and_an_email_taken_in_the_workspace(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    create!(Client::factory() { workspace_id: w.b.workspace.id, email: "libre@aqui.test" }).await?;
    let post = async |body: Value| app.post("/clients").acting_as(&w.a.user).json(body).await;

    post(json!({ "type": "persona", "email": "a@b.test" }))
        .await
        .assert_invalid(&["first_name", "last_name"]);
    post(json!({ "type": "empresa", "email": "a@b.test" }))
        .await
        .assert_invalid(&["company_name"]);
    post(json!({ "type": "otra", "email": "no" }))
        .await
        .assert_invalid(&["type", "email"]);
    post(json!({ "type": "empresa", "company_name": "Otra", "email": "contacto@clinica.test" }))
        .await
        .assert_invalid(&["email"]);
    post(json!({ "type": "empresa", "company_name": "Otra", "email": "libre@aqui.test" }))
        .await
        .assert_redirect();
    Ok(())
}

#[laravel::test]
async fn shows_a_client_with_its_projects_contacts_and_invitations(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;

    let page = props(&app.get(format!("/clients/{}", w.client.id)).acting_as(&w.a.user).await);

    assert_eq!(page["client"]["name"], "Clínica Ejemplo SL");
    assert_eq!(page["projects"][0]["slug"], "web-de-reservas");
    assert_eq!(page["available_projects"][0]["slug"], "interno");
    assert_eq!(page["available_projects"].as_array().unwrap().len(), 1);
    assert_eq!(page["contacts"][0]["email"], "portal@clinica.test");
    assert_eq!(page["invitations"], json!([]));
    Ok(())
}

#[laravel::test]
async fn another_workspaces_client_does_not_exist(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let foreign = create!(Client::factory() { workspace_id: w.b.workspace.id, company_name: "Ajena" }).await?;
    let foreign_project = project_for(&w.b, "ajeno", None).await?;
    let user = &w.a.user;

    app.get(format!("/clients/{}", foreign.id))
        .acting_as(user)
        .await
        .assert_not_found();
    app.patch(format!("/clients/{}", foreign.id))
        .acting_as(user)
        .json(json!({ "type": "empresa", "company_name": "Hack", "email": "a@a.test" }))
        .await
        .assert_not_found();
    app.put(format!("/clients/{}/projects/{}", w.client.id, foreign_project.id))
        .acting_as(user)
        .await
        .assert_not_found();
    app.put(format!("/clients/{}/projects/{}", foreign.id, w.internal_project.id))
        .acting_as(user)
        .await
        .assert_not_found();

    assert_eq!(
        Client::find(foreign.id).await?.unwrap().company_name.as_deref(),
        Some("Ajena")
    );
    assert_eq!(Project::find(foreign_project.id).await?.unwrap().client_id, None);
    Ok(())
}

#[laravel::test]
async fn updates_archives_and_brings_back(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let uri = format!("/clients/{}", w.client.id);

    app.patch(&uri)
        .acting_as(&w.a.user)
        .json(json!({ "type": "empresa", "company_name": "Renombrada SL", "email": "contacto@clinica.test" }))
        .await
        .assert_redirect();
    assert_eq!(
        client_with("contacto@clinica.test").await?.display_name(),
        "Renombrada SL"
    );

    app.post(format!("{uri}/archive"))
        .acting_as(&w.a.user)
        .await
        .assert_redirect();
    assert!(client_with("contacto@clinica.test").await?.archived_at.is_some());
    app.post(format!("{uri}/archive"))
        .acting_as(&w.a.user)
        .await
        .assert_redirect();
    assert!(client_with("contacto@clinica.test").await?.archived_at.is_none());
    Ok(())
}

#[laravel::test]
async fn assigns_and_unlinks_a_project(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let uri = |project: &Project| format!("/clients/{}/projects/{}", w.client.id, project.id);
    let client_of = async |project: &Project| Project::find(project.id).await.unwrap().unwrap().client_id;

    app.put(uri(&w.internal_project))
        .acting_as(&w.a.user)
        .await
        .assert_redirect();
    assert_eq!(client_of(&w.internal_project).await, Some(w.client.id));
    app.delete(uri(&w.internal_project))
        .acting_as(&w.a.user)
        .await
        .assert_redirect();
    assert_eq!(client_of(&w.internal_project).await, None);

    // Another client's project is not this one's to unlink.
    app.delete(uri(&w.other_project))
        .acting_as(&w.a.user)
        .await
        .assert_not_found();
    assert_eq!(client_of(&w.other_project).await, Some(w.other_client.id));
    Ok(())
}

#[laravel::test]
async fn guests_only_look_and_members_do_not_give_access(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let mail = mail::fake();
    let guest = with_role(&w, "guest").await?;
    let member = with_role(&w, "member").await?;
    let uri = format!("/clients/{}", w.client.id);
    let company = json!({ "type": "empresa", "company_name": "X", "email": "x@x.test" });

    assert_eq!(props(&app.get("/clients").acting_as(&guest).await)["can_manage"], false);
    app.post("/clients")
        .acting_as(&guest)
        .json(company.clone())
        .await
        .assert_forbidden();
    app.patch(&uri)
        .acting_as(&guest)
        .json(company.clone())
        .await
        .assert_forbidden();
    app.post(format!("{uri}/archive"))
        .acting_as(&guest)
        .await
        .assert_forbidden();
    app.put(format!("{uri}/projects/{}", w.internal_project.id))
        .acting_as(&guest)
        .await
        .assert_forbidden();
    app.delete(format!("{uri}/projects/{}", w.project.id))
        .acting_as(&guest)
        .await
        .assert_forbidden();

    app.post("/clients")
        .acting_as(&member)
        .json(company)
        .await
        .assert_redirect();
    app.post(format!("{uri}/invitations"))
        .acting_as(&member)
        .json(json!({ "email": "x@clinica.test" }))
        .await
        .assert_forbidden();
    app.delete(format!("{uri}/contacts/{}", w.contact.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    assert!(User::find(w.contact.id).await?.unwrap().disabled_at.is_none());
    mail.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn mails_an_invitation_and_stores_only_the_hash_of_its_token(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let mail = mail::fake();
    let uri = format!("/clients/{}", w.client.id);

    app.post(format!("{uri}/invitations"))
        .acting_as(&w.a.user)
        .json(json!({ "email": " Gerente@Clinica.test " }))
        .await
        .assert_redirect();

    let invitation = ClientInvitation::query().first_or_fail().await?;
    assert_eq!(invitation.email, "gerente@clinica.test");
    let sent = mail.queued::<ClientInvitationMail>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to()[0].email(), "gerente@clinica.test");
    let html = sent[0].html().unwrap_or_default().to_owned();
    let token = html.split("/portal/invitacion/").nth(1).unwrap()[..48].to_owned();
    assert_eq!(tokens::hash(&token), invitation.token_hash);

    let page = app.get(&uri).acting_as(&w.a.user).await;
    assert_eq!(props(&page)["invitations"][0]["email"], "gerente@clinica.test");
    assert!(!page.text().contains(&invitation.token_hash));
    app.travel(laravel::time::ToSpan::hours(24 * 8));
    assert_eq!(
        props(&app.get(&uri).acting_as(&w.a.user).await)["invitations"],
        json!([])
    );
    Ok(())
}

#[laravel::test]
async fn never_invites_an_address_with_an_account(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let mail = mail::fake();

    for email in [&w.a.user.email, &w.b.user.email, &w.contact.email] {
        app.post(format!("/clients/{}/invitations", w.client.id))
            .acting_as(&w.a.user)
            .json(json!({ "email": email }))
            .await
            .assert_invalid(&["email"]);
    }
    mail.assert_nothing_sent();
    Ok(())
}

#[laravel::test]
async fn takes_the_access_of_a_contact_and_keeps_their_comments(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    create!(Comment::factory() { issue_id: w.issue.id, user_id: w.contact.id, visibility: "client" }).await?;
    let (token, _) = personal_tokens::issue(w.contact.id, "portal").await?;
    let revoke = async |user: &User| {
        app.delete(format!("/clients/{}/contacts/{}", w.client.id, user.id))
            .acting_as(&w.a.user)
            .await
    };

    revoke(&w.contact).await.assert_redirect();

    let contact = User::find(w.contact.id).await?.unwrap();
    assert!(contact.disabled_at.is_some());
    assert!(
        personal_tokens::live_tokens_of(contact.id)
            .await?
            .iter()
            .all(|live| live.id != token.id)
    );
    assert_eq!(
        Comment::query().filter(Comment::user_id.eq(contact.id)).count().await?,
        1
    );
    app.get("/portal")
        .acting_as(&contact)
        .await
        .assert_redirect_to("/login");

    // Neither the team nor another client's contacts.
    revoke(&w.a.user).await.assert_not_found();
    let other = create!(User::factory() { client_id: w.other_client.id }).await?;
    revoke(&other).await.assert_not_found();
    assert!(User::find(other.id).await?.unwrap().disabled_at.is_none());
    Ok(())
}

#[laravel::test]
async fn a_new_invitation_replaces_the_one_before(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let _mail = mail::fake();
    for _ in 0..2 {
        app.post(format!("/clients/{}/invitations", w.client.id))
            .acting_as(&w.a.user)
            .json(json!({ "email": "nueva@clinica.test" }))
            .await
            .assert_redirect();
    }
    assert_eq!(ClientInvitation::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_project_of_another_client_is_not_taken(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let uri = format!("/clients/{}/projects/{}", w.client.id, w.other_project.id);

    let answer = app.put(uri).acting_as(&w.a.user).await;

    assert_eq!(answer.status().as_u16(), 409);
    let project = app::modules::projects::models::Project::find_or_fail(w.other_project.id).await?;
    assert_eq!(project.client_id, Some(w.other_client.id));
    Ok(())
}
