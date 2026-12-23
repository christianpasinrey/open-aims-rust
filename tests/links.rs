//! What a link on an issue is for, from HaTRuM's fork: to try the work, a design or a document.

mod support;

use app::models::User;
use app::modules::issues::models::{IssueActivity, IssueResource};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::{WsFixture, two_workspaces};

async fn add(app: &Application, user: &User, body: Value) -> TestResponse {
    app.post("/issues/AAA-1/resources")
        .acting_as(user)
        .header("accept", "application/json")
        .json(body)
        .await
}

fn link(name: &str, url: &str, kind: Value) -> Value {
    json!({ "type": "link", "name": name, "url": url, "kind": kind })
}

/// The issue's links on its page, newest first, as `(name, url, kind)`.
async fn shown(app: &Application, a: &WsFixture) -> Value {
    let page = app.get("/issues/AAA-1").acting_as(&a.user).await;
    let resources = page.assert_inertia().page().props["issue"]["resources"].clone();
    resources
        .as_array()
        .unwrap()
        .iter()
        .map(|row| json!([row["name"], row["url"], row["kind"]]))
        .collect()
}

#[laravel::test]
async fn a_link_says_what_it_is_for(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let post = |body: Value| add(&app, &a.user, body);
    post(link("Try it", "https://try.example.test", json!("probar")))
        .await
        .assert_redirect();
    post(json!({ "type": "link", "name": "Plain", "url": "https://plain.example.test" }))
        .await
        .assert_redirect();
    assert_eq!(
        shown(&app, &a).await,
        json!([
            ["Plain", "https://plain.example.test", null],
            ["Try it", "https://try.example.test", "probar"],
        ])
    );

    for (field, body) in [
        ("kind", link("x", "https://x.example.test", json!("otro"))),
        ("url", link("x", "ftp://x.example.test", json!("probar"))),
    ] {
        let refused = post(body).await;
        assert_eq!(refused.status().as_u16(), 422);
        assert!(refused.json()["errors"][field].is_array(), "{}", refused.text());
    }
    assert_eq!(IssueResource::query().count().await?, 2);
    Ok(())
}

#[laravel::test]
async fn the_same_url_again_updates_the_link(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let url = "https://try.example.test";
    for body in [
        link("First", url, json!("diseno")),
        link("Second", url, Value::Null),
        link("Third", url, json!("documento")),
    ] {
        let kept = if body["kind"].is_null() {
            json!("diseno")
        } else {
            body["kind"].clone()
        };
        let name = body["name"].clone();
        add(&app, &a.user, body).await.assert_redirect();
        assert_eq!(shown(&app, &a).await, json!([[name, url, kept]]));
    }
    assert_eq!(
        IssueActivity::query()
            .filter(IssueActivity::kind.eq("resource_added"))
            .count()
            .await?,
        1,
        "leaving it again is not news"
    );
    Ok(())
}
