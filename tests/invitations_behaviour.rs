//! Task 1.5, beyond PHP's own tests: tokens, accounts created from a link, the mails' recipients and
//! links, limiters, and who may do what. The PHP replay is `workspace_invitations.rs`.

mod support;

use app::core::workspace::{CurrentWorkspace, InviteRole, SESSION_KEY};
use app::models::User;
use app::modules::workspaces::mails::{WorkspaceInvitationMail, WorkspaceJoinDecisionMail, WorkspaceJoinRequestMail};
use app::modules::workspaces::models::{Workspace, WorkspaceInvitation, WorkspaceJoinRequest, WorkspaceMember};
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

fn token(seed: char) -> String {
    std::iter::repeat_n(seed, 64).collect()
}

/// An invitation made through `ws.invite`, as the handler does, with a token a test can name.
async fn invite_known(
    ws: &CurrentWorkspace,
    email: &str,
    role: &str,
    seed: char,
) -> laravel::Result<WorkspaceInvitation> {
    let invited = ws.invite(email, InviteRole::parse(role).unwrap()).await?;
    let (id, token) = (invited.invitation.id, token(seed));
    laravel::db::query!("UPDATE workspace_invitations SET token = {token} WHERE id = {id}")
        .statement()
        .await?;
    Ok(ws
        .query::<WorkspaceInvitation>()
        .find(id)
        .await?
        .expect("the invitation"))
}

fn new_account<'a>(name: &'a str, password: &'a str) -> [(&'a str, &'a str); 3] {
    [
        ("name", name),
        ("password", password),
        ("password_confirmation", password),
    ]
}

const STRONG: &str = "Sup3r-secret-pw!";

async fn user(name: &str, email: &str, verified: bool) -> laravel::Result<User> {
    if verified {
        create!(User {
            name: name,
            email: email,
            password: "password",
            email_verified_at: laravel::now()
        })
        .await
    } else {
        create!(User {
            name: name,
            email: email,
            password: "password"
        })
        .await
    }
}

#[laravel::test]
async fn a_new_account_takes_the_invitations_email_never_a_posted_one(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    invite_known(&ws, "Invited@Example.test", "admin", 'a').await?;

    let response = app
        .post(format!("/invite/{}", token('a')))
        .form([
            ("name", "Invited Person"),
            ("email", "attacker@example.test"),
            ("password", STRONG),
            ("password_confirmation", STRONG),
        ])
        .await;
    response.assert_redirect_to("/issues");

    let created = User::first_where(User::email.eq("invited@example.test"))
        .await?
        .expect("the account");
    response.assert_authenticated_as(&created);
    assert!(created.email_verified_at.is_some(), "the link proved the mailbox");
    assert!(
        User::first_where(User::email.eq("attacker@example.test"))
            .await?
            .is_none()
    );
    let membership = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(created.id))
        .first()
        .await?;
    assert_eq!(membership.expect("a membership").role, "admin");
    response.assert_session_has(SESSION_KEY, a.workspace.id);

    Ok(())
}

#[laravel::test]
async fn a_new_account_follows_the_default_password_rule(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    invite_known(&a.door().await?, "new@example.test", "member", 'a').await?;
    let users = User::query().count().await?;

    app.post(format!("/invite/{}", token('a')))
        .header("accept", "application/json")
        .json(json!({ "name": "N", "password": "short", "password_confirmation": "short" }))
        .await
        .assert_invalid(&["password"]);
    app.post(format!("/invite/{}", token('a')))
        .header("accept", "application/json")
        .json(json!({ "name": "N", "password": STRONG, "password_confirmation": "different" }))
        .await
        .assert_invalid(&["password"]);

    assert_eq!(User::query().count().await?, users, "nothing was created");
    let invitation = a.door().await?.query::<WorkspaceInvitation>().first().await?.unwrap();
    assert!(invitation.accepted_at.is_none(), "the invitation is still usable");

    Ok(())
}

fn leak_checked() -> Application {
    app::testing::configure()
        .with_services(|app| {
            app.instance(app::leaked_password::LeakedPasswordCheck { enabled: true });
        })
        .create()
}

#[laravel::test(app = leak_checked)]
async fn a_new_account_refuses_a_leaked_password(app: Application) -> laravel::Result<()> {
    use sha1::{Digest, Sha1};

    let suffix = hex::encode_upper(Sha1::digest(STRONG.as_bytes()))[5..].to_owned();
    let _http = laravel::http::client::fake().with("api.pwnedpasswords.com/*", format!("{suffix}:7"));
    let (a, _b) = support::two_workspaces(&app).await?;
    invite_known(&a.door().await?, "new@example.test", "member", 'a').await?;
    let users = User::query().count().await?;

    app.post(format!("/invite/{}", token('a')))
        .form(new_account("N", STRONG))
        .await
        .assert_invalid(&["password"]);

    assert_eq!(User::query().count().await?, users, "nothing was created");

    Ok(())
}

#[laravel::test]
async fn an_existing_account_cannot_be_hijacked_through_the_guest_branch(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let victim = user("Victim", "victim@example.test", true).await?;
    invite_known(&a.door().await?, "victim@example.test", "admin", 'v').await?;

    let response = app
        .post(format!("/invite/{}", token('v')))
        .form(new_account("Hijacker", "Hijack-attempt-1!"))
        .await;
    response.assert_redirect_to("/login").assert_guest();

    let after = User::find_or_fail(victim.id).await?;
    assert_eq!(after.name, "Victim");
    assert!(laravel::hash::check("password", &after.password).await);
    assert!(!laravel::hash::check("Hijack-attempt-1!", &after.password).await);
    let member = a
        .door()
        .await?
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(victim.id))
        .exists()
        .await?;
    assert!(!member, "no membership without signing in");
    let invitation = a.door().await?.query::<WorkspaceInvitation>().first().await?.unwrap();
    assert!(invitation.accepted_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_token_works_once(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    invite_known(&a.door().await?, "once@example.test", "member", 'o').await?;

    app.post(format!("/invite/{}", token('o')))
        .form(new_account("Once", STRONG))
        .await
        .assert_redirect_to("/issues");
    let users = User::query().count().await?;

    app.post(format!("/invite/{}", token('o')))
        .form(new_account("Twice", STRONG))
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert_eq!(User::query().count().await?, users);
    app.get(format!("/invite/{}", token('o')))
        .await
        .assert_inertia()
        .equals("valid", false);

    Ok(())
}

#[laravel::test]
async fn a_token_expires_after_three_days(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    invite_known(&a.door().await?, "late@example.test", "member", 'l').await?;

    app.travel_to(laravel::now().timestamp() + 71.hours());
    app.get(format!("/invite/{}", token('l')))
        .await
        .assert_inertia()
        .equals("valid", true);
    app.travel_to(laravel::now().timestamp() + 2.hours());

    app.get(format!("/invite/{}", token('l')))
        .await
        .assert_inertia()
        .equals("valid", false);
    app.post(format!("/invite/{}", token('l')))
        .form(new_account("Late", STRONG))
        .await
        .assert_redirect_to("/login");
    assert!(User::first_where(User::email.eq("late@example.test")).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn re_inviting_kills_the_old_link(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let mail = mail::fake();
    for _ in 0..2 {
        app.post("/workspace/invitations")
            .acting_as(&a.user)
            .header("accept", "application/json")
            .json(json!({ "email": "again@example.test", "role": "member" }))
            .await
            .assert_redirect();
    }

    let sent = mail.queued::<WorkspaceInvitationMail>();
    assert_eq!(sent.len(), 2, "re-inviting is the resend");
    let (old, new) = (&sent[0].mailable().token, &sent[1].mailable().token);
    assert_ne!(old, new);
    app.get(format!("/invite/{old}"))
        .await
        .assert_inertia()
        .equals("valid", false);
    app.get(format!("/invite/{new}"))
        .await
        .assert_inertia()
        .equals("valid", true);
    assert_eq!(a.door().await?.query::<WorkspaceInvitation>().count().await?, 1);

    Ok(())
}

fn https_app() -> Application {
    app::testing::configure()
        .with_envs([("APP_URL", "https://aims.example.test")])
        .create()
}

#[laravel::test(app = https_app)]
async fn the_invitation_link_is_built_from_app_url_whatever_the_host(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let mail = mail::fake();

    app.post("/workspace/invitations")
        .acting_as(&a.user)
        .header("host", "evil.example")
        .header("x-forwarded-host", "evil.example")
        .header("accept", "application/json")
        .json(json!({ "email": "victim@example.test", "role": "member" }))
        .await
        .assert_redirect();

    let sent = mail.queued::<WorkspaceInvitationMail>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to().len(), 1);
    assert_eq!(sent[0].to()[0].email(), "victim@example.test");
    let html = sent[0].html().expect("an HTML body");
    let link = format!("https://aims.example.test/invite/{}", sent[0].mailable().token);
    assert!(html.contains(&link), "the link is on APP_URL: {html}");
    assert!(!html.contains("evil.example"));

    Ok(())
}

#[laravel::test(app = https_app)]
async fn the_join_mails_reach_only_owners_and_admins_and_link_to_app_url(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let admin = user("Admin", "admin@example.test", false).await?;
    let member = user("Member", "member@example.test", false).await?;
    let guest = user("Guest", "guest@example.test", false).await?;
    support::join(&a.workspace, &admin, "admin").await?;
    support::join(&a.workspace, &member, "member").await?;
    support::join(&a.workspace, &guest, "guest").await?;
    let mut policy = a.workspace.clone();
    update!(policy { join_policy: "request" }).await?;
    let requester = user("Requester", "req@example.test", true).await?;
    let mail = mail::fake();

    app.post(format!("/workspaces/{}/join", a.workspace.slug))
        .acting_as(&requester)
        .header("host", "evil.example")
        .await
        .assert_redirect();

    let sent = mail.queued::<WorkspaceJoinRequestMail>();
    let mut to: Vec<String> = sent.iter().map(|m| m.to()[0].email().to_owned()).collect();
    to.sort();
    let mut expected = vec![a.user.email.clone(), admin.email.clone()];
    expected.sort();
    assert_eq!(to, expected, "owners and admins, nobody else");
    let html = sent[0].html().unwrap();
    assert!(html.contains("https://aims.example.test/workspace/members"));
    assert!(!html.contains("evil.example"));

    let request = ws.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    app.post(format!("/workspace/requests/{}/approve", request.id))
        .acting_as(&a.user)
        .await
        .assert_redirect();
    let decisions = mail.queued::<WorkspaceJoinDecisionMail>();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].to()[0].email(), "req@example.test");
    assert!(
        decisions[0]
            .html()
            .unwrap()
            .contains("https://aims.example.test/issues")
    );
    assert!(decisions[0].mailable().approved);

    Ok(())
}

#[laravel::test]
async fn the_link_routes_stop_at_ten_requests_a_minute_per_address(app: Application) -> laravel::Result<()> {
    let attacker = [203, 0, 113, 60];
    let bystander = [203, 0, 113, 61];
    for n in 0..10 {
        let response = app
            .post(format!("/invite/{}", token('z')))
            .with_ip(attacker)
            .form(new_account("X", STRONG))
            .await;
        assert_ne!(response.status().as_u16(), 429, "request {n} is within the limit");
    }
    app.post(format!("/invite/{}", token('z')))
        .with_ip(attacker)
        .form(new_account("X", STRONG))
        .await
        .assert_too_many_requests();
    app.get(format!("/invite/{}", token('z')))
        .with_ip(attacker)
        .await
        .assert_too_many_requests();
    let other = app.get(format!("/invite/{}", token('z'))).with_ip(bystander).await;
    assert_ne!(other.status().as_u16(), 429, "another address is unaffected");

    Ok(())
}

#[laravel::test]
async fn accepting_draws_on_the_per_address_bucket_of_the_guest_posts(app: Application) -> laravel::Result<()> {
    let attacker = [203, 0, 113, 62];
    for n in 0..30 {
        let email = format!("rotating{n}@example.test");
        app.post("/login")
            .with_ip(attacker)
            .form([("email", email.as_str()), ("password", "wrong-password")])
            .await;
    }

    app.post(format!("/invite/{}", token('z')))
        .with_ip(attacker)
        .form(new_account("X", STRONG))
        .await
        .assert_too_many_requests();

    Ok(())
}

#[laravel::test]
async fn a_user_without_a_workspace_reaches_the_inbox_discovery_and_join(app: Application) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    let drifter = user("Drifter", "drifter@example.test", true).await?;
    let invitation = invite_known(&a.door().await?, "drifter@example.test", "member", 'd').await?;
    let mut open = b.workspace.clone();
    update!(open { join_policy: "open" }).await?;

    let inbox = app
        .get("/invitations/pending")
        .acting_as(&drifter)
        .header("accept", "application/json")
        .await;
    inbox.assert_ok();
    assert_eq!(inbox.json()["data"].as_array().unwrap().len(), 1);
    let found = app
        .get(format!("/workspaces/search?q={}", b.workspace.slug))
        .acting_as(&drifter)
        .await;
    found.assert_ok();
    assert_eq!(found.json()["data"][0]["relationship"], "open");

    app.post(format!("/invitations/{}/decline", invitation.id))
        .acting_as(&drifter)
        .await
        .assert_redirect();
    let inbox = app.get("/invitations/pending").acting_as(&drifter).await;
    assert_eq!(inbox.json(), json!({ "data": [] }));

    let joined = app
        .post(format!("/workspaces/{}/join", b.workspace.slug))
        .acting_as(&drifter)
        .await;
    joined
        .assert_redirect_to("/issues")
        .assert_session_has(SESSION_KEY, b.workspace.id);

    Ok(())
}

#[laravel::test]
async fn the_token_path_needs_no_verified_email_but_the_inbox_does(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let unverified = user("Unverified", "unverified@example.test", false).await?;
    let by_id = invite_known(&a.door().await?, "unverified@example.test", "member", 'u').await?;

    app.post(format!("/invitations/{}/accept", by_id.id))
        .acting_as(&unverified)
        .await
        .assert_not_found();
    let inbox = app.get("/invitations/pending").acting_as(&unverified).await;
    assert_eq!(inbox.json(), json!({ "data": [] }));
    let member = a
        .door()
        .await?
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(unverified.id))
        .exists()
        .await?;
    assert!(!member);

    app.post(format!("/invite/{}", token('u')))
        .acting_as(&unverified)
        .await
        .assert_redirect_to("/issues")
        .assert_session_has(SESSION_KEY, a.workspace.id);

    Ok(())
}

#[laravel::test]
async fn emails_compare_like_strtolower_not_like_the_collation(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let ws = a.door().await?;
    let accented = user("Jose", "josé@example.test", true).await?;
    let plain = user("Mixed", "Mixed.Case@example.test", true).await?;
    invite_known(&ws, "jose@example.test", "member", 'j').await?;
    invite_known(&ws, "mixed.case@EXAMPLE.test", "member", 'm').await?;

    // Another letter is another address, though the collation calls them equal: the signed-in
    // `josé@` does not take `jose@`'s invitation, and `jose@` cannot be created next to `josé@`
    // (the unique key uses the collation), so the answer is to sign in.
    app.post(format!("/invite/{}", token('j')))
        .acting_as(&accented)
        .form(new_account("Jose", STRONG))
        .await
        .assert_redirect_to("/login");
    let accented_member = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(accented.id))
        .exists()
        .await?;
    assert!(!accented_member);

    // Case does not matter.
    app.post(format!("/invite/{}", token('m')))
        .acting_as(&plain)
        .await
        .assert_redirect_to("/issues");
    let plain_member = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(plain.id))
        .exists()
        .await?;
    assert!(plain_member);

    Ok(())
}

#[laravel::test]
async fn members_and_guests_cannot_invite_search_or_decide(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let member = user("M", "m@example.test", false).await?;
    let guest = user("G", "g@example.test", false).await?;
    support::join(&a.workspace, &member, "member").await?;
    support::join(&a.workspace, &guest, "guest").await?;
    let requester = user("R", "r@example.test", true).await?;
    let mut policy = a.workspace.clone();
    update!(policy { join_policy: "request" }).await?;
    app.post(format!("/workspaces/{}/join", a.workspace.slug))
        .acting_as(&requester)
        .await
        .assert_redirect();
    let ws = a.door().await?;
    let request = ws.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    let mail = mail::fake();

    for who in [&member, &guest] {
        app.post("/workspace/invitations")
            .acting_as(who)
            .header("accept", "application/json")
            .json(json!({ "email": "x@example.test", "role": "member" }))
            .await
            .assert_forbidden();
        app.get("/workspace/users/search?q=example")
            .acting_as(who)
            .await
            .assert_forbidden();
        app.post(format!("/workspace/requests/{}/approve", request.id))
            .acting_as(who)
            .await
            .assert_forbidden();
        app.post(format!("/workspace/requests/{}/reject", request.id))
            .acting_as(who)
            .await
            .assert_forbidden();
        assert_eq!(
            app.get("/workspace/requests").acting_as(who).await.json(),
            json!({ "data": [] }),
            "the list is empty, not refused, as PHP"
        );
    }

    let request = ws.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    assert_eq!(request.status, "pending");
    assert_eq!(ws.query::<WorkspaceInvitation>().count().await?, 0);
    mail.assert_nothing_sent();

    Ok(())
}

/// The carried PHP quirk (a signed-in user who opens a link for an address with no account is signed
/// in as the new account) must not carry the first person's session along: new session id, the
/// invitation's workspace, no password confirmation, no pending two-factor or GitHub login.
#[laravel::test]
async fn a_link_for_a_new_address_swaps_the_whole_session_identity(app: Application) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    invite_known(&b.door().await?, "swap@example.test", "member", 's').await?;

    let signed_in = app
        .post("/login")
        .form([("email", a.user.email.as_str()), ("password", "password")])
        .await;
    signed_in.assert_redirect();

    let response = app
        .post(format!("/invite/{}", token('s')))
        .with_cookies_from(&signed_in)
        .with_session(json!({
            "current_workspace_id": a.workspace.id,
            "auth": { "password_confirmed_at": laravel::now().timestamp().as_second() },
            "login": { "id": a.user.id, "remember": true, "github": { "pending": true } },
        }))
        .form(new_account("Swapped", STRONG))
        .await;
    response.assert_redirect_to("/issues");

    let created = User::first_where(User::email.eq("swap@example.test"))
        .await?
        .expect("the account");
    response
        .assert_authenticated_as(&created)
        .assert_session_has(SESSION_KEY, b.workspace.id)
        .assert_session_missing("auth.password_confirmed_at")
        .assert_session_missing("login.id")
        .assert_session_missing("login.remember")
        .assert_session_missing("login.github");

    // The session id is new: the old cookie no longer opens anything, the new one does.
    app.get("/issues")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/login");
    app.get("/issues").with_cookies_from(&response).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_invitation_page_keeps_its_token_out_of_referers(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    invite_known(&a.door().await?, "ref@example.test", "member", 'r').await?;

    for (seed, _) in [('r', "valid"), ('q', "unknown")] {
        let response = app.get(format!("/invite/{}", token(seed))).await;
        response.assert_ok();
        assert_eq!(response.header("referrer-policy"), Some("same-origin"));
    }

    Ok(())
}

#[laravel::test]
async fn the_mails_escape_names_and_the_token_stays_out_of_debug(app: Application) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    let evil = r#"<a href="https://x">"#;
    let mut renamed = a.workspace.clone();
    update!(renamed { name: evil }).await?;
    let mut inviter = a.user.clone();
    update!(inviter { name: evil }).await?;
    let mut policy = a.workspace.clone();
    update!(policy { join_policy: "request" }).await?;
    let requester = create!(User {
        name: evil,
        email: "evil@example.test",
        password: "password",
        email_verified_at: laravel::now()
    })
    .await?;
    let mail = mail::fake();

    app.post("/workspace/invitations")
        .acting_as(&inviter)
        .header("accept", "application/json")
        .json(json!({ "email": "target@example.test", "role": "member" }))
        .await
        .assert_redirect();
    app.post(format!("/workspaces/{}/join", a.workspace.slug))
        .acting_as(&requester)
        .await
        .assert_redirect();
    let request = a.door().await?.query::<WorkspaceJoinRequest>().first().await?.unwrap();
    app.post(format!("/workspace/requests/{}/approve", request.id))
        .acting_as(&inviter)
        .await
        .assert_redirect();

    let invitation = mail.queued::<WorkspaceInvitationMail>();
    let join = mail.queued::<WorkspaceJoinRequestMail>();
    let decision = mail.queued::<WorkspaceJoinDecisionMail>();
    let htmls = [
        invitation[0].html().unwrap(),
        join[0].html().unwrap(),
        decision[0].html().unwrap(),
    ];
    for html in htmls {
        assert!(!html.contains(evil), "a name became markup: {html}");
        assert!(html.contains("&lt;a href=&quot;https:"), "the name is shown escaped");
        assert_eq!(html.matches("<a href=\"http").count(), 1, "only the button is a link");
    }
    let debug = format!("{:?}", invitation[0].mailable());
    assert!(
        !debug.contains(&invitation[0].mailable().token),
        "the token is redacted in Debug: {debug}"
    );
    assert!(debug.contains("[redacted]"));
    let _ = b;

    Ok(())
}

#[laravel::test]
async fn line_breaks_in_names_do_not_break_the_mails_after_the_row_is_written(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;
    let mut renamed = a.workspace.clone();
    update!(renamed {
        name: "Door\r\nBcc: x@evil.example",
        join_policy: "request"
    })
    .await?;
    let requester = create!(User {
        name: "Re\nquester",
        email: "re@example.test",
        password: "password",
        email_verified_at: laravel::now()
    })
    .await?;
    let mail = mail::fake();

    app.post(format!("/workspaces/{}/join", a.workspace.slug))
        .acting_as(&requester)
        .await
        .assert_redirect();
    let ws = a.door().await?;
    let request = ws
        .query::<WorkspaceJoinRequest>()
        .first()
        .await?
        .expect("the request is written");
    let join = mail.queued::<WorkspaceJoinRequestMail>();
    assert_eq!(join.len(), 1);
    assert!(
        !join[0].subject().contains(['\r', '\n']),
        "one line: {:?}",
        join[0].subject()
    );

    app.post(format!("/workspace/requests/{}/approve", request.id))
        .acting_as(&a.user)
        .await
        .assert_redirect();
    app.post("/workspace/invitations")
        .acting_as(&a.user)
        .header("accept", "application/json")
        .json(json!({ "email": "target@example.test", "role": "member" }))
        .await
        .assert_redirect();
    for subject in [
        mail.queued::<WorkspaceJoinDecisionMail>()[0].subject().to_owned(),
        mail.queued::<WorkspaceInvitationMail>()[0].subject().to_owned(),
    ] {
        assert!(!subject.contains(['\r', '\n']), "one line: {subject:?}");
    }

    Ok(())
}

/// Behind the onboarding gate: PHP's `RequireWorkspace` redirects a browser without a workspace from
/// the routes outside its allow-list, and lets JSON through.
#[laravel::test]
async fn the_onboarding_gate_sends_a_workspace_less_browser_away_from_the_admin_routes(
    app: Application,
) -> laravel::Result<()> {
    let drifter = user("Drifter", "drifter@example.test", true).await?;

    for uri in ["/workspace/requests", "/workspace/users/search?q=ab"] {
        app.get(uri).acting_as(&drifter).await.assert_redirect_to("/onboarding");
        let polled = app
            .get(uri)
            .acting_as(&drifter)
            .header("accept", "application/json")
            .await;
        polled.assert_ok();
        assert_eq!(polled.json(), json!({ "data": [] }), "{uri} as JSON answers as PHP");
    }
    app.post("/workspace/invitations")
        .acting_as(&drifter)
        .form([("email", "x@example.test"), ("role", "member")])
        .await
        .assert_redirect_to("/onboarding");
    app.post("/workspace/invitations")
        .acting_as(&drifter)
        .header("accept", "application/json")
        .json(json!({ "email": "x@example.test", "role": "member" }))
        .await
        .assert_not_found();

    Ok(())
}

/// The same user, as a browser (no JSON header): the allow-listed routes stay reachable.
#[laravel::test]
async fn the_allow_listed_routes_stay_reachable_for_a_browser_without_a_workspace(
    app: Application,
) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    let drifter = user("Drifter", "drifter@example.test", true).await?;
    let invitation = invite_known(&a.door().await?, "drifter@example.test", "member", 'd').await?;
    let mut open = b.workspace.clone();
    update!(open { join_policy: "open" }).await?;

    app.get("/invitations/pending").acting_as(&drifter).await.assert_ok();
    app.get(format!("/workspaces/search?q={}", b.workspace.slug))
        .acting_as(&drifter)
        .await
        .assert_ok();
    app.get(format!("/invite/{}", token('d')))
        .acting_as(&drifter)
        .await
        .assert_ok();
    app.post(format!("/invitations/{}/decline", invitation.id))
        .acting_as(&drifter)
        .await
        .assert_redirect();
    app.post(format!("/workspaces/{}/join", b.workspace.slug))
        .acting_as(&drifter)
        .await
        .assert_redirect_to("/issues");

    Ok(())
}

/// The search is no directory of the instance: it finds only people the searcher shares another
/// workspace with, up to ten, by name. Anyone else is invited by exact email.
#[laravel::test]
async fn the_user_search_finds_only_people_of_the_searchers_other_workspaces(app: Application) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    let shared = create!(Workspace::factory() { owner: &b.user }).await?;
    support::join(&shared, &a.user, "guest").await?;
    let member_of_both = user("Findable Zero", "zero@example.test", true).await?;
    support::join(&shared, &member_of_both, "member").await?;
    support::join(&a.workspace, &member_of_both, "member").await?;
    let stranger = user("Findable Stranger", "stranger@example.test", true).await?;
    support::join(&b.workspace, &stranger, "member").await?;
    user("Findable Nobody", "nobody@example.test", true).await?;

    let search = async |query: &str| {
        let found = app
            .get(format!("/workspace/users/search?q={query}"))
            .acting_as(&a.user)
            .await
            .json();
        found["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(search("findable").await, Vec::<String>::new());

    for number in (1..=11).rev() {
        let known = user(
            &format!("Findable {number:02}"),
            &format!("known{number:02}@example.test"),
            true,
        )
        .await?;
        support::join(&shared, &known, "member").await?;
    }
    let expected: Vec<_> = (1..=10).map(|number| format!("Findable {number:02}")).collect();
    assert_eq!(search("findable").await, expected);
    assert_eq!(search("known11@").await, ["Findable 11"], "by email too");

    Ok(())
}
