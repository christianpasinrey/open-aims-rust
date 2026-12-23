//! The headers every response carries on top of the framework's two (the fork's `SecurityHeaders`).

mod support;

use app::http::middleware::pin_https;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const POLICY: &str = "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; img-src 'self' data: blob:";

/// Production registers `pin_https`; a test cannot run as production, so this app adds it itself.
fn app_pinning_https() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "10.0.0.1")
        .with_middleware(|middleware, _| {
            middleware.append(pin_https);
        })
        .create()
}

fn assert_headers(response: &TestResponse) {
    response
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("x-frame-options", "SAMEORIGIN")
        .assert_header("referrer-policy", "strict-origin-when-cross-origin")
        .assert_header(
            "permissions-policy",
            "camera=(), microphone=(), geolocation=(), payment=()",
        )
        .assert_header("content-security-policy", POLICY);
}

#[laravel::test]
async fn pages_redirects_and_errors_carry_the_headers(app: Application) -> laravel::Result<()> {
    let (a, _b) = support::two_workspaces(&app).await?;

    assert_headers(&app.get("/login").await);
    assert_headers(&app.get("/dashboard").await);
    assert_headers(&app.get("/dashboard").acting_as(&a.user).await);
    assert_headers(&app.get("/no-such-page").await);
    let plain = app.get("/login").await;
    plain.assert_header_missing("strict-transport-security");

    Ok(())
}

#[laravel::test(app = app_pinning_https)]
async fn only_https_answers_pin_https(app: Application) {
    let forwarded = async |scheme: &str| {
        app.get("/login")
            .with_ip([10, 0, 0, 1])
            .header("x-forwarded-proto", scheme)
            .await
    };

    forwarded("https")
        .await
        .assert_header("strict-transport-security", "max-age=31536000; includeSubDomains");
    forwarded("http")
        .await
        .assert_header_missing("strict-transport-security");
}
