//! Task 4.2: characterization of every route whose `{id}` segment the port parses itself (PHP's
//! `whereNumber` / `\d+` constraints, decision D37 for numbers past the id range). Each route answers
//! `+5`, `abc`, an empty segment, a 21-digit number (past `u64`), an absent well-formed id and, where
//! one is cheap to build, an existing row, and the answers are pinned here verbatim: status, the
//! redirect's path, and the JSON body (every request asks for JSON). The shared `route_id` helper
//! replaced nine parsers under this pin; it must stay byte for byte.

mod support;

use app::modules::cycles::models::Cycle;
use app::modules::favourites::models::UserFavourite;
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::views::models::IssueView;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::two_workspaces;

/// Past `u64::MAX` (20 digits).
const HUGE: &str = "100000000000000000000";
/// Well formed, names no row.
const ABSENT: &str = "424242";

fn answer(method: &str, uri: &str, response: &TestResponse) -> String {
    let status = response.status().as_u16();
    let location = response.header("location").map(|location| {
        location
            .split_once("://")
            .map_or(location, |(_, rest)| &rest[rest.find('/').unwrap_or(rest.len())..])
            .to_owned()
    });
    let text = response.text();
    let body = match serde_json::from_str::<Value>(&text) {
        Ok(json) => json.to_string(),
        Err(_) if text.is_empty() => String::new(),
        Err(_) => "<not JSON>".to_owned(),
    };
    match location {
        Some(location) => format!("{method} {uri} -> {status} {location} {body}"),
        None => format!("{method} {uri} -> {status} {body}"),
    }
}

#[laravel::test]
async fn every_route_id_answers_as_before(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let team = a.team.key.clone();
    let project = create!(Project::factory() { workspace: &a.workspace, slug: "proj" }).await?;
    let milestone = create!(ProjectMilestone::factory() { project_id: project.id }).await?;
    let view = create!(IssueView::factory() {
        workspace_id: a.workspace.id,
        owner_user_id: a.user.id,
        name: "Mine",
        scope: "personal",
        filters: json!({}),
    })
    .await?;
    let favourite = create!(UserFavourite::factory() { user: &a.user, workspace: &a.workspace }).await?;
    let now = laravel::now().timestamp();
    create!(Cycle::factory() {
        team: &a.team,
        number: 1_u32,
        starts_at: now - laravel::time::ToSpan::hours(24),
        ends_at: now + laravel::time::ToSpan::hours(24),
    })
    .await?;
    let identifier = format!("{team}-{}", a.issues[0].number);

    let inputs = |existing: Option<u64>| {
        let mut inputs: Vec<String> = ["+5", "abc", "", HUGE, ABSENT].map(str::to_owned).to_vec();
        inputs.extend(existing.map(|id| id.to_string()));
        inputs
    };
    // (method, uri with `{}` for the segment, the existing row's id if any)
    let routes: Vec<(&str, String, Option<u64>)> = vec![
        ("GET", "/views/{}".to_owned(), Some(view.id)),
        ("PATCH", "/views/{}".to_owned(), Some(view.id)),
        ("POST", "/views/{}/favorite".to_owned(), Some(view.id)),
        ("DELETE", "/views/{}".to_owned(), None),
        ("PATCH", "/favourites/{}".to_owned(), Some(favourite.id)),
        ("DELETE", "/favourites/{}".to_owned(), None),
        ("GET", format!("/cycles/{{}}?team={team}"), Some(1)),
        ("PATCH", format!("/cycles/{{}}?team={team}"), Some(1)),
        ("POST", format!("/cycles/{{}}/resources?team={team}"), Some(1)),
        (
            "DELETE",
            format!("/cycles/{{}}/resources/{ABSENT}?team={team}"),
            Some(1),
        ),
        ("DELETE", format!("/cycles/1/resources/{{}}?team={team}"), None),
        ("DELETE", format!("/issues/{identifier}/resources/{{}}"), None),
        ("DELETE", "/projects/proj/resources/{}".to_owned(), None),
        ("GET", "/projects/proj/milestones/{}".to_owned(), Some(milestone.id)),
        ("PATCH", "/projects/proj/milestones/{}".to_owned(), Some(milestone.id)),
        ("DELETE", "/projects/proj/members/{}".to_owned(), Some(a.user.id)),
        ("DELETE", "/projects/proj/labels/{}".to_owned(), None),
        ("GET", "/plans/{}/raw".to_owned(), None),
        ("POST", "/invitations/{}/accept".to_owned(), None),
        ("POST", "/invitations/{}/decline".to_owned(), None),
        ("POST", "/workspace/requests/{}/approve".to_owned(), None),
        ("POST", "/workspace/requests/{}/reject".to_owned(), None),
    ];
    let mut seen = Vec::new();
    for (method, template, existing) in routes {
        for input in inputs(existing) {
            let uri = template.replacen("{}", &input, 1);
            let request = match method {
                "GET" => app.get(&uri),
                "PATCH" => app.patch(&uri).json(json!({})),
                "POST" => app.post(&uri).json(json!({})),
                _ => app.delete(&uri),
            };
            let response = request
                .acting_as(&a.user)
                .header("accept", "application/json")
                .header("referer", "http://localhost/back")
                .await;
            let shown = if existing.map(|id| id.to_string()) == Some(input.clone()) {
                template.replacen("{}", "<row>", 1)
            } else {
                uri.clone()
            };
            seen.push(answer(method, &shown, &response));
        }
    }
    let seen = seen.join("\n");
    let expected = EXPECTED
        .trim()
        .replace("{TEAM}", &team)
        .replace("{IDENTIFIER}", &identifier);
    let seen_generic = seen.replace(&identifier, "{IDENTIFIER}").replace(&team, "{TEAM}");
    assert_eq!(seen, expected, "\n--- seen (generic) ---\n{seen_generic}\n");
    Ok(())
}

/// The cycle number is a `u32` narrowing of the shared reader (`cycles::lookup::route_number`): past
/// `u32::MAX` a number names no cycle (it was a `u32` parse before Task 4.2, review 4.2 m5), and
/// leading zeros name the cycle the digits do.
#[laravel::test]
async fn cycle_numbers_stop_at_the_u32_boundary(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let team = a.team.key.clone();
    let now = laravel::now().timestamp();
    create!(Cycle::factory() {
        team: &a.team,
        number: 1_u32,
        starts_at: now - laravel::time::ToSpan::hours(24),
        ends_at: now + laravel::time::ToSpan::hours(24),
    })
    .await?;
    let mut seen = Vec::new();
    for number in ["4294967295", "4294967296", "4294967297", "18446744073709551615", "0001"] {
        let uri = format!("/cycles/{number}?team={team}");
        let response = app
            .get(&uri)
            .acting_as(&a.user)
            .header("accept", "application/json")
            .await;
        seen.push(answer("GET", &uri.replace(&team, "{TEAM}"), &response));
    }
    assert_eq!(
        seen,
        [
            r#"GET /cycles/4294967295?team={TEAM} -> 404 {"message":"Cycle not found."}"#,
            r#"GET /cycles/4294967296?team={TEAM} -> 404 {"message":"Cycle not found."}"#,
            r#"GET /cycles/4294967297?team={TEAM} -> 404 {"message":"Cycle not found."}"#,
            r#"GET /cycles/18446744073709551615?team={TEAM} -> 404 {"message":"Cycle not found."}"#,
            "GET /cycles/0001?team={TEAM} -> 200 <not JSON>",
        ]
    );
    Ok(())
}

const EXPECTED: &str = r#"
GET /views/+5 -> 404 {"message":"Not Found"}
GET /views/abc -> 404 {"message":"Not Found"}
GET /views/ -> 200 <not JSON>
GET /views/100000000000000000000 -> 404 {"message":"View not found."}
GET /views/424242 -> 404 {"message":"View not found."}
GET /views/<row> -> 302 /issues 
PATCH /views/+5 -> 404 {"message":"Not Found"}
PATCH /views/abc -> 404 {"message":"Not Found"}
PATCH /views/ -> 405 {"message":"Method Not Allowed"}
PATCH /views/100000000000000000000 -> 404 {"message":"View not found."}
PATCH /views/424242 -> 404 {"message":"View not found."}
PATCH /views/<row> -> 302 / 
POST /views/+5/favorite -> 404 {"message":"Not Found"}
POST /views/abc/favorite -> 404 {"message":"Not Found"}
POST /views//favorite -> 404 {"message":"Not Found"}
POST /views/100000000000000000000/favorite -> 404 {"message":"View not found."}
POST /views/424242/favorite -> 404 {"message":"View not found."}
POST /views/<row>/favorite -> 302 / 
DELETE /views/+5 -> 404 {"message":"Not Found"}
DELETE /views/abc -> 404 {"message":"Not Found"}
DELETE /views/ -> 405 {"message":"Method Not Allowed"}
DELETE /views/100000000000000000000 -> 404 {"message":"View not found."}
DELETE /views/424242 -> 404 {"message":"View not found."}
PATCH /favourites/+5 -> 404 {"message":"Not Found"}
PATCH /favourites/abc -> 404 {"message":"Not Found"}
PATCH /favourites/ -> 404 {"message":"Not Found"}
PATCH /favourites/100000000000000000000 -> 404 {"message":"Favourite not found."}
PATCH /favourites/424242 -> 404 {"message":"Favourite not found."}
PATCH /favourites/<row> -> 302 / 
DELETE /favourites/+5 -> 404 {"message":"Not Found"}
DELETE /favourites/abc -> 404 {"message":"Not Found"}
DELETE /favourites/ -> 404 {"message":"Not Found"}
DELETE /favourites/100000000000000000000 -> 404 {"message":"Favourite not found."}
DELETE /favourites/424242 -> 404 {"message":"Favourite not found."}
GET /cycles/+5?team={TEAM} -> 404 {"message":"Not Found"}
GET /cycles/abc?team={TEAM} -> 404 {"message":"Not Found"}
GET /cycles/?team={TEAM} -> 200 <not JSON>
GET /cycles/100000000000000000000?team={TEAM} -> 404 {"message":"Cycle not found."}
GET /cycles/424242?team={TEAM} -> 404 {"message":"Cycle not found."}
GET /cycles/<row>?team={TEAM} -> 200 <not JSON>
PATCH /cycles/+5?team={TEAM} -> 404 {"message":"Not Found"}
PATCH /cycles/abc?team={TEAM} -> 404 {"message":"Not Found"}
PATCH /cycles/?team={TEAM} -> 405 {"message":"Method Not Allowed"}
PATCH /cycles/100000000000000000000?team={TEAM} -> 404 {"message":"Cycle not found."}
PATCH /cycles/424242?team={TEAM} -> 404 {"message":"Cycle not found."}
PATCH /cycles/<row>?team={TEAM} -> 302 / 
POST /cycles/+5/resources?team={TEAM} -> 404 {"message":"Not Found"}
POST /cycles/abc/resources?team={TEAM} -> 404 {"message":"Not Found"}
POST /cycles//resources?team={TEAM} -> 404 {"message":"Not Found"}
POST /cycles/100000000000000000000/resources?team={TEAM} -> 404 {"message":"Cycle not found."}
POST /cycles/424242/resources?team={TEAM} -> 404 {"message":"Cycle not found."}
POST /cycles/<row>/resources?team={TEAM} -> 422 {"message":"Resource type must be \"file\" or \"link\"."}
DELETE /cycles/+5/resources/424242?team={TEAM} -> 404 {"message":"Not Found"}
DELETE /cycles/abc/resources/424242?team={TEAM} -> 404 {"message":"Not Found"}
DELETE /cycles//resources/424242?team={TEAM} -> 404 {"message":"Not Found"}
DELETE /cycles/100000000000000000000/resources/424242?team={TEAM} -> 404 {"message":"Cycle not found."}
DELETE /cycles/424242/resources/424242?team={TEAM} -> 404 {"message":"Cycle not found."}
DELETE /cycles/<row>/resources/424242?team={TEAM} -> 404 {"message":"Resource not found."}
DELETE /cycles/1/resources/+5?team={TEAM} -> 404 {"message":"Not Found"}
DELETE /cycles/1/resources/abc?team={TEAM} -> 404 {"message":"Not Found"}
DELETE /cycles/1/resources/?team={TEAM} -> 405 {"message":"Method Not Allowed"}
DELETE /cycles/1/resources/100000000000000000000?team={TEAM} -> 404 {"message":"Resource not found."}
DELETE /cycles/1/resources/424242?team={TEAM} -> 404 {"message":"Resource not found."}
DELETE /issues/{IDENTIFIER}/resources/+5 -> 404 {"message":"Not Found"}
DELETE /issues/{IDENTIFIER}/resources/abc -> 404 {"message":"Not Found"}
DELETE /issues/{IDENTIFIER}/resources/ -> 405 {"message":"Method Not Allowed"}
DELETE /issues/{IDENTIFIER}/resources/100000000000000000000 -> 404 {"message":"Resource not found."}
DELETE /issues/{IDENTIFIER}/resources/424242 -> 404 {"message":"Resource not found."}
DELETE /projects/proj/resources/+5 -> 404 {"message":"Not Found"}
DELETE /projects/proj/resources/abc -> 404 {"message":"Not Found"}
DELETE /projects/proj/resources/ -> 405 {"message":"Method Not Allowed"}
DELETE /projects/proj/resources/100000000000000000000 -> 404 {"message":"Resource not found."}
DELETE /projects/proj/resources/424242 -> 404 {"message":"Resource not found."}
GET /projects/proj/milestones/+5 -> 404 {"message":"Not Found"}
GET /projects/proj/milestones/abc -> 404 {"message":"Not Found"}
GET /projects/proj/milestones/ -> 405 {"message":"Method Not Allowed"}
GET /projects/proj/milestones/100000000000000000000 -> 404 {"message":"Milestone not found."}
GET /projects/proj/milestones/424242 -> 404 {"message":"Milestone not found."}
GET /projects/proj/milestones/<row> -> 200 <not JSON>
PATCH /projects/proj/milestones/+5 -> 404 {"message":"Not Found"}
PATCH /projects/proj/milestones/abc -> 404 {"message":"Not Found"}
PATCH /projects/proj/milestones/ -> 405 {"message":"Method Not Allowed"}
PATCH /projects/proj/milestones/100000000000000000000 -> 404 {"message":"Milestone not found."}
PATCH /projects/proj/milestones/424242 -> 404 {"message":"Milestone not found."}
PATCH /projects/proj/milestones/<row> -> 302 / 
DELETE /projects/proj/members/+5 -> 404 {"message":"Not Found"}
DELETE /projects/proj/members/abc -> 404 {"message":"Not Found"}
DELETE /projects/proj/members/ -> 405 {"message":"Method Not Allowed"}
DELETE /projects/proj/members/100000000000000000000 -> 302 / 
DELETE /projects/proj/members/424242 -> 302 / 
DELETE /projects/proj/members/<row> -> 302 / 
DELETE /projects/proj/labels/+5 -> 404 {"message":"Not Found"}
DELETE /projects/proj/labels/abc -> 404 {"message":"Not Found"}
DELETE /projects/proj/labels/ -> 405 {"message":"Method Not Allowed"}
DELETE /projects/proj/labels/100000000000000000000 -> 302 / 
DELETE /projects/proj/labels/424242 -> 302 / 
GET /plans/+5/raw -> 404 {"message":"Not Found"}
GET /plans/abc/raw -> 404 {"message":"Not Found"}
GET /plans//raw -> 404 {"message":"Not Found"}
GET /plans/100000000000000000000/raw -> 404 {"message":"Not Found"}
GET /plans/424242/raw -> 404 {"message":"Not Found"}
POST /invitations/+5/accept -> 404 {"message":"Not Found"}
POST /invitations/abc/accept -> 404 {"message":"Not Found"}
POST /invitations//accept -> 404 {"message":"Not Found"}
POST /invitations/100000000000000000000/accept -> 404 {"message":"Not Found"}
POST /invitations/424242/accept -> 404 {"message":"Invitation not available."}
POST /invitations/+5/decline -> 404 {"message":"Not Found"}
POST /invitations/abc/decline -> 404 {"message":"Not Found"}
POST /invitations//decline -> 404 {"message":"Not Found"}
POST /invitations/100000000000000000000/decline -> 404 {"message":"Not Found"}
POST /invitations/424242/decline -> 404 {"message":"Invitation not available."}
POST /workspace/requests/+5/approve -> 404 {"message":"Not Found"}
POST /workspace/requests/abc/approve -> 404 {"message":"Not Found"}
POST /workspace/requests//approve -> 404 {"message":"Not Found"}
POST /workspace/requests/100000000000000000000/approve -> 404 {"message":"Not Found"}
POST /workspace/requests/424242/approve -> 404 {"message":"Request not found."}
POST /workspace/requests/+5/reject -> 404 {"message":"Not Found"}
POST /workspace/requests/abc/reject -> 404 {"message":"Not Found"}
POST /workspace/requests//reject -> 404 {"message":"Not Found"}
POST /workspace/requests/100000000000000000000/reject -> 404 {"message":"Not Found"}
POST /workspace/requests/424242/reject -> 404 {"message":"Request not found."}
"#;
