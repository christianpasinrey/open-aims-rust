//! A client's contact gets nothing outside the portal and their own account (`ClientConfinementTest`
//! of HaTRuM's fork, stricter: every other route must answer with the refusal itself).

mod support;

use app::models::User;
use app::modules::issues::models::Comment;
use app::oauth::personal_tokens;
use laravel::http::Method;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use regex::Regex;
use serde_json::json;
use support::clients_world::clients_world;
use support::join;

/// The portal and the person's own account.
const OPEN: [&str; 15] = [
    "/review/media/{delivery}/{media}",
    "/portal",
    "/logout",
    "/settings/profile",
    "/settings/security",
    "/settings/password",
    "/settings/appearance",
    "/user/confirm-password",
    "/user/confirmed-password-status",
    "/user/confirmed-two-factor-authentication",
    "/user/two-factor-authentication",
    "/user/two-factor-qr-code",
    "/user/two-factor-secret-key",
    "/user/two-factor-recovery-codes",
    // Its handler tells which contact may see it (`tests/support_widget.rs`).
    "/support/files/{file}",
];
const OPEN_PREFIXES: [&str; 2] = ["/portal/", "/email/"];

/// No session is read there, so a contact is a stranger like any other.
const SESSIONLESS: [&str; 11] = [
    "/api/deliveries/{delivery}/media",
    "/widget/v1.js",
    "/widget/v1/{key}/tickets",
    "/api/offers/{offer}/images",
    "/up",
    "/mcp",
    "/oauth/token",
    "/oauth/register",
    "/oauth/revoke",
    "/gh/webhook",
    "/_workflow/resume",
];

#[laravel::test]
async fn every_other_route_refuses_a_contact(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    // The worst case: a membership that should not exist opens nothing either.
    join(&w.a.workspace, &w.contact, "owner").await?;
    let parameter = Regex::new(r"\{[^}]+\}").unwrap();
    let mut leaks = Vec::new();
    let mut refused = 0;

    let routes: Vec<(String, Vec<String>)> = app
        .routes()
        .iter()
        .map(|route| (route.uri.clone(), route.methods.clone()))
        .collect();
    for (uri, methods) in routes {
        if OPEN.contains(&uri.as_str())
            || OPEN_PREFIXES.iter().any(|prefix| uri.starts_with(prefix))
            || SESSIONLESS.contains(&uri.as_str())
            || uri.starts_with("/.well-known/")
            || uri == "/{fallback}"
            || uri == "/{*fallback}"
        {
            continue;
        }
        let path = parameter.replace_all(&uri, "1").into_owned();
        for method in methods {
            let method = match method.to_uppercase().as_str() {
                "ANY" => Method::GET,
                "HEAD" | "OPTIONS" => continue,
                verb => verb.parse::<Method>().unwrap(),
            };
            let page = app.request(method.clone(), &path).acting_as(&w.contact).await;
            let to_portal = page.header("location").is_some_and(|to| to.ends_with("/portal"));
            let page_refused = page.status().as_u16() == 403 || (method == Method::GET && to_portal);
            let json = app
                .request(method.clone(), &path)
                .acting_as(&w.contact)
                .header("accept", "application/json")
                .await;
            if page_refused && json.status().as_u16() == 403 {
                refused += 1;
            } else {
                leaks.push(format!(
                    "{method} {uri}: {} page, {} JSON",
                    page.status(),
                    json.status()
                ));
            }
        }
    }

    assert!(
        leaks.is_empty(),
        "open to a client's contact:\n  {}",
        leaks.join("\n  ")
    );
    assert!(refused > 120, "only {refused} routes were tried");
    Ok(())
}

/// The spelling of the path does not matter, only the route it reaches.
#[laravel::test]
async fn a_path_spelled_otherwise_opens_nothing(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;

    for path in [
        "/portal/../issues",
        "/portal/%2e%2e/issues",
        "/issues/",
        "//issues",
        "/portal%2f..%2fissues",
    ] {
        let status = app.get(path).acting_as(&w.contact).await.status().as_u16();
        assert_ne!(status, 200, "{path}");
    }
    Ok(())
}

#[laravel::test]
async fn the_team_is_not_confined(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;

    app.get("/issues").acting_as(&w.a.user).await.assert_ok();
    app.get("/clients").acting_as(&w.a.user).await.assert_ok();
    Ok(())
}

#[laravel::test]
async fn a_contact_goes_to_the_portal_and_not_to_onboarding(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;

    app.get("/onboarding")
        .acting_as(&w.contact)
        .await
        .assert_redirect_to("/portal");
    app.get("/settings/profile").acting_as(&w.contact).await.assert_ok();
    Ok(())
}

/// Their comments would go with the account.
#[laravel::test]
async fn a_contact_cannot_delete_their_account(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    create!(Comment::factory() { issue_id: w.issue.id, user_id: w.contact.id, visibility: "client" }).await?;

    app.delete("/settings/profile")
        .acting_as(&w.contact)
        .form([("password", "password")])
        .await
        .assert_forbidden();

    assert!(User::find(w.contact.id).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn mcp_refuses_the_token_of_a_contact_and_of_a_disabled_account(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let ping = async |token: &str| {
        app.post("/mcp")
            .header("authorization", format!("Bearer {token}"))
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .await
            .status()
            .as_u16()
    };
    let (_, contact) = personal_tokens::issue(w.contact.id, "portal").await?;
    let (_, member) = personal_tokens::issue(w.a.user.id, "equipo").await?;

    assert_eq!(ping(&contact).await, 401);
    assert_eq!(ping(&member).await, 200);
    let mut user = w.a.user.clone();
    update!(user {
        disabled_at: laravel::now()
    })
    .await?;
    assert_eq!(ping(&member).await, 401);
    Ok(())
}

#[laravel::test]
async fn a_disabled_account_cannot_sign_in_nor_stay(app: Application) -> laravel::Result<()> {
    let w = clients_world(&app).await?;
    let mut contact = w.contact.clone();
    let credentials = [("email", "portal@clinica.test"), ("password", "password")];
    app.post("/login").form(credentials).await.assert_authenticated();
    app.post("/logout").await;

    update!(contact {
        disabled_at: laravel::now()
    })
    .await?;

    app.post("/login").form(credentials).await.assert_invalid(&["email"]);
    app.get("/settings/profile")
        .acting_as(&contact)
        .await
        .assert_redirect_to("/login");
    app.get("/settings/profile")
        .acting_as(&contact)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    Ok(())
}
