//! How the assistant names an issue: its identifier, the identifier as speech is transcribed, or
//! words of its title (HaTRuM's `IssueFuzzyRefTest`, `IssuesDestructiveTest`, `IssuesResourcesTest`).

mod support;

use app::models::User;
use app::modules::issues::models::{Comment, Issue, IssueActivity, IssueResource};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, payload};
use support::{WsFixture, join, two_workspaces};

const TODO: usize = 2;
const DONE: usize = 4;

async fn issue(ws: &WsFixture, number: u64, title: &str, state: usize) -> laravel::Result<Issue> {
    Issue::factory()
        .in_team(&ws.team, &ws.states[state], &ws.user)
        .create()
        .number(number)
        .title(title)
        .await
}

async fn found(app: &Application, user: &User, arguments: Value) -> Value {
    payload(&call_tool(app, user, "issues-get", arguments).await)["identifier"].clone()
}

async fn refused(app: &Application, user: &User, tool: &str, arguments: Value) -> String {
    error_text(&call_tool(app, user, tool, arguments).await).to_owned()
}

#[laravel::test]
async fn an_issue_is_found_by_words_of_its_title(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    issue(&a, 10, "Diseñar la página de reservas", TODO).await?;
    issue(&a, 11, "Fase 2 del cobro", TODO).await?;
    issue(&b, 10, "Secreto del otro espacio", TODO).await?;

    for arguments in [
        json!({ "query": "PAGINA reservas" }),
        json!({ "identifier": "pagina de reservas" }),
        json!({ "identifier": "aaa 10" }),
        json!({ "identifier": "AAA10" }),
        json!({ "identifier": "aaa-10", "query": "cobro" }),
    ] {
        assert_eq!(found(&app, &a.user, arguments.clone()).await, "AAA-10", "{arguments}");
    }
    // Not a team's key, so not an identifier.
    assert_eq!(found(&app, &a.user, json!({ "query": "fase 2" })).await, "AAA-11");

    for query in ["secreto espacio", "100%", "nada parecido"] {
        let text = refused(&app, &a.user, "issues-get", json!({ "query": query })).await;
        assert!(text.starts_with("No issue matches"), "{query}: {text}");
        assert!(!text.contains("Secreto del"), "{text}");
    }
    let text = refused(&app, &a.user, "issues-get", json!({ "query": "la" })).await;
    assert!(text.contains("too short"), "{text}");
    let text = refused(&app, &a.user, "issues-get", json!({})).await;
    assert_eq!(text, "The identifier field is required when query is not present.");
    Ok(())
}

#[laravel::test]
async fn only_a_read_settles_on_the_open_one(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let open = issue(&a, 10, "Reservas en la web", TODO).await?;
    issue(&a, 11, "Reservas por correo", DONE).await?;
    let mut hidden = issue(&a, 12, "Reservas archivadas", TODO).await?;
    update!(hidden {
        archived_at: laravel::now()
    })
    .await?;

    assert_eq!(found(&app, &a.user, json!({ "query": "reservas" })).await, "AAA-10");
    let text = refused(
        &app,
        &a.user,
        "issues-transition",
        json!({ "query": "reservas", "to": "Done" }),
    )
    .await;
    assert!(text.contains("AAA-10 «Reservas en la web» (Todo), AAA-11"), "{text}");
    assert!(!text.contains("AAA-12"), "{text}");
    assert_eq!(open.fresh().await?.unwrap().workflow_state_id, a.states[TODO].id);

    // The whole title settles it for a write too.
    let moved = payload(
        &call_tool(
            &app,
            &a.user,
            "issues-transition",
            json!({ "query": "reservas en la web", "to": "hecha" }),
        )
        .await,
    );
    assert_eq!(moved["summary"], "AAA-10 «Reservas en la web» moves to Done.");
    Ok(())
}

#[laravel::test]
async fn every_tool_on_one_issue_takes_its_title(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = issue(&a, 10, "Pagar con tarjeta", TODO).await?;
    let by_title = |mut more: Value| {
        more["query"] = json!("pagar tarjeta");
        more
    };

    for (tool, arguments) in [
        ("issues-start", json!({})),
        ("issues-update", json!({ "skip_plan": true, "priority": 1 })),
        ("issues-comment", json!({ "body": "Va bien" })),
        ("issues-archive", json!({})),
    ] {
        let reply = payload(&call_tool(&app, &a.user, tool, by_title(arguments)).await);
        assert_eq!(reply["identifier"], "AAA-10", "{tool}: {reply}");
    }
    let stored = issue.fresh().await?.unwrap();
    assert_eq!((stored.priority, stored.archived_at.is_some()), (1, true));
    assert_eq!(
        Comment::query().filter(Comment::issue_id.eq(issue.id)).count().await?,
        1
    );

    // Archiving leaves the page's trail, once.
    let text = refused(&app, &a.user, "issues-archive", json!({ "identifier": "AAA-10" })).await;
    assert!(text.contains("already archived"), "{text}");
    let back = call_tool(
        &app,
        &a.user,
        "issues-archive",
        json!({ "identifier": "AAA-10", "unarchive": true }),
    )
    .await;
    assert_eq!(payload(&back)["archived"], false);
    let trail = IssueActivity::query()
        .filter(IssueActivity::issue_id.eq(issue.id) & IssueActivity::kind.is_in(["archived", "unarchived"]))
        .order_by(IssueActivity::id)
        .pluck(IssueActivity::kind)
        .await?;
    assert_eq!(trail, ["archived", "unarchived"]);
    Ok(())
}

#[laravel::test]
async fn deleting_takes_two_steps(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = issue(&a, 10, "Tarea de prueba", TODO).await?;

    for arguments in [
        json!({ "identifier": "AAA-10" }),
        json!({ "identifier": "AAA-10", "confirm": false }),
        json!({ "query": "tarea prueba", "confirm": true }),
    ] {
        let text = refused(&app, &a.user, "issues-delete", arguments.clone()).await;
        assert!(
            text.starts_with("Nothing has been deleted. AAA-10 «Tarea de prueba»"),
            "{text}"
        );
        assert!(issue.fresh().await?.unwrap().deleted_at.is_none(), "{arguments}");
    }

    let guest = User::factory().create().await?;
    join(&a.workspace, &guest, "guest").await?;
    let confirmed = json!({ "identifier": "AAA-10", "confirm": true });
    refused(&app, &guest, "issues-delete", confirmed.clone()).await;
    assert!(issue.fresh().await?.unwrap().deleted_at.is_none());

    let reply = payload(&call_tool(&app, &a.user, "issues-delete", confirmed).await);
    assert_eq!(reply["deleted"], true);
    assert!(issue.fresh().await?.unwrap().deleted_at.is_some());
    Ok(())
}

#[laravel::test]
async fn links_are_listed_added_and_removed(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let issue = issue(&a, 10, "Calendario", TODO).await?;
    let add = |name: &str, url: &str| json!({ "action": "add", "query": "calendario", "name": name, "url": url, "kind": "probar" });

    let url = "https://pruebas.example.test/calendario";
    call_tool(&app, &a.user, "issues-resources", add("Primera", url)).await;
    let again = payload(&call_tool(&app, &a.user, "issues-resources", add("Pruebas", url)).await);
    assert_eq!(again["resources"].as_array().unwrap().len(), 1, "{again}");
    assert_eq!(again["resources"][0]["name"], "Pruebas");
    assert_eq!(again["resources"][0]["kind"], "probar");

    let text = refused(&app, &a.user, "issues-resources", add("Mala", "javascript:alert(1)")).await;
    assert_eq!(text, "The url field must be a valid URL.");
    let text = refused(
        &app,
        &a.user,
        "issues-resources",
        json!({ "action": "add", "identifier": "AAA-10" }),
    )
    .await;
    assert!(
        text.contains("The name field is required when action is add."),
        "{text}"
    );

    let by_title = json!({ "action": "remove", "query": "calendario", "resource": "Pruebas" });
    refused(&app, &a.user, "issues-resources", by_title).await;
    let unknown = json!({ "action": "remove", "identifier": "AAA-10", "resource": "Otro" });
    let text = refused(&app, &a.user, "issues-resources", unknown).await;
    assert!(text.contains("Pruebas"), "{text}");
    let links = IssueResource::query().filter(IssueResource::issue_id.eq(issue.id));
    assert_eq!(links.clone().count().await?, 1);

    let by_name = json!({ "action": "remove", "identifier": "AAA-10", "resource": "pruebas" });
    let reply = payload(&call_tool(&app, &a.user, "issues-resources", by_name).await);
    assert_eq!(reply["resources"], json!([]));
    assert_eq!(links.count().await?, 0);
    Ok(())
}
