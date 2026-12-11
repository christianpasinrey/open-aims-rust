//! A per-address cap on the guest endpoints that cost a hash, a mail or a code check, on top of the
//! per-identity limiters PHP has (stricter than PHP: those key on the email or pending login, so a
//! client that rotates it never meets them).

use laravel::testing::prelude::*;

const ATTACKER: [u8; 4] = [203, 0, 113, 50];
const BYSTANDER: [u8; 4] = [203, 0, 113, 51];

async fn login_as(app: &Application, ip: [u8; 4], n: usize) -> laravel::testing::TestResponse {
    let email = format!("rotating{n}@example.test");
    app.post("/login")
        .with_ip(ip)
        .form([("email", email.as_str()), ("password", "wrong-password")])
        .await
}

#[laravel::test]
async fn rotating_emails_from_one_address_hit_the_ip_limit(app: Application) {
    for n in 0..30 {
        let response = login_as(&app, ATTACKER, n).await;
        assert_ne!(response.status().as_u16(), 429, "request {n} is within the limit");
    }

    login_as(&app, ATTACKER, 30).await.assert_too_many_requests();
    // One counter for the four endpoints: the address is spent everywhere.
    for path in ["/forgot-password", "/reset-password", "/two-factor-challenge"] {
        app.post(path)
            .with_ip(ATTACKER)
            .form([("email", "someone@example.test")])
            .await
            .assert_too_many_requests();
    }

    let other = login_as(&app, BYSTANDER, 0).await;
    assert_ne!(other.status().as_u16(), 429, "another address is unaffected");
}

#[laravel::test]
async fn the_per_identity_login_limit_still_answers_its_own_way(app: Application) {
    for _ in 0..5 {
        app.post("/login")
            .with_ip(BYSTANDER)
            .form([("email", "same@example.test"), ("password", "wrong-password")])
            .await;
    }

    app.post("/login")
        .with_ip(BYSTANDER)
        .form([("email", "same@example.test"), ("password", "wrong-password")])
        .await
        .assert_too_many_requests();
}

#[laravel::test]
async fn oauth_revoke_is_throttled_like_the_token_endpoint(app: Application) {
    // Frozen, or the token bucket refills while the 600 requests run.
    app.travel_to(laravel::now().timestamp());
    for n in 0..600 {
        let response = app
            .post("/oauth/revoke")
            .with_ip(ATTACKER)
            .form([("token", "x"), ("client_id", "nope")])
            .await;
        assert_ne!(response.status().as_u16(), 429, "request {n} is within the limit");
    }

    app.post("/oauth/revoke")
        .with_ip(ATTACKER)
        .form([("token", "x"), ("client_id", "nope")])
        .await
        .assert_too_many_requests();
    app.post("/oauth/revoke")
        .with_ip(BYSTANDER)
        .form([("token", "x"), ("client_id", "nope")])
        .await
        .assert_status(401);
}
