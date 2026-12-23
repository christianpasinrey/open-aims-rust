//! `/mcp` answers 120 calls a minute per user, whichever token they come from.

mod support;

use app::models::User;
use laravel::testing::prelude::*;
use serde_json::json;

async fn ping(app: &Application, user: &User) -> laravel::testing::TestResponse {
    app.post("/mcp")
        .acting_as(user)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
}

#[laravel::test]
async fn a_user_has_120_calls_a_minute(app: Application) -> laravel::Result<()> {
    let (a, b) = support::two_workspaces(&app).await?;
    // Frozen, or the bucket refills while the calls run.
    app.travel_to(laravel::now().timestamp());

    for _ in 0..120 {
        ping(&app, &a.user).await.assert_ok();
    }
    ping(&app, &a.user).await.assert_too_many_requests();
    ping(&app, &b.user).await.assert_ok();

    Ok(())
}
