use laravel::http::header::{self, HeaderName};
use laravel::http::{HeaderValue, Next, middleware};
use laravel::prelude::*;

/// `img-src`: markdown written by someone else may embed images, and an external one would tell its
/// author when and from where a member read it.
const POLICY: &str = "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; img-src 'self' data: blob:";

const HEADERS: [(HeaderName, &str); 3] = [
    (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
    (
        HeaderName::from_static("permissions-policy"),
        "camera=(), microphone=(), geolocation=(), payment=()",
    ),
    (header::CONTENT_SECURITY_POLICY, POLICY),
];

/// On every response, next to the framework's own `SecurityHeaders`. A header the response already
/// has wins: a plan's raw HTML is served with its own `sandbox` policy.
#[middleware]
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    for (name, value) in HEADERS {
        response
            .headers_mut()
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }

    response
}

/// Registered in production only: a browser that saw it once refuses plain `http` for a year.
#[middleware]
pub async fn pin_https(request: Request, next: Next) -> Response {
    let secure = request.is_secure();
    let mut response = next.run(request).await;
    if secure {
        response.headers_mut().insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }

    response
}
