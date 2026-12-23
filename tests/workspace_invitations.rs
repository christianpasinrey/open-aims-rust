//! Task 1.5: invitations, join requests, discovery and the user search. The routes are replayed
//! against the PHP app's own answers (`invitations-calls.json`, the `inertia-accept-invitation*.json`
//! pages and the `mail-workspace-*.json` mails), in the order `dump-contract.php` ran them on one
//! cast of users and workspaces (section 10b there).

mod support;

use std::collections::HashMap;

use app::core::workspace::SESSION_KEY;
use app::models::User;
use app::modules::workspaces::mails::{WorkspaceInvitationMail, WorkspaceJoinDecisionMail, WorkspaceJoinRequestMail};
use app::modules::workspaces::models::{Workspace, WorkspaceInvitation, WorkspaceJoinRequest, WorkspaceMember};
use laravel::mail::{self, MailFake};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use support::mail::{assert_same_html, normalized, php_mail};
use support::normalize::{differences_between, normalize};
use support::php_dump::{DumpWorkspace, php_dump_dataset};

fn app_named_like_php() -> Application {
    app::testing::configure()
        .with_envs([("APP_NAME", "Dermolinear"), ("APP_URL", "http://localhost")])
        .create()
}

pub fn fixture(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// 14:00 on the dump's day, when its section 10b makes its requests.
fn section_start() -> Timestamp {
    "2026-01-15T14:00:00Z".parse().unwrap()
}

fn token(seed: char) -> String {
    std::iter::repeat_n(seed, 64).collect()
}

struct World {
    a: DumpWorkspace,

    users: HashMap<String, User>,
    workspaces: HashMap<&'static str, Workspace>,
    invitations: HashMap<&'static str, u64>,
}

impl World {
    /// The cast `dump-contract.php` builds (users, workspaces, memberships, a rejected request and
    /// the invitations with known tokens), at 14:00.
    async fn new(app: &Application) -> laravel::Result<Self> {
        let (a, b) = php_dump_dataset(app).await?;
        app.travel_to(section_start());
        let mut world = Self {
            workspaces: HashMap::from([("alpha-lab", a.workspace.clone()), ("beta-works", b.workspace.clone())]),
            users: HashMap::from([("ada".to_owned(), a.user.clone()), ("ben".to_owned(), b.user.clone())]),
            invitations: HashMap::new(),
            a,
        };
        for (key, role) in [
            ("cleo", Some("member")),
            ("dan", Some("admin")),
            ("eve", None),
            ("gus", Some("guest")),
        ] {
            let user = world.new_user(key, true).await?;
            if let Some(role) = role {
                support::join(&world.a.workspace, &user, role).await?;
            }
        }
        for (name, slug, policy, owner) in [
            ("Door Open", "door-open", "open", "omar"),
            ("Door Request", "door-request", "request", "olga"),
            ("Door Private", "door-private", "private", "pia"),
        ] {
            let owner = world.new_user(owner, true).await?;
            let workspace = create!(Workspace::factory() {
                name: name,
                slug: slug,
                owner: &owner,
                join_policy: policy,
            })
            .await?;
            support::join(&workspace, &owner, "owner").await?;
            world.workspaces.insert(slug, workspace);
        }
        for (key, role) in [("ned", "admin"), ("rae", "member")] {
            let user = world.new_user(key, true).await?;
            support::join(&world.workspaces["door-request"], &user, role).await?;
        }
        for key in ["fay", "gil", "hal", "jon", "kay", "lou", "mia"] {
            world.new_user(key, true).await?;
        }
        world.new_user("ivy", false).await?;

        create!(WorkspaceJoinRequest {
            workspace_id: world.workspaces["door-request"].id,
            user_id: world.user("lou").id,
            status: "rejected",
            responded_by_user_id: world.user("ned").id,
            responded_at: laravel::now(),
        })
        .await?;

        world
            .invite(
                "tok_a",
                "alpha-lab",
                "newbie@example.test",
                "member",
                'a',
                "ada",
                State::Pending,
            )
            .await?;
        world
            .invite(
                "tok_b",
                "alpha-lab",
                "newbie2@example.test",
                "admin",
                'b',
                "ada",
                State::Pending,
            )
            .await?;
        world
            .invite(
                "tok_c",
                "alpha-lab",
                "newbie3@example.test",
                "member",
                'c',
                "ada",
                State::Accepted,
            )
            .await?;
        world
            .invite(
                "tok_d",
                "alpha-lab",
                "newbie4@example.test",
                "member",
                'd',
                "ada",
                State::Expired,
            )
            .await?;
        world
            .invite(
                "tok_e",
                "alpha-lab",
                "newbie5@example.test",
                "member",
                'e',
                "ada",
                State::Declined,
            )
            .await?;
        world
            .invite(
                "fay",
                "alpha-lab",
                "fay@example.test",
                "admin",
                'f',
                "ada",
                State::Pending,
            )
            .await?;
        world
            .invite(
                "gil_a",
                "alpha-lab",
                "gil@example.test",
                "admin",
                'g',
                "ada",
                State::Pending,
            )
            .await?;
        world
            .invite(
                "gil_b",
                "beta-works",
                "gil@example.test",
                "member",
                'h',
                "ben",
                State::Pending,
            )
            .await?;
        world
            .invite(
                "gil_open",
                "door-open",
                "gil@example.test",
                "member",
                'i',
                "omar",
                State::Declined,
            )
            .await?;
        world
            .invite(
                "gil_private",
                "door-private",
                "gil@example.test",
                "member",
                'j',
                "pia",
                State::Expired,
            )
            .await?;
        world
            .invite(
                "gil_request",
                "door-request",
                "gil@example.test",
                "member",
                'k',
                "olga",
                State::Accepted,
            )
            .await?;
        world
            .invite(
                "ivy_b",
                "beta-works",
                "ivy@example.test",
                "member",
                'l',
                "ben",
                State::Pending,
            )
            .await?;
        world
            .invite(
                "lou_declined",
                "alpha-lab",
                "lou@example.test",
                "member",
                'm',
                "ada",
                State::Declined,
            )
            .await?;
        Ok(world)
    }

    async fn new_user(&mut self, key: &str, verified: bool) -> laravel::Result<User> {
        let name = format!("{}{} Example", key[..1].to_uppercase(), &key[1..]);
        let email = format!("{key}@example.test");
        let user = if verified {
            create!(User {
                name: name,
                email: email,
                password: "password",
                email_verified_at: laravel::now()
            })
            .await?
        } else {
            create!(User {
                name: name,
                email: email,
                password: "password"
            })
            .await?
        };
        self.users.insert(key.to_owned(), user.clone());
        Ok(user)
    }

    #[allow(clippy::too_many_arguments)]
    async fn invite(
        &mut self,
        key: &'static str,
        slug: &str,
        email: &str,
        role: &str,
        seed: char,
        by: &str,
        state: State,
    ) -> laravel::Result<WorkspaceInvitation> {
        let mut invitation = create!(WorkspaceInvitation {
            workspace_id: self.workspaces[slug].id,
            email: email,
            role: role,
            token: token(seed),
            invited_by_user_id: self.user(by).id,
            expires_at: laravel::now().timestamp() + 72.hours(),
        })
        .await?;
        match state {
            State::Pending => {}
            State::Accepted => {
                update!(invitation {
                    accepted_at: laravel::now().timestamp()
                })
                .await?
            }
            State::Declined => {
                update!(invitation {
                    declined_at: laravel::now().timestamp()
                })
                .await?
            }
            State::Expired => {
                update!(invitation {
                    expires_at: laravel::now().timestamp() - 24.hours()
                })
                .await?
            }
        }
        self.invitations.insert(key, invitation.id);
        Ok(invitation)
    }

    fn user(&self, key: &str) -> &User {
        &self.users[key]
    }

    /// `{inv:key}` and `{req:user}` of a fixture's URI.
    async fn resolve(&self, uri: &str) -> laravel::Result<String> {
        let mut out = String::new();
        let mut rest = uri;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            let end = start + rest[start..].find('}').unwrap();
            let (kind, key) = rest[start + 1..end].split_once(':').unwrap();
            out.push_str(&match kind {
                "inv" => self.invitations[key].to_string(),
                "req" => WorkspaceJoinRequest::query()
                    .filter(WorkspaceJoinRequest::user_id.eq(self.user(key).id))
                    .first()
                    .await?
                    .expect("a join request")
                    .id
                    .to_string(),
                other => panic!("no placeholder {other}"),
            });
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }

    /// What `$wsState` of `dump-contract.php` reads back.
    async fn state(&self) -> laravel::Result<Value> {
        let user_email =
            |id: u64| -> Option<String> { self.users.values().find(|u| u.id == id).map(|u| u.email.clone()) };
        let workspaces: HashMap<u64, String> = Workspace::query()
            .get()
            .await?
            .into_iter()
            .map(|workspace| (workspace.id, workspace.slug))
            .collect();

        let mut members: Vec<String> = Vec::new();
        for member in WorkspaceMember::query().get().await? {
            let email = User::find_or_fail(member.user_id).await?.email;
            members.push(format!("{}: {email}:{}", workspaces[&member.workspace_id], member.role));
        }
        members.sort();

        let mut invitations = Vec::new();
        for invitation in WorkspaceInvitation::query().get().await? {
            invitations.push(json!({
                "workspace": workspaces[&invitation.workspace_id],
                "email": invitation.email,
                "role": invitation.role,
                "invited_by": User::find_or_fail(invitation.invited_by_user_id).await?.email,
                "expires_at": invitation.expires_at.strftime("%Y-%m-%d %H:%M:%S").to_string(),
                "accepted": invitation.accepted_at.is_some(),
                "declined": invitation.declined_at.is_some(),
            }));
        }
        sort_by_keys(&mut invitations, &["workspace", "email"]);

        let mut requests = Vec::new();
        for request in WorkspaceJoinRequest::query().get().await? {
            requests.push(json!({
                "workspace": workspaces[&request.workspace_id],
                "email": User::find_or_fail(request.user_id).await?.email,
                "status": request.status,
                "responded_by": match request.responded_by_user_id {
                    Some(id) => Some(User::find_or_fail(id).await?.email),
                    None => None,
                },
                "responded": request.responded_at.is_some(),
            }));
        }
        sort_by_keys(&mut requests, &["workspace", "email"]);

        let mut users = User::query()
            .get()
            .await?
            .into_iter()
            .map(|user| json!({ "email": user.email, "name": user.name, "verified": user.email_verified_at.is_some() }))
            .collect::<Vec<_>>();
        sort_by_keys(&mut users, &["email"]);
        let _ = user_email;

        Ok(json!({ "members": members, "invitations": invitations, "requests": requests, "users": users }))
    }
}

#[derive(Clone, Copy)]
enum State {
    Pending,
    Accepted,
    Declined,
    Expired,
}

fn sort_by_keys(rows: &mut [Value], keys: &[&str]) {
    rows.sort_by_key(|row| {
        keys.iter()
            .map(|key| row[*key].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    });
}

/// The rows that appeared and the ones that are gone, per kind, as the dump records them.
fn changes(before: &Value, after: &Value) -> Value {
    let mut changes = serde_json::Map::new();
    for kind in ["members", "invitations", "requests", "users"] {
        let (old, new) = (before[kind].as_array().unwrap(), after[kind].as_array().unwrap());
        let added: Vec<_> = new.iter().filter(|item| !old.contains(item)).cloned().collect();
        let removed: Vec<_> = old.iter().filter(|item| !new.contains(item)).cloned().collect();
        if !added.is_empty() || !removed.is_empty() {
            changes.insert(kind.to_owned(), json!({ "added": added, "removed": removed }));
        }
    }
    Value::Object(changes)
}

/// The mails queued since the last call, as the dump records them: recipients and subject.
fn queued_since(mail: &MailFake, seen: &mut [usize; 3]) -> Vec<Value> {
    fn record<M: mail::Mailable>(mail: &MailFake, seen: &mut usize, out: &mut Vec<Value>) {
        let queued = mail.queued::<M>();
        for email in &queued[*seen..] {
            out.push(json!({
                "to": email.to().iter().map(|address| address.email().to_owned()).collect::<Vec<_>>(),
                "subject": email.subject().replace(laravel::config().app.name.as_str(), "<app_name>"),
            }));
        }
        *seen = queued.len();
    }
    let mut out = Vec::new();
    record::<WorkspaceInvitationMail>(mail, &mut seen[0], &mut out);
    record::<WorkspaceJoinRequestMail>(mail, &mut seen[1], &mut out);
    record::<WorkspaceJoinDecisionMail>(mail, &mut seen[2], &mut out);
    out.sort_by_key(|mail| mail["to"][0].as_str().unwrap().to_owned());
    out
}

/// The path (and query) of an absolute or relative URL.
fn path_of(location: &str) -> &str {
    match location.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |start| &rest[start..]),
        None => location,
    }
}

/// Places where this port answers differently from PHP on purpose (docs/framework-notes.md,
/// "Deliberate deviations from the PHP app"): the case name and the status this port gives.
const DEVIATIONS: [(&str, u16); 4] = [
    // By id every refusal is "unavailable"; PHP tells "not addressed to you" (403) from "missing" (404).
    ("inbox_accept_addressed_to_someone_else", 404),
    ("inbox_decline_addressed_to_someone_else", 404),
    // A join request is looked up in the current workspace only.
    ("approve_as_the_owner_of_another_workspace", 404),
    // The inbox and accepting by id want a verified email.
    ("inbox_accept_as_an_unverified_user_in_php", 404),
];

/// `n` is the case's number: each case comes from its own address, because the dump flushed the
/// limiter's cache between cases (`throttle:10,1` counts under its frozen clock).
async fn send(app: &Application, world: &World, case: &Value, n: usize) -> TestResponse {
    let uri = world.resolve(case["uri"].as_str().unwrap()).await.unwrap();
    let mut request = match case["method"].as_str().unwrap() {
        "GET" => app.get(&uri),
        "POST" => app.post(&uri),
        other => panic!("no {other}"),
    }
    .header("accept", "application/json")
    .with_ip([10, 1, (n / 250) as u8, (n % 250) as u8 + 1])
    .from("/workspace/members");
    if let Some(who) = case["as"].as_str() {
        request = request.acting_as(world.user(who));
    }
    match &case["body"] {
        Value::Null => request.await,
        // PHP's `json_encode([])` is `[]`: an empty object here.
        Value::Array(items) if items.is_empty() => request.json(json!({})).await,
        body => request.json(body.clone()).await,
    }
}

#[laravel::test]
async fn the_routes_answer_like_php(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let mut seen = [0; 3];
    let mut state = world.state().await?;
    let slugs: HashMap<u64, String> = world
        .workspaces
        .iter()
        .map(|(slug, w)| (w.id, (*slug).to_owned()))
        .collect();
    let mut ran = 0;

    for case in fixture("invitations-calls.json").as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        if case.get("statuses").is_some() {
            continue;
        }
        let response = send(&app, &world, case, ran).await;
        let deviation = DEVIATIONS
            .iter()
            .find(|(case, _)| *case == name)
            .map(|(_, status)| *status);
        let php_status = case["status"].as_u64().unwrap() as u16;
        let status = response.status().as_u16();
        assert_eq!(status, deviation.unwrap_or(php_status), "{name}: status");
        ran += 1;

        // The inbox of an unverified user is empty here; PHP lists what is addressed to the address.
        let unverified_inbox = name == "inbox_of_an_unverified_user_in_php";

        match case["status"].as_u64().unwrap() {
            302 if deviation.is_none() => {
                let location = response.header("location").unwrap_or_default();
                assert_eq!(
                    path_of(location),
                    path_of(case["location"].as_str().unwrap()),
                    "{name}: location"
                );
                if let Some(errors) = case["errors"].as_object() {
                    for (field, messages) in errors {
                        let flashed = response
                            .session(&format!("errors.default.{field}"))
                            .or_else(|| response.session(&format!("errors.{field}")))
                            .unwrap_or_else(|| {
                                panic!("{name}: no flashed error on {field}: {:?}", response.session("errors"))
                            });
                        assert_eq!(flashed[0], messages[0], "{name}: error on {field}");
                    }
                }
            }
            // The port searches only people of the searcher's other workspaces, and nobody in this
            // cast shares one (PHP searched every account): `invitations_behaviour.rs` has the rest.
            200 if name.starts_with("users_search") => {
                assert_eq!(response.json(), json!({ "data": [] }), "{name}")
            }
            200 if unverified_inbox => assert_eq!(response.json(), json!({ "data": [] }), "{name}"),
            200 => {
                assert_eq!(normalize(&response.json()), case["response"], "{name}: body");
            }
            _ if deviation.is_some() || name.ends_with("_is_no_route") || name.contains("non_numeric") => {}
            // The framework's `email` rule also refuses an address over 254 characters (RFC 5321),
            // which PHP's accepts: the PHP message is there, with that one before it.
            _ if name == "invite_email_too_long" => {
                let messages = response.json()["errors"]["email"].clone();
                assert!(
                    messages
                        .as_array()
                        .unwrap()
                        .contains(&case["response"]["errors"]["email"][0]),
                    "{name}: {messages}"
                );
            }
            _ => {
                let expected = &case["response"];
                let actual = response.json();
                assert_eq!(actual["message"], expected["message"], "{name}: message");
                if expected.get("errors").is_some() {
                    assert_eq!(
                        serde_json::to_string(&actual["errors"]).unwrap(),
                        serde_json::to_string(&expected["errors"]).unwrap(),
                        "{name}: errors, in PHP's order"
                    );
                }
            }
        }

        // PHP never started a session for a URL that is no route.
        let no_route = name.ends_with("_is_no_route") || name.contains("non_numeric");
        let session_workspace = response
            .session(SESSION_KEY)
            .and_then(Value::as_u64)
            .map(|id| slugs[&id].clone());
        if !no_route {
            assert_eq!(
                session_workspace.map_or(Value::Null, Value::String),
                case["session_workspace"],
                "{name}: the session's workspace"
            );
        }
        // `acting_as` signs the actor in without writing the session; a sign-in the handler made does.
        let authenticated_as = match response.session("_auth.web.id").and_then(Value::as_u64) {
            Some(id) => Some(User::find_or_fail(id).await?.email),
            None => case["as"].as_str().map(|who| world.user(who).email.clone()),
        };
        if !no_route {
            assert_eq!(
                authenticated_as.map_or(Value::Null, Value::String),
                case["authenticated_as"],
                "{name}: who is signed in"
            );
        }

        let mails = queued_since(&mail, &mut seen);
        let mut expected_mails = case["mails"].as_array().unwrap().clone();
        expected_mails.sort_by_key(|mail| mail["to"][0].as_str().unwrap().to_owned());
        if deviation.is_none() {
            assert_eq!(Value::Array(mails), Value::Array(expected_mails), "{name}: the mails");
        }

        let after = world.state().await?;
        let actual_changes = changes(&state, &after);
        if deviation.is_none() {
            assert_eq!(actual_changes, case["changes"], "{name}: what the request changed");
        } else {
            assert_eq!(actual_changes, json!({}), "{name}: this port changes nothing");
        }
        state = after;
    }
    assert_eq!(
        ran,
        fixture("invitations-calls.json").as_array().unwrap().len() - 1,
        "every case ran"
    );

    Ok(())
}

#[laravel::test]
async fn the_link_routes_are_throttled_after_ten_requests(app: Application) -> laravel::Result<()> {
    let _world = World::new(&app).await?;
    let case = fixture("invitations-calls.json")
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "link_routes_are_throttled_after_ten_requests")
        .unwrap()
        .clone();
    let expected: Vec<u64> = case["statuses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_u64().unwrap())
        .collect();
    let mut statuses = Vec::new();
    for _ in 0..expected.len() {
        statuses.push(u64::from(
            app.get(format!("/invite/{}", token('z'))).await.status().as_u16(),
        ));
    }
    assert_eq!(statuses, expected);

    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The guest page and the mails

async fn page(app: &Application, uri: &str) -> Value {
    let response = app.get(uri).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let page = page.page();
    let mut props = page.props.clone();
    props.shift_remove("head");
    normalize(&json!({ "component": page.component, "props": props, "url": page.url }))
}

#[laravel::test(app = app_named_like_php)]
async fn the_invitation_page_matches_php(app: Application) -> laravel::Result<()> {
    let mut world = World::new(&app).await?;
    world
        .invite(
            "page_new",
            "alpha-lab",
            "pagenew@example.test",
            "member",
            'p',
            "ada",
            State::Pending,
        )
        .await?;
    world
        .invite(
            "page_existing",
            "alpha-lab",
            "Dan@Example.test",
            "member",
            'q',
            "ada",
            State::Pending,
        )
        .await?;

    for (file, uri) in [
        ("inertia-accept-invitation.json", format!("/invite/{}", token('p'))),
        (
            "inertia-accept-invitation-existing-account.json",
            format!("/invite/{}", token('q')),
        ),
        (
            "inertia-accept-invitation-invalid.json",
            format!("/invite/{}", token('d')),
        ),
    ] {
        let actual = page(&app, &uri).await;
        let expected = fixture(file);
        let mut differences = Vec::new();
        differences_between("", &actual, &expected, &mut differences);
        assert!(
            differences.is_empty(),
            "GET {uri} differs from {file}:\n{}",
            differences.join("\n")
        );
        assert_eq!(
            serde_json::to_string_pretty(&actual).unwrap(),
            serde_json::to_string_pretty(&expected).unwrap(),
            "{file}: same values, but the keys are not in PHP's order"
        );
    }

    Ok(())
}

/// A mail of the fixture's kind, as the handlers queue it, compared with what PHP rendered.
fn assert_mail_matches(email: &laravel::mail::Email, fixture_name: &str) {
    let rust = normalized(email, 0);
    let mut php = php_mail(fixture_name);
    for part in ["subject", "text", "html"] {
        php[part] = json!(support::normalize::in_our_words(php[part].as_str().unwrap()));
    }
    let app_name = laravel::config().app.name.clone();
    assert_eq!(
        rust["subject"].as_str().unwrap().replace(&app_name, "<app_name>"),
        php["subject"].as_str().unwrap(),
        "{fixture_name}: subject"
    );
    assert_eq!(rust["from"], php["from"], "{fixture_name}: from");
    assert_eq!(rust["to"], php["to"], "{fixture_name}: to");
    assert_eq!(rust["text"], php["text"], "{fixture_name}: text body");
    assert_same_html(rust["html"].as_str().unwrap(), php["html"].as_str().unwrap());
}

#[laravel::test]
async fn the_mails_match_the_php_fixtures(app: Application) -> laravel::Result<()> {
    let world = World::new(&app).await?;
    let mail = mail::fake();
    let post = |uri: &str, who: &str| {
        app.post(uri)
            .acting_as(world.user(who))
            .header("accept", "application/json")
    };

    post("/workspace/invitations", "ada")
        .json(json!({ "email": "  Newbie.Mixed@Example.TEST ", "role": "member" }))
        .await
        .assert_redirect();
    let sent = mail.queued::<WorkspaceInvitationMail>();
    assert_eq!(sent.len(), 1);
    assert_mail_matches(&sent[0], "mail-workspace-invitation.json");

    post("/workspaces/door-request/join", "jon").await.assert_redirect();
    let sent = mail.queued::<WorkspaceJoinRequestMail>();
    assert_eq!(sent.len(), 2, "the owner and the admin");
    assert_mail_matches(&sent[0], "mail-workspace-join-request.json");

    let request = world.resolve("{req:jon}").await?;
    post(&format!("/workspace/requests/{request}/approve"), "olga")
        .await
        .assert_redirect();
    post("/workspaces/door-request/join", "kay").await.assert_redirect();
    let request = world.resolve("{req:kay}").await?;
    post(&format!("/workspace/requests/{request}/reject"), "ned")
        .await
        .assert_redirect();
    let decisions = mail.queued::<WorkspaceJoinDecisionMail>();
    assert_eq!(decisions.len(), 2);
    assert_mail_matches(&decisions[0], "mail-workspace-join-approved.json");
    assert_mail_matches(&decisions[1], "mail-workspace-join-rejected.json");

    Ok(())
}
