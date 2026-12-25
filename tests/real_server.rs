//! Concurrency against the real server (Phase 2, task 2.9).
//!
//! Every other test runs a test's queries on one connection inside one transaction
//! (`refresh_database`), so two requests there can never hold row locks against each other. Here
//! each test migrates its own database, seeds it through the app's factories, starts the built
//! binary (`serve`) on a free port and fires real HTTP requests at it at the same time: each request
//! runs on its own pooled connection, in its own committed transaction, so the locks of the write
//! paths (D18) really contend.
//!
//! The tests are `#[ignore]`d so `cargo test` stays as it was; run them serially:
//!
//! ```text
//! cargo test --test real_server -- --ignored --test-threads=1
//! ```
//!
//! **Database safety.** The only database these tests create, migrate and drop is
//! [`database_name`]: `open_aims_rust_test_p2t9_real_<process id>`, so two runs on one MySQL
//! server never share it. The server, user and password come from `DATABASE_URL` (environment,
//! then `.env.testing`, then `.env`, as the test suite reads them), but the database name in it is
//! always replaced, [`assert_harness_database`] refuses any name outside [`PREFIX`] before anything
//! runs, and [`refuse_other_database_urls`] refuses to run when `DB_WRITE_URL` or `DB_READ_HOSTS`
//! (which the app would honour beside `DATABASE_URL`) is set.
//!
//! **Clean-up.** [`Guard`] kills the server it started (by its own `Child`, never anything else) and
//! drops the database when the test ends, whether it passed, failed or panicked; connections still
//! on that database (a test's own transaction left open by a panic) are ended first.
//!
//! **Lock errors.** Every test prints how many deadlocks and lock wait timeouts InnoDB counted
//! during it (`LockErrors`, from `information_schema.INNODB_METRICS`), so a green run says how many
//! were absorbed. The counters cover the whole MySQL server: exact on CI, approximate on a shared
//! one.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::favourites::models::UserFavourite;
use app::modules::initiatives::models::Initiative;
use app::modules::issues::models::{Issue, IssueRelation};
use app::modules::issues::write;
use app::modules::plans::models::PROJECT_PLANABLE;
use app::modules::projects::lifecycle::trash_project;
use app::modules::projects::models::{Project, ProjectLabel, ProjectMilestone};
use app::modules::teams::models::{Label, Team, WorkflowState};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use app::oauth::models::OAuthClient;
use app::oauth::tokens::{self, Approval};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::Application;
use laravel::db::{self, AssertSqlSafe};
use laravel::http::client::{Client, reqwest};
use laravel::model::create;
use laravel::stream::{self, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The one database these tests use: one per test process, dropped by each test's [`Guard`].
fn database_name() -> String {
    format!("{PREFIX}_real_{}", std::process::id())
}
/// Every database the harness may create or drop starts with this.
const PREFIX: &str = "open_aims_rust_test_p2t9";

const REDIRECT_URI: &str = "http://127.0.0.1/callback";
const VERIFIER: &str = "p2t9-real-server-verifier-0123456789-abcdefghijklmnop";

const STATES: [(&str, &str); 7] = [
    ("Triage", "triage"),
    ("Backlog", "backlog"),
    ("Todo", "unstarted"),
    ("In Progress", "started"),
    ("Done", "completed"),
    ("Canceled", "canceled"),
    // A second started state, so a transition and an update can both move an issue to "started"
    // with two different states and their `status_changed` rows can be told apart.
    ("In Review", "started"),
];

// ---------------------------------------------------------------------------------------------
// Database name and environment
// ---------------------------------------------------------------------------------------------

/// Panics unless `name` is one of the harness's databases.
fn assert_harness_database(name: &str) {
    assert!(
        name.starts_with(PREFIX) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "refusing to touch database {name:?}: the real-server tests only use databases starting with `{PREFIX}`"
    );
}

/// The database name in a `mysql://` URL.
fn database_in(url: &str) -> Option<&str> {
    let rest = url.split(['?', '#']).next()?.split_once("://")?.1;
    let path = rest.split_once('/')?.1;
    (!path.is_empty()).then_some(path)
}

/// `url` pointing at [`database_name`] on the same server, with the same credentials.
fn harness_url(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").expect("DATABASE_URL has a scheme");
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let server = rest.split_once('/').map_or(rest, |(server, _)| server);
    let url = format!("{scheme}://{server}/{}", database_name());
    assert_harness_database(database_in(&url).expect("the harness URL names a database"));
    url
}

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// `DATABASE_URL` as the test suite reads it: the environment, then `.env.testing`, then `.env`.
fn configured_database_url() -> String {
    if let Ok(url) = std::env::var("DATABASE_URL") {
        return url;
    }
    for file in [".env.testing", ".env"] {
        let Ok(text) = std::fs::read_to_string(manifest_dir().join(file)) else {
            continue;
        };
        if let Some(url) = text.lines().find_map(|line| line.trim().strip_prefix("DATABASE_URL=")) {
            return url.trim().trim_matches('"').to_owned();
        }
    }
    "mysql://root@127.0.0.1:3306/open_aims_rust_test".to_owned()
}

/// The app reads `DB_WRITE_URL` and `DB_READ_HOSTS` beside `DATABASE_URL` (`apply_env`): either
/// would send queries to a database whose name this harness does not control. Refuse to run when
/// one is set in the environment or in the `.env` files the server and the tests read.
fn refuse_other_database_urls() {
    for key in ["DB_WRITE_URL", "DB_READ_HOSTS"] {
        let in_environment = std::env::var(key).is_ok_and(|value| !value.trim().is_empty());
        let in_files = [".env.testing", ".env"].iter().any(|file| {
            std::fs::read_to_string(manifest_dir().join(file)).is_ok_and(|text| {
                text.lines().any(|line| {
                    line.trim()
                        .strip_prefix(key)
                        .and_then(|rest| rest.strip_prefix('='))
                        .is_some_and(|value| !value.trim().trim_matches('"').is_empty())
                })
            })
        });
        assert!(
            !in_environment && !in_files,
            "refusing to run: `{key}` is set, and the app would use it beside the harness's own database"
        );
    }
}

fn random_app_key() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("random bytes");
    format!("base64:{}", STANDARD.encode(bytes))
}

/// What the server process and the test's own application share. The server also reads `.env` from
/// the project directory; these win over it.
fn environment(database_url: &str, app_url: &str, app_key: &str) -> Vec<(&'static str, String)> {
    vec![
        ("APP_ENV", "testing".into()),
        ("APP_DEBUG", "true".into()),
        ("APP_KEY", app_key.into()),
        // As `src/testing.rs` does for the in-process tests: `.env.example` sets `es`.
        ("APP_LOCALE", "en".into()),
        ("APP_URL", app_url.into()),
        // As in `.env.example`: without it the default connection is not the `mysql` one that
        // `src/config/database.rs` configures (whole-second timestamps, the lock wait bound).
        ("DB_CONNECTION", "mysql".into()),
        ("DATABASE_URL", database_url.into()),
        ("BCRYPT_ROUNDS", "4".into()),
        ("BROADCAST_CONNECTION", "discard".into()),
        ("CACHE_STORE", "memory".into()),
        ("FEATURE_STORE", "memory".into()),
        ("INERTIA_SSR", "false".into()),
        ("MAIL_MAILER", "log".into()),
        ("OTEL_SDK_DISABLED", "true".into()),
        ("QUEUE_CONNECTION", "sync".into()),
        ("SEARCH_ENGINE", "database".into()),
        ("SESSION_DRIVER", "memory".into()),
        ("SMS_SENDER", "log".into()),
        ("WORKFLOW_STORE", "memory".into()),
        ("LOG_CHANNEL", "stderr".into()),
        ("LOG_LEVEL", "warn".into()),
    ]
}

fn test_application(env: &[(&'static str, String)]) -> Application {
    app::configure()
        .for_testing(manifest_dir())
        .with_envs(env.iter().map(|(key, value)| (*key, value.clone())))
        .create()
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_open-aims-rust")
}

fn log_path(name: &str) -> PathBuf {
    let dir = manifest_dir().join("target").join("real_server");
    std::fs::create_dir_all(&dir).expect("target/real_server");
    dir.join(format!("{name}.log"))
}

fn tail(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}

// ---------------------------------------------------------------------------------------------
// The guard: the server process and the database
// ---------------------------------------------------------------------------------------------

/// Kills the server this test started and drops [`database_name`], on every way out of the test.
struct Guard {
    child: Option<Child>,
    env: Vec<(&'static str, String)>,
    log: PathBuf,
}

impl Guard {
    fn stop_server(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("--- server log ({}) ---\n{}", self.log.display(), tail(&self.log));
        }
        self.stop_server();
        // `Drop` cannot await, and this may run inside the test's runtime: a thread of its own,
        // with its own runtime and application, drops the database.
        let env = self.env.clone();
        let dropped = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            runtime.block_on(drop_database(&env))
        })
        .join();
        match dropped {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("could not drop {}: {error}", database_name()),
            Err(_) => eprintln!("could not drop {}: the clean-up thread panicked", database_name()),
        }
    }
}

async fn drop_database(env: &[(&'static str, String)]) -> laravel::Result<()> {
    let url = env
        .iter()
        .find(|(key, _)| *key == "DATABASE_URL")
        .map(|(_, value)| value.clone())
        .expect("DATABASE_URL");
    let name = database_in(&url).expect("a database name").to_owned();
    assert_harness_database(&name);
    drop_application(env)
        .scope(async || {
            // A test that panicked inside one of its own transactions (a forced order) leaves that
            // connection open with its locks, and the drop would wait on it: end every other
            // connection still using this database first (review 3.12 m5). The name was checked above.
            // The application's pool has one connection (review 3.12 r3), so `CONNECTION_ID()` below
            // names the session that sends the `KILL`s and the `DROP`.
            let others: Vec<u64> =
                db::query!("SELECT ID FROM information_schema.PROCESSLIST WHERE DB = {name} AND ID <> CONNECTION_ID()")
                    .select()
                    .await?
                    .into_iter()
                    .filter_map(|row| row.try_get::<u64>("ID").ok())
                    .collect();
            for id in others {
                // Gone already is fine.
                let _ = db::default_connection()?
                    .query(AssertSqlSafe(format!("KILL {id}")))
                    .unprepared()
                    .await;
            }
            // One connection for both statements; never wait forever on a metadata lock that a dying
            // connection still holds.
            db::default_connection()?
                .query(AssertSqlSafe(format!(
                    "SET SESSION lock_wait_timeout = 10; DROP DATABASE IF EXISTS `{name}`"
                )))
                .unprepared()
                .await
                .map(|_| ())
        })
        .await
}

/// The drop guard's application: [`test_application`] with a pool of ONE connection
/// (`DB_MAX_CONNECTIONS=1`), so every statement it sends runs in the same session.
fn drop_application(env: &[(&'static str, String)]) -> Application {
    let mut env = env.to_vec();
    env.push(("DB_MAX_CONNECTIONS", "1".to_owned()));
    test_application(&env)
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a free port")
        .local_addr()
        .expect("its address")
        .port()
}

// ---------------------------------------------------------------------------------------------
// The world
// ---------------------------------------------------------------------------------------------

struct Member {
    user: User,
    token: String,
}

struct World {
    app: Application,
    guard: Guard,
    base: String,
    http: Client,
    workspace: Workspace,
    team: Team,
    states: Vec<WorkflowState>,
    /// ENG-1 .. ENG-n, in Backlog, by number.
    issues: Vec<Issue>,
    labels: Vec<Label>,
    ada: Member,
    ben: Member,
}

async fn seed(env: &[(&'static str, String)], pool: u64) -> laravel::Result<(Application, Seeded)> {
    let app = test_application(env);
    let seeded = app
        .scope(async || -> laravel::Result<Seeded> {
            let ada = User::factory().create().await?;
            let ben = User::factory().create().await?;
            let workspace = create!(Workspace::factory() { owner: &ada }).await?;
            create!(WorkspaceMember::factory() { workspace: &workspace, user: &ada, role: "owner" }).await?;
            create!(WorkspaceMember::factory() { workspace: &workspace, user: &ben, role: "member" }).await?;
            let team = create!(Team::factory() {
                workspace: &workspace,
                key: "ENG",
                name: "Engineering",
                issue_counter: pool,
            })
            .await?;
            let mut states = Vec::new();
            for (position, (name, kind)) in (0_u16..).zip(STATES) {
                states.push(
                    create!(WorkflowState::factory() { team: &team, name: name, kind: kind, position: position })
                        .await?,
                );
            }
            let mut issues = Vec::new();
            for number in 1..=pool {
                issues.push(
                    Issue::factory()
                        .in_team(&team, &states[1], &ada)
                        .create()
                        .number(number)
                        .title(format!("ENG-{number}"))
                        .await?,
                );
            }
            let mut labels = Vec::new();
            for name in ["alpha", "beta", "gamma", "delta"] {
                labels.push(create!(Label::factory() { team: &team, name: name, color: "#64748b" }).await?);
            }
            Ok(Seeded {
                ada,
                ben,
                workspace,
                team,
                states,
                issues,
                labels,
            })
        })
        .await?;
    Ok((app, seeded))
}

struct Seeded {
    ada: User,
    ben: User,
    workspace: Workspace,
    team: Team,
    states: Vec<WorkflowState>,
    issues: Vec<Issue>,
    labels: Vec<Label>,
}

impl World {
    /// A fresh world whose team ENG has `issues` Backlog issues (ENG-1 .. ENG-`issues`).
    async fn start(name: &str, issues: u64) -> World {
        refuse_other_database_urls();
        let database_url = harness_url(&configured_database_url());
        let started = Instant::now();
        let port = free_port();
        let base = format!("http://127.0.0.1:{port}");
        let env = environment(&database_url, &base, &random_app_key());
        let log = log_path(name);
        // The guard exists before anything is created, so a failure from here on still cleans up.
        let mut guard = Guard {
            child: None,
            env: env.clone(),
            log: log.clone(),
        };

        // A fresh database, created and migrated by the binary itself.
        let migrated = Command::new(binary())
            .args(["migrate:fresh", "--force"])
            .current_dir(manifest_dir())
            .envs(env.iter().map(|(key, value)| (*key, value.as_str())))
            .output()
            .expect("the binary runs");
        assert!(
            migrated.status.success(),
            "migrate:fresh failed:\n{}\n{}",
            String::from_utf8_lossy(&migrated.stdout),
            String::from_utf8_lossy(&migrated.stderr)
        );

        let migrated_at = started.elapsed();
        let (app, seeded) = seed(&env, issues).await.expect("the seed runs");
        let seeded_at = started.elapsed();

        let file = File::create(&log).expect("a log file");
        guard.child = Some(
            Command::new(binary())
                .args(["serve", "--host", "127.0.0.1", "--port", &port.to_string()])
                .current_dir(manifest_dir())
                .envs(env.iter().map(|(key, value)| (*key, value.as_str())))
                .stdout(Stdio::from(file.try_clone().expect("the log file")))
                .stderr(Stdio::from(file))
                .spawn()
                .expect("the server starts"),
        );

        let http = Client::new().configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::none()));
        let mut world = World {
            app,
            guard,
            base,
            http,
            workspace: seeded.workspace,
            team: seeded.team,
            states: seeded.states,
            issues: seeded.issues,
            labels: seeded.labels,
            ada: Member {
                user: seeded.ada,
                token: String::new(),
            },
            ben: Member {
                user: seeded.ben,
                token: String::new(),
            },
        };
        let app = world.app.clone();
        app.scope(async || {
            world.wait_until_up().await;
            let client_id = world.register_client().await;
            world.ada.token = world.access_token(&client_id, world.ada.user.id).await;
            world.ben.token = world.access_token(&client_id, world.ben.user.id).await;
        })
        .await;
        eprintln!(
            "[real_server] {name}: setup {:.1} s (migrate {:.1} s, seed of {issues} issues {:.1} s, server and tokens {:.1} s)",
            started.elapsed().as_secs_f64(),
            migrated_at.as_secs_f64(),
            (seeded_at - migrated_at).as_secs_f64(),
            (started.elapsed() - seeded_at).as_secs_f64(),
        );
        world
    }

    async fn wait_until_up(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(child) = self.guard.child.as_mut()
                && let Ok(Some(status)) = child.try_wait()
            {
                panic!("the server exited with {status}:\n{}", tail(&self.guard.log));
            }
            let up = self
                .http
                .get(format!("{}/up", self.base))
                .timeout(Duration::from_secs(2))
                .send()
                .await;
            if up.is_ok_and(|response| response.status() == 200) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the server did not answer /up within 60 s:\n{}",
                tail(&self.guard.log)
            );
            laravel::task::sleep(Duration::from_millis(100)).await;
        }
    }

    /// A public client, registered through the app's own `POST /oauth/register`.
    async fn register_client(&self) -> String {
        let response = self
            .http
            .post(format!("{}/oauth/register", self.base))
            .json(json!({ "client_name": "real-server test", "redirect_uris": [REDIRECT_URI] }))
            .send()
            .await
            .expect("the registration request");
        assert_eq!(response.status(), 200, "registration: {}", response.text());
        let body: Value = response.json().expect("JSON");
        body["client_id"].as_str().expect("a client id").to_owned()
    }

    /// An access token for `user_id`: the code the consent screen would issue
    /// (`tokens::create_code`, the function `POST /oauth/authorize` calls), exchanged at the
    /// app's own `POST /oauth/token` with PKCE.
    async fn access_token(&self, client_id: &str, user_id: u64) -> String {
        let client = OAuthClient::first_where(OAuthClient::id.eq(client_id))
            .await
            .expect("the client query")
            .expect("the registered client");
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes()));
        let code = tokens::create_code(Approval {
            client: &client,
            user_id,
            redirect_uri: REDIRECT_URI,
            code_challenge: &challenge,
        })
        .await
        .expect("a code");
        let response = self
            .http
            .post(format!("{}/oauth/token", self.base))
            .form([
                ("grant_type", "authorization_code"),
                ("code", code.as_str()),
                ("redirect_uri", REDIRECT_URI),
                ("client_id", client_id),
                ("code_verifier", VERIFIER),
            ])
            .send()
            .await
            .expect("the token request");
        assert_eq!(response.status(), 200, "token: {}", response.text());
        let body: Value = response.json().expect("JSON");
        body["access_token"].as_str().expect("an access token").to_owned()
    }

    /// Another member of the workspace, with 120 calls a minute to `/mcp` of their own: a test that
    /// makes more than that takes one per round.
    async fn new_member(&self) -> Member {
        let user = User::factory().create().await.expect("a user");
        create!(WorkspaceMember::factory() { workspace: &self.workspace, user: &user, role: "member" })
            .await
            .expect("their membership");
        let client_id = self.register_client().await;
        let token = self.access_token(&client_id, user.id).await;
        Member { user, token }
    }

    fn issue(&self, number: u64) -> &Issue {
        &self.issues[usize::try_from(number - 1).expect("a small number")]
    }

    fn state(&self, name: &str) -> &WorkflowState {
        self.states
            .iter()
            .find(|state| state.name == name)
            .expect("a seeded state")
    }

    /// The door for `user`, for the test's own reads and side transactions.
    async fn door(&self, user: &User) -> CurrentWorkspace {
        CurrentWorkspace::for_member(self.workspace.clone(), user.id)
            .await
            .expect("the door")
            .expect("a member")
    }

    /// One `tools/call` as `member`.
    async fn tool(&self, member: &Member, name: &str, arguments: Value) -> Answer {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments },
        });
        let response = self
            .http
            .post(format!("{}/mcp", self.base))
            .token(&member.token)
            .header("accept", "application/json, text/event-stream")
            .json(body)
            .timeout(Duration::from_secs(240))
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => return Answer::Http(0, error.to_string()),
        };
        if response.status() != 200 {
            return Answer::Http(response.status().as_u16(), response.text().into_owned());
        }
        let reply: Value = match response.json() {
            Ok(reply) => reply,
            Err(_) => return Answer::Http(200, response.text().into_owned()),
        };
        if let Some(error) = reply.get("error") {
            return Answer::Rpc(error["code"].as_i64().unwrap_or(0), error.to_string());
        }
        let text = reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if reply["result"]["isError"] == true {
            return Answer::Refused(text);
        }
        Answer::Done(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// `calls` sent at once (every request is built first, then all are polled together).
    async fn all_at_once(&self, calls: Vec<(&Member, &str, Value)>) -> Vec<Answer> {
        let futures: Vec<_> = calls
            .into_iter()
            .map(|(member, name, arguments)| self.tool(member, name, arguments))
            .collect();
        let count = futures.len();
        stream::iter(futures).buffered(count.max(1)).collect().await
    }

    /// A signed-in browser session for `user` (`POST /login`, as the login form sends it).
    async fn web_session(&self, user: &User) -> Web {
        let response = self
            .http
            .post(format!("{}/login", self.base))
            .header("accept", "application/json")
            .header("sec-fetch-site", "same-origin")
            .json(json!({ "email": user.email, "password": "password" }))
            .send()
            .await
            .expect("the login request");
        assert_eq!(response.status(), 200, "login: {}", response.text());
        let mut cookies = BTreeMap::new();
        for value in response.headers().get_all("set-cookie") {
            let value = value.to_str().expect("an ASCII cookie");
            if let Some((name, value)) = value.split(';').next().and_then(|pair| pair.split_once('=')) {
                cookies.insert(name.trim().to_owned(), value.trim().to_owned());
            }
        }
        assert!(!cookies.is_empty(), "the login set no cookie");
        Web {
            cookie: cookies
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join("; "),
        }
    }

    /// A same-origin JSON `POST` from `web`'s browser; the status and the body.
    async fn web_post(&self, web: &Web, path: &str, body: Value) -> (u16, String) {
        self.web_send(web, false, path, body).await
    }

    /// A same-origin JSON `PATCH` from `web`'s browser; the status and the body.
    async fn web_patch(&self, web: &Web, path: &str, body: Value) -> (u16, String) {
        self.web_send(web, true, path, body).await
    }

    async fn web_send(&self, web: &Web, patch: bool, path: &str, body: Value) -> (u16, String) {
        let url = format!("{}{path}", self.base);
        let request = if patch {
            self.http.patch(url)
        } else {
            self.http.post(url)
        };
        let response = request
            .header("accept", "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("cookie", &web.cookie)
            .json(body)
            .timeout(Duration::from_secs(240))
            .send()
            .await;
        match response {
            Ok(response) => (response.status().as_u16(), response.text().into_owned()),
            Err(error) => (0, error.to_string()),
        }
    }

    /// Deadlocks and lock wait timeouts so far, from InnoDB's own counters (`INNODB_METRICS`). They
    /// count for the whole MySQL server, so another client of a shared server could add to them
    /// (exact on CI, whose MySQL serves only this job). Per-connection error counts
    /// (`performance_schema`) cannot replace them: the framework discards a connection after a
    /// deadlock, and its counts go with it.
    async fn lock_errors(&self) -> LockErrors {
        let metric = async |name: &str| -> u64 {
            db::query!("SELECT CAST(COUNT AS UNSIGNED) FROM information_schema.INNODB_METRICS WHERE NAME = {name}")
                .scalar::<u64>()
                .await
                .expect("INNODB_METRICS is readable")
                .unwrap_or(0)
        };
        LockErrors {
            deadlocks: metric("lock_deadlocks").await,
            timeouts: metric("lock_timeouts").await,
            waits: global_status("Innodb_row_lock_waits").await,
        }
    }

    async fn count(&self, sql: AssertSqlSafe<String>) -> i64 {
        db::default_connection()
            .expect("a connection")
            .query(sql)
            .scalar::<i64>()
            .await
            .expect("the count")
            .unwrap_or(0)
    }

    async fn issue_row(&self, id: u64) -> laravel::db::Row {
        db::query!(
            "SELECT id, number, workflow_state_id, assignee_user_id, project_id, project_milestone_id,
                    parent_issue_id, archived_at, started_at
             FROM issues WHERE id = {id}"
        )
        .select_one()
        .await
        .expect("the issue query")
        .expect("the issue")
    }

    /// `(kind, payload)` of the issue's history, in order.
    async fn activities(&self, issue_id: u64) -> Vec<(String, Value)> {
        db::query!("SELECT kind, payload FROM issue_activities WHERE issue_id = {issue_id} ORDER BY id")
            .select()
            .await
            .expect("the activity query")
            .into_iter()
            .map(|row| {
                let kind: String = row.try_get("kind").expect("kind");
                let payload: Option<String> = row.try_get("payload").expect("payload");
                let payload = payload.map_or(Value::Null, |text| serde_json::from_str(&text).expect("JSON"));
                (kind, payload)
            })
            .collect()
    }
}

struct Web {
    cookie: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct LockErrors {
    deadlocks: u64,
    timeouts: u64,
    /// Row lock waits (`Innodb_row_lock_waits`): not an error, printed so a run shows how much the
    /// locks serialised. Whole server, like the other two.
    waits: u64,
}

impl std::ops::Sub for LockErrors {
    type Output = Self;

    fn sub(self, before: Self) -> Self {
        Self {
            deadlocks: self.deadlocks.saturating_sub(before.deadlocks),
            timeouts: self.timeouts.saturating_sub(before.timeouts),
            waits: self.waits.saturating_sub(before.waits),
        }
    }
}

/// What a `tools/call` came back with. The texts and codes are read through `Debug`, in the
/// failure messages.
#[derive(Debug, Clone)]
#[allow(dead_code)]
enum Answer {
    /// The tool's payload (decoded JSON, or the text as a string).
    Done(Value),
    /// The tool refused (`isError: true`) with this text.
    Refused(String),
    /// A JSON-RPC error envelope (`-32603` for an unexpected failure).
    Rpc(i64, String),
    /// Anything but a `200` (0: no answer at all).
    Http(u16, String),
}

impl Answer {
    fn is_failure(&self) -> bool {
        matches!(self, Answer::Rpc(..) | Answer::Http(..))
    }

    fn done(&self) -> &Value {
        match self {
            Answer::Done(value) => value,
            other => panic!("expected a successful call, got {other:?}"),
        }
    }
}

fn assert_no_failure(answers: &[Answer], what: &str) {
    let failures: Vec<&Answer> = answers.iter().filter(|answer| answer.is_failure()).collect();
    assert!(
        failures.is_empty(),
        "{what}: {} call(s) failed: {failures:#?}",
        failures.len()
    );
}

/// Runs `body` against a fresh world on a runtime of its own, then reports the lock errors the
/// server absorbed and how long it took.
fn real_test(name: &str, issues: u64, body: impl AsyncFnOnce(&World)) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let world = World::start(name, issues).await;
        let app = world.app.clone();
        let started = Instant::now();
        app.scope(async || {
            let before = world.lock_errors().await;
            body(&world).await;
            let seen = world.lock_errors().await - before;
            // Reached only when every answer passed its checks: whatever happened was absorbed.
            eprintln!(
                "[real_server] {name}: {:.1} s; InnoDB deadlocks {}, lock wait timeouts {}, row lock waits {}, every answer as expected",
                started.elapsed().as_secs_f64(),
                seen.deadlocks,
                seen.timeouts,
                seen.waits,
            );
        })
        .await;
        drop(world);
    });
}

fn identifier(issue: &Issue) -> String {
    format!("ENG-{}", issue.number)
}

fn sql(text: String) -> AssertSqlSafe<String> {
    AssertSqlSafe(text)
}

// ---------------------------------------------------------------------------------------------
// The harness refuses other databases
// ---------------------------------------------------------------------------------------------

#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_harness_only_touches_its_own_databases() {
    for url in [
        "mysql://root@127.0.0.1:3306/open_aims_rust",
        "mysql://root:secret@db.example:3307/dermolinear?ssl-mode=DISABLED",
        "mysql://root@127.0.0.1:3306/aims_reference",
        "mysql://root@127.0.0.1:3306",
    ] {
        let url = harness_url(url);
        assert_eq!(database_in(&url), Some(database_name().as_str()), "{url}");
    }
    assert_eq!(
        harness_url("mysql://root:secret@db.example:3307/dermolinear?ssl-mode=DISABLED"),
        format!(
            "mysql://root:secret@db.example:3307/open_aims_rust_test_p2t9_real_{}",
            std::process::id()
        )
    );
    for name in [
        "open_aims_rust",
        "open_aims_rust_test",
        "dermolinear",
        "aims_reference",
        "open_aims_rust_test_p2t9`; DROP",
    ] {
        let refused = std::panic::catch_unwind(|| assert_harness_database(name));
        assert!(refused.is_err(), "{name} must be refused");
    }
}

// ---------------------------------------------------------------------------------------------
// Brief case 5: comments
// ---------------------------------------------------------------------------------------------

/// No lock is involved: each comment is one insert. Twenty at once on one issue must all be kept.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn twenty_comments_on_one_issue_are_all_kept() {
    real_test("comments", 1, async |w| {
        let issue = w.issue(1);
        let calls = (0..20)
            .map(|n| {
                let member = if n % 2 == 0 { &w.ada } else { &w.ben };
                (
                    member,
                    "issues-comment",
                    json!({ "identifier": identifier(issue), "body": format!("comment {n}") }),
                )
            })
            .collect();
        let answers = w.all_at_once(calls).await;
        assert_no_failure(&answers, "issues-comment");
        let bodies = db::query!("SELECT body FROM comments WHERE issue_id = {issue.id} ORDER BY id")
            .select()
            .await
            .expect("comments")
            .into_iter()
            .map(|row| row.try_get::<String>("body").expect("body"))
            .collect::<BTreeSet<_>>();
        let expected = (0..20).map(|n| format!("comment {n}")).collect::<BTreeSet<_>>();
        assert_eq!(bodies, expected);
    });
}

fn either(w: &World, n: usize) -> &Member {
    if n.is_multiple_of(2) { &w.ada } else { &w.ben }
}

fn refused_with<'a>(answers: &'a [Answer], fragment: &str) -> Vec<&'a Answer> {
    answers
        .iter()
        .filter(|answer| matches!(answer, Answer::Refused(text) if text.contains(fragment)))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Brief case 1: numbering from both transports (`ws.increment`)
// ---------------------------------------------------------------------------------------------

/// Ten web `POST /issues` and ten `issues-create` on one team at once: numbers 1..20, no gap, no
/// duplicate, and the team's counter at 20. Three teams, one after the other.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn numbering_from_web_and_mcp_has_no_gap_or_duplicate() {
    real_test("numbering", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        for round in 0..3 {
            let key = format!("N{round}");
            let team = create!(Team::factory() { workspace: &w.workspace, key: key.as_str(), name: key.as_str() })
                .await
                .expect("a team");
            for (position, (name, kind)) in (0_u16..).zip(STATES) {
                create!(WorkflowState::factory() { team: &team, name: name, kind: kind, position: position })
                    .await
                    .expect("a state");
            }

            let web_calls =
                (0..10).map(|n| w.web_post(&web, "/issues", json!({ "title": format!("web {n}"), "team_key": key })));
            let mcp_calls = (0..10).map(|n| {
                w.tool(
                    either(w, n),
                    "issues-create",
                    json!({ "team_key": key, "title": format!("mcp {n}"), "skip_plan": true, "skip_scrum": true }),
                )
            });
            let (web_answers, mcp_answers) = tokio::join!(
                stream::iter(web_calls.collect::<Vec<_>>())
                    .buffered(10)
                    .collect::<Vec<_>>(),
                stream::iter(mcp_calls.collect::<Vec<_>>())
                    .buffered(10)
                    .collect::<Vec<_>>(),
            );

            let web_failures: Vec<_> = web_answers.iter().filter(|(status, _)| *status != 302).collect();
            assert!(
                web_failures.is_empty(),
                "round {round}: web creates failed: {web_failures:#?}"
            );
            assert_no_failure(&mcp_answers, "issues-create");
            assert!(
                mcp_answers.iter().all(|answer| matches!(answer, Answer::Done(_))),
                "{mcp_answers:#?}"
            );

            let numbers: Vec<u64> = db::query!("SELECT number FROM issues WHERE team_id = {team.id} ORDER BY number")
                .select()
                .await
                .expect("numbers")
                .into_iter()
                .map(|row| row.try_get("number").expect("number"))
                .collect();
            assert_eq!(numbers, (1..=20).collect::<Vec<u64>>(), "round {round}");
            let counter: u64 = db::query!("SELECT issue_counter FROM teams WHERE id = {team.id}")
                .scalar()
                .await
                .expect("the counter")
                .expect("the team");
            assert_eq!(counter, 20, "round {round}");
        }
    });
}

// ---- Phase 3 task 1 ----
/// Review 3.1, I1: twenty `issues-create` with labels at once, alternating between two teams (so
/// the team locks do not serialise them), five rounds. None may fail, every issue gets its two
/// links and its plan. Task 3.11: the label links go through `ws.pivot(..).attach_new`, with no
/// `FOR UPDATE` read of the brand-new `issue_id` (which took the supremum gap of `issue_labels`
/// that concurrent creates shared), so InnoDB counts no deadlock at all (before: 5 to 6 per run,
/// absorbed by the retries; `transaction_with_attempts(3, ..)` stays as the backstop).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn creates_with_labels_in_two_teams_never_fail() {
    real_test("creates_with_labels", 0, async |w| {
        let before = w.lock_errors().await;
        for round in 0..5 {
            let mut keys = Vec::new();
            for side in ["A", "B"] {
                let key = format!("L{round}{side}");
                let team = create!(Team::factory() { workspace: &w.workspace, key: key.as_str(), name: key.as_str() })
                    .await
                    .expect("a team");
                for (position, (name, kind)) in (0_u16..).zip(STATES) {
                    create!(WorkflowState::factory() { team: &team, name: name, kind: kind, position: position })
                        .await
                        .expect("a state");
                }
                for name in ["alpha", "beta"] {
                    create!(Label::factory() { team: &team, name: name, color: "#64748b" })
                        .await
                        .expect("a label");
                }
                keys.push((key, team));
            }

            let calls = (0..20)
                .map(|n| {
                    let (key, _) = &keys[n % 2];
                    (
                        either(w, n),
                        "issues-create",
                        json!({
                            "team_key": key,
                            "title": format!("labelled {n}"),
                            "labels": ["alpha", "beta"],
                            "skip_scrum": true,
                            "plan_content": format!("plan {n}"),
                        }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "issues-create with labels");
            assert!(
                answers.iter().all(|answer| matches!(answer, Answer::Done(_))),
                "round {round}: {answers:#?}"
            );

            for (key, team) in &keys {
                let issues = w
                    .count(sql(format!("SELECT COUNT(*) FROM issues WHERE team_id = {}", team.id)))
                    .await;
                let links = w
                    .count(sql(format!(
                        "SELECT COUNT(*) FROM issue_labels JOIN issues ON issues.id = issue_labels.issue_id \
                         WHERE issues.team_id = {}",
                        team.id
                    )))
                    .await;
                let plans = w
                    .count(sql(format!(
                        "SELECT COUNT(*) FROM plans JOIN issues ON issues.id = plans.planable_id \
                         WHERE issues.team_id = {} AND plans.version = 1 AND plans.is_current = 1",
                        team.id
                    )))
                    .await;
                assert_eq!((issues, links, plans), (10, 20, 10), "round {round}, team {key}");
            }
        }
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!((w.lock_errors().await - before).deadlocks, 0, "no deadlock");
    });
}
// ---- end Phase 3 task 1 ----

// ---------------------------------------------------------------------------------------------
// Brief case 2 and review 2.7 #1: plans of one issue (issue lock in `save_edit`, plan lock)
// ---------------------------------------------------------------------------------------------

/// Twenty `issues-update` with a plan on one issue at once: one current plan, versions 1..20.
/// Three issues, one after the other.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn plan_updates_on_one_issue_leave_one_current_plan() {
    real_test("plans_one_issue", 3, async |w| {
        for round in 0..3_u64 {
            let issue = w.issue(1 + round);
            let calls = (0..20)
                .map(|n| {
                    (
                        either(w, n),
                        "issues-update",
                        json!({ "identifier": identifier(issue), "plan_content": format!("plan {n}"), "plan_format": "md" }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "issues-update with a plan");

            let rows =
                db::query!("SELECT version, is_current FROM plans WHERE planable_id = {issue.id} ORDER BY version")
                    .select()
                    .await
                    .expect("plans");
            let versions: Vec<u32> = rows
                .iter()
                .map(|row| row.try_get("version").expect("version"))
                .collect();
            let current = rows
                .iter()
                .filter(|row| row.try_get::<bool>("is_current").expect("is_current"))
                .count();
            assert_eq!(versions, (1..=20).collect::<Vec<u32>>(), "round {round}: versions");
            assert_eq!(current, 1, "round {round}: current plans");
        }
    });
}

/// Review 2.7, N2: twenty plans attached at once to twenty issues that have none: no call fails,
/// each issue has exactly its one plan. With the `FOR UPDATE` plan read of task 2.7 these deadlocked
/// on the `plans` index's supremum gap and some ran out of retries (red on `b22ebb8`); the read is
/// plain since task 2.9.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn plan_updates_on_different_issues_never_fail() {
    real_test("plans_many_issues", 89, async |w| {
        for round in 0..4_u64 {
            let issues: Vec<&Issue> = (0..20).map(|n| w.issue(10 + round * 20 + n)).collect();
            let calls = issues
                .iter()
                .enumerate()
                .map(|(n, issue)| {
                    (
                        either(w, n),
                        "issues-update",
                        json!({ "identifier": identifier(issue), "plan_content": "plan", "plan_format": "md" }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "issues-update with a plan, many issues");
            for issue in issues {
                let plans = w
                    .count(sql(format!(
                        "SELECT COUNT(*) FROM plans WHERE planable_id = {} AND is_current = 1 AND version = 1",
                        issue.id
                    )))
                    .await;
                assert_eq!(plans, 1, "round {round}: {}", identifier(issue));
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Brief case 3 and review 2.7 #2-#5, N2: `issues-link` (both issues locked in id order)
// ---------------------------------------------------------------------------------------------

async fn relation_count(w: &World, a: &Issue, b: &Issue, kind: &str) -> i64 {
    w.count(sql(format!(
        "SELECT COUNT(*) FROM issue_relations WHERE type = '{kind}' AND \
         ((source_issue_id = {a} AND target_issue_id = {b}) OR (source_issue_id = {b} AND target_issue_id = {a}))",
        a = a.id,
        b = b.id
    )))
    .await
}

/// Ten `related` A→B and ten B→A at once: one row (the unique key cannot catch this pair, only
/// the lock can), one call creates it and every other answer is "already exists". Five pairs.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn related_links_in_both_directions_make_one_row() {
    real_test("links_related_both_ways", 10, async |w| {
        for round in 0..5_u64 {
            let (a, b) = (w.issue(1 + 2 * round), w.issue(2 + 2 * round));
            let calls = (0..20)
                .map(|n| {
                    let (from, to) = if n % 2 == 0 { (a, b) } else { (b, a) };
                    (
                        either(w, n / 2),
                        "issues-link",
                        json!({ "from": identifier(from), "to": identifier(to), "type": "related" }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "issues-link related");
            let created = answers
                .iter()
                .filter(|answer| matches!(answer, Answer::Done(_)))
                .count();
            assert_eq!(created, 1, "round {round}: {answers:#?}");
            assert_eq!(
                refused_with(&answers, "already exists").len(),
                19,
                "round {round}: {answers:#?}"
            );
            assert_eq!(relation_count(w, a, b, "related").await, 1, "round {round}");
        }
    });
}

/// Review 2.7 #3: twenty identical `blocks` A→B at once: one row, nineteen "already exists".
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn identical_blocks_links_make_one_row() {
    real_test("links_identical", 10, async |w| {
        for round in 0..5_u64 {
            let (a, b) = (w.issue(1 + 2 * round), w.issue(2 + 2 * round));
            let calls = (0..20)
                .map(|n| {
                    (
                        either(w, n),
                        "issues-link",
                        json!({ "from": identifier(a), "to": identifier(b), "type": "blocks" }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "issues-link blocks");
            assert_eq!(
                answers
                    .iter()
                    .filter(|answer| matches!(answer, Answer::Done(_)))
                    .count(),
                1
            );
            assert_eq!(
                refused_with(&answers, "already exists").len(),
                19,
                "round {round}: {answers:#?}"
            );
            assert_eq!(relation_count(w, a, b, "blocks").await, 1, "round {round}");
        }
    });
}

/// Review 2.7 #4: creating and removing one edge at once, from no edge and from an existing edge.
/// The end state is the one a serial order gives, and nothing fails.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn link_and_unlink_of_one_edge_follow_one_serial_order() {
    real_test("links_create_remove", 40, async |w| {
        let mut orders = BTreeMap::new();
        for round in 0..20_u64 {
            let (a, b) = (w.issue(1 + 2 * round), w.issue(2 + 2 * round));
            let link = json!({ "from": identifier(a), "to": identifier(b), "type": "blocks" });
            let existed = round % 2 == 1;
            if existed {
                w.tool(&w.ada, "issues-link", link.clone()).await.done();
            }
            let mut remove = link.clone();
            remove["remove"] = json!(true);
            let answers = w
                .all_at_once(vec![(&w.ada, "issues-link", link), (&w.ben, "issues-link", remove)])
                .await;
            assert_no_failure(&answers, "link ‖ unlink");
            let rows = relation_count(w, a, b, "blocks").await;
            let create = match &answers[0] {
                Answer::Done(_) => "created",
                Answer::Refused(text) if text.contains("already exists") => "already exists",
                other => panic!("round {round}: create answered {other:?}"),
            };
            let removal = match &answers[1] {
                Answer::Done(_) => "removed",
                Answer::Refused(text) if text.contains("No 'blocks' link exists") => "no link",
                other => panic!("round {round}: remove answered {other:?}"),
            };
            // The serial orders: create then remove, or remove then create.
            let order = match (existed, create, removal, rows) {
                (false, "created", "removed", 0) | (true, "already exists", "removed", 0) => "create, remove",
                (false, "created", "no link", 1) | (true, "created", "removed", 1) => "remove, create",
                outcome => panic!("round {round}: no serial order gives {outcome:?}"),
            };
            *orders.entry(order).or_insert(0) += 1;
        }
        eprintln!("[real_server] serial orders seen: {orders:?}");
    });
}

/// Review 2.7 #5: two removals at once of a `related` pair stored both ways (a legacy pair: the
/// tool itself never stores both): one call removes both rows, the other answers "No 'related'
/// link", nothing fails, no row is left.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn two_removals_of_a_related_pair_stored_both_ways() {
    real_test("links_double_remove", 30, async |w| {
        for round in 0..15_u64 {
            let (a, b) = (w.issue(1 + 2 * round), w.issue(2 + 2 * round));
            for (source, target) in [(a, b), (b, a)] {
                create!(IssueRelation::factory() {
                    source_issue_id: source.id,
                    target_issue_id: target.id,
                    kind: "related",
                    created_by_user_id: w.ada.user.id,
                })
                .await
                .expect("a relation");
            }
            let remove = |from: &Issue, to: &Issue| json!({ "from": identifier(from), "to": identifier(to), "type": "related", "remove": true });
            let answers = w
                .all_at_once(vec![
                    (&w.ada, "issues-link", remove(a, b)),
                    (&w.ben, "issues-link", remove(b, a)),
                ])
                .await;
            assert_no_failure(&answers, "two removals");
            assert_eq!(
                answers
                    .iter()
                    .filter(|answer| matches!(answer, Answer::Done(_)))
                    .count(),
                1,
                "round {round}: {answers:#?}"
            );
            assert_eq!(
                refused_with(&answers, "No 'related' link exists").len(),
                1,
                "round {round}: {answers:#?}"
            );
            assert_eq!(relation_count(w, a, b, "related").await, 0, "round {round}");
        }
    });
}

/// Review 2.7, N2: twenty links at once on twenty disjoint pairs: no call fails. With the
/// `FOR UPDATE` edge read of task 2.7 these deadlocked on gaps of `issue_relations_unique` and some
/// ran out of retries (red on `b22ebb8`); the read is plain since task 2.9.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn links_on_disjoint_pairs_never_fail() {
    real_test("links_disjoint", 120, async |w| {
        for round in 0..3_u64 {
            let pairs: Vec<(&Issue, &Issue)> = (0..20)
                .map(|n| (w.issue(1 + round * 40 + 2 * n), w.issue(2 + round * 40 + 2 * n)))
                .collect();
            let calls = pairs
                .iter()
                .enumerate()
                .map(|(n, (a, b))| {
                    (
                        either(w, n),
                        "issues-link",
                        json!({ "from": identifier(a), "to": identifier(b), "type": "blocks" }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "links on disjoint pairs");
            for (a, b) in pairs {
                assert_eq!(relation_count(w, a, b, "blocks").await, 1, "round {round}");
            }
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Review 2.7 I1 and #6: parent updates against links (`lock_for_edit`, retries)
// ---------------------------------------------------------------------------------------------

/// `issues-update X parent=P` against `issues-link P→X`, the same with the parent the higher id,
/// and crosswise parent updates (A under B ‖ B under A), twenty rounds each: no call fails.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn parent_updates_against_links_never_fail() {
    real_test("parent_vs_link", 120, async |w| {
        let update = |issue: &Issue, parent: &Issue| json!({ "identifier": identifier(issue), "parent": identifier(parent), "skip_plan": true });
        let link =
            |from: &Issue, to: &Issue| json!({ "from": identifier(from), "to": identifier(to), "type": "blocks" });
        for round in 0..20_u64 {
            let (low, high) = (w.issue(1 + 6 * round), w.issue(2 + 6 * round));
            let (low2, high2) = (w.issue(3 + 6 * round), w.issue(4 + 6 * round));
            let (a, b) = (w.issue(5 + 6 * round), w.issue(6 + 6 * round));
            let answers = w
                .all_at_once(vec![
                    // The review's scenario: X = the higher id under P = the lower id, link P→X.
                    (&w.ada, "issues-update", update(high, low)),
                    (&w.ben, "issues-link", link(low, high)),
                    // The other direction: the parent has the higher id, link from it.
                    (&w.ada, "issues-update", update(low2, high2)),
                    (&w.ben, "issues-link", link(high2, low2)),
                    // Crosswise parent updates (PHP deadlocks here too; both are accepted).
                    (&w.ada, "issues-update", update(a, b)),
                    (&w.ben, "issues-update", update(b, a)),
                ])
                .await;
            assert_no_failure(&answers, &format!("round {round}"));
            let parent_of = |row: laravel::db::Row| row.try_get::<Option<u64>>("parent_issue_id").expect("parent");
            assert_eq!(parent_of(w.issue_row(high.id).await), Some(low.id), "round {round}");
            assert_eq!(parent_of(w.issue_row(low2.id).await), Some(high2.id), "round {round}");
            assert_eq!(parent_of(w.issue_row(a.id).await), Some(b.id), "round {round}");
            assert_eq!(parent_of(w.issue_row(b.id).await), Some(a.id), "round {round}");
            assert_eq!(relation_count(w, low, high, "blocks").await, 1, "round {round}");
            assert_eq!(relation_count(w, low2, high2, "blocks").await, 1, "round {round}");
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Review 2.7 #7-#9: what `save_edit` decides on the locked row
// ---------------------------------------------------------------------------------------------

/// `issues-transition` to "In Progress" against `issues-update state="In Review"` (both started
/// types) on one Backlog issue: two `status_changed` rows that chain (the second starts where the
/// first ended), and `started_at` set. Twenty issues.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn transition_and_update_to_started_chain_their_history() {
    real_test("transition_vs_update", 20, async |w| {
        let backlog = w.state("Backlog").id;
        for round in 0..20_u64 {
            let issue = w.issue(1 + round);
            let answers = w
                .all_at_once(vec![
                    (
                        &w.ada,
                        "issues-transition",
                        json!({ "identifier": identifier(issue), "to": "In Progress" }),
                    ),
                    (
                        &w.ben,
                        "issues-update",
                        json!({ "identifier": identifier(issue), "state": "In Review", "skip_plan": true }),
                    ),
                ])
                .await;
            assert_no_failure(&answers, "transition ‖ update");
            let moves: Vec<Value> = w
                .activities(issue.id)
                .await
                .into_iter()
                .filter(|(kind, _)| kind == "status_changed")
                .map(|(_, payload)| payload)
                .collect();
            assert_eq!(moves.len(), 2, "round {round}: {moves:#?}");
            assert_eq!(moves[0]["from"]["id"], json!(backlog), "round {round}: {moves:#?}");
            assert_eq!(
                moves[1]["from"]["id"], moves[0]["to"]["id"],
                "round {round}: the history does not chain: {moves:#?}"
            );
            let row = w.issue_row(issue.id).await;
            assert_eq!(
                row.try_get::<u64>("workflow_state_id").expect("state"),
                moves[1]["to"]["id"].as_u64().expect("an id"),
                "round {round}"
            );
            assert!(
                row.try_get::<Option<laravel::time::Timestamp>>("started_at")
                    .expect("started_at")
                    .is_some()
            );
        }
    });
}

/// Two `issues-update` with different label sets on one issue: the final set is exactly one call's
/// set, and replaying the `label_added`/`label_removed` rows from an empty set gives it (each row was
/// computed from the state the other call left). Twenty issues.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn two_label_updates_leave_one_calls_set() {
    real_test("labels_update", 20, async |w| {
        let id_of = |name: &str| {
            w.labels
                .iter()
                .find(|label| label.name == name)
                .expect("a seeded label")
                .id
        };
        let first: BTreeSet<u64> = [id_of("alpha"), id_of("beta")].into();
        let second: BTreeSet<u64> = [id_of("gamma"), id_of("delta")].into();
        for round in 0..20_u64 {
            let issue = w.issue(1 + round);
            let answers = w
                .all_at_once(vec![
                    (
                        &w.ada,
                        "issues-update",
                        json!({ "identifier": identifier(issue), "labels": ["alpha", "beta"], "skip_plan": true }),
                    ),
                    (
                        &w.ben,
                        "issues-update",
                        json!({ "identifier": identifier(issue), "labels": ["gamma", "delta"], "skip_plan": true }),
                    ),
                ])
                .await;
            assert_no_failure(&answers, "two label updates");
            let stored: BTreeSet<u64> = db::query!("SELECT label_id FROM issue_labels WHERE issue_id = {issue.id}")
                .select()
                .await
                .expect("labels")
                .into_iter()
                .map(|row| row.try_get("label_id").expect("label_id"))
                .collect();
            assert!(
                stored == first || stored == second,
                "round {round}: a mix of both calls: {stored:?}"
            );
            let mut replayed = BTreeSet::new();
            for (kind, payload) in w.activities(issue.id).await {
                let id = payload["label_id"].as_u64();
                match (kind.as_str(), id) {
                    ("label_added", Some(id)) => assert!(replayed.insert(id), "round {round}: {id} added twice"),
                    ("label_removed", Some(id)) => {
                        assert!(replayed.remove(&id), "round {round}: {id} removed while absent")
                    }
                    _ => {}
                }
            }
            assert_eq!(
                replayed, stored,
                "round {round}: the history does not lead to the stored labels"
            );
        }
    });
}

/// `issues-update project_slug=p2` against `issues-update milestone=M1` (a milestone of p1) on an
/// issue in p1: whatever the order, the stored milestone belongs to the stored project (or is
/// none). Twenty issues.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn project_and_milestone_updates_keep_the_milestone_rule() {
    real_test("project_vs_milestone", 20, async |w| {
        let p1 = create!(Project::factory() {
            workspace: &w.workspace,
            name: "P1",
            slug: "p1",
            creator_user_id: w.ada.user.id,
        })
        .await
        .expect("p1");
        create!(Project::factory() {
            workspace: &w.workspace,
            name: "P2",
            slug: "p2",
            creator_user_id: w.ada.user.id,
        })
        .await
        .expect("p2");
        create!(ProjectMilestone::factory() { project: &p1, name: "M1", sort_order: 0_u32 })
            .await
            .expect("M1");
        for round in 0..20_u64 {
            let issue = w.issue(1 + round);
            w.tool(
                &w.ada,
                "issues-update",
                json!({ "identifier": identifier(issue), "project_slug": "p1", "skip_plan": true }),
            )
            .await
            .done();
            let answers = w
                .all_at_once(vec![
                    (
                        &w.ada,
                        "issues-update",
                        json!({ "identifier": identifier(issue), "project_slug": "p2", "skip_plan": true }),
                    ),
                    (
                        &w.ben,
                        "issues-update",
                        json!({ "identifier": identifier(issue), "milestone": "M1", "skip_plan": true }),
                    ),
                ])
                .await;
            assert_no_failure(&answers, "project ‖ milestone");
            let stray = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM issues i JOIN project_milestones m ON m.id = i.project_milestone_id \
                     WHERE i.id = {} AND NOT (i.project_id <=> m.project_id)",
                    issue.id
                )))
                .await;
            assert_eq!(
                stray, 0,
                "round {round}: the issue keeps a milestone of a project it does not have"
            );
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Review 2.8 I2: `issues-start` decides again on the locked row
// ---------------------------------------------------------------------------------------------

/// Two users start one Backlog issue at once: exactly one `changed: true`, the assignee is that
/// caller, one `status_changed` and one `assigned` row. Twenty issues.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn two_starts_from_two_users_give_one_change() {
    real_test("two_starts", 20, async |w| {
        for round in 0..20_u64 {
            let issue = w.issue(1 + round);
            let answers = w
                .all_at_once(vec![
                    (&w.ada, "issues-start", json!({ "identifier": identifier(issue) })),
                    (&w.ben, "issues-start", json!({ "identifier": identifier(issue) })),
                ])
                .await;
            assert_no_failure(&answers, "two starts");
            let changed: Vec<usize> = answers
                .iter()
                .enumerate()
                .filter(|(_, answer)| answer.done()["changed"] == true)
                .map(|(n, _)| n)
                .collect();
            assert_eq!(changed.len(), 1, "round {round}: {answers:#?}");
            let winner = if changed[0] == 0 { &w.ada } else { &w.ben };
            let row = w.issue_row(issue.id).await;
            assert_eq!(
                row.try_get::<Option<u64>>("assignee_user_id").expect("assignee"),
                Some(winner.user.id)
            );
            let kinds: Vec<String> = w.activities(issue.id).await.into_iter().map(|(kind, _)| kind).collect();
            assert_eq!(
                kinds.iter().filter(|kind| *kind == "status_changed").count(),
                1,
                "round {round}: {kinds:?}"
            );
            assert_eq!(
                kinds.iter().filter(|kind| *kind == "assigned").count(),
                1,
                "round {round}: {kinds:?}"
            );
        }
    });
}

/// A start against an archive of one Backlog issue, twenty times at once: nothing fails, and a
/// refused start left the issue as it was. Then the order the free race cannot force: the archive
/// commits while the start waits for the issue's lock (the test holds it, archives through
/// `write::write_archived`, the function `issues-archive` calls, and commits): the start must be
/// refused and must not move the archived issue.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_start_never_starts_an_archived_issue() {
    real_test("start_vs_archive", 52, async |w| {
        let backlog = w.state("Backlog").id;
        let mut refused = 0;
        for round in 0..20_u64 {
            let issue = w.issue(1 + round);
            let answers = w
                .all_at_once(vec![
                    (&w.ada, "issues-start", json!({ "identifier": identifier(issue) })),
                    (&w.ben, "issues-archive", json!({ "identifier": identifier(issue) })),
                ])
                .await;
            assert_no_failure(&answers, "start ‖ archive");
            let row = w.issue_row(issue.id).await;
            if let Answer::Refused(text) = &answers[0] {
                assert!(text.contains("is archived"), "round {round}: {text}");
                refused += 1;
                assert_eq!(
                    row.try_get::<u64>("workflow_state_id").expect("state"),
                    backlog,
                    "round {round}"
                );
                // The archive leaves its trail (ruling D138), and the refused start none.
                let kinds: Vec<String> = w.activities(issue.id).await.into_iter().map(|(kind, _)| kind).collect();
                assert_eq!(kinds, ["archived"], "round {round}");
            }
        }
        eprintln!("[real_server] free race: {refused} of 20 starts came after the archive");

        // The forced order.
        let door = w.door(&w.ada.user).await;
        for round in 0..3_u64 {
            let issue = w.issue(50 + round);
            let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
            let side = db::transaction(async |_| {
                let locked = door.lock(issue).await?;
                let _ = locked_tx.send(());
                // Long enough for the start to have read the issue (not archived) and to be waiting.
                laravel::task::sleep(Duration::from_millis(800)).await;
                write::write_archived(&door, &locked, Some(laravel::now().timestamp())).await?;
                Ok(Instant::now())
            });
            let start = async {
                locked_rx.await.expect("the side transaction locked the issue");
                let answer = w
                    .tool(&w.ben, "issues-start", json!({ "identifier": identifier(issue) }))
                    .await;
                (answer, Instant::now())
            };
            let (committed, (answer, answered)) = tokio::join!(Box::pin(side), start);
            let committed = committed.expect("the side transaction");
            assert!(
                answered >= committed,
                "round {round}: the start did not wait for the lock"
            );
            match &answer {
                Answer::Refused(text) => assert!(text.contains("is archived"), "round {round}: {text}"),
                other => panic!("round {round}: a start that waited for an archive answered {other:?}"),
            }
            let row = w.issue_row(issue.id).await;
            assert_eq!(
                row.try_get::<u64>("workflow_state_id").expect("state"),
                backlog,
                "round {round}"
            );
            assert!(w.activities(issue.id).await.is_empty(), "round {round}");
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Brief case 4 and review 2.8 M1: `labels-ensure` (team lock, savepoint fallback)
// ---------------------------------------------------------------------------------------------

async fn label_rows(w: &World, team_id: u64, name: &str) -> i64 {
    // The column's collation decides "the same name", as the unique key does.
    w.count(sql(format!(
        "SELECT COUNT(*) FROM labels WHERE team_id = {team_id} AND name = '{name}'"
    )))
    .await
}

/// Twenty `labels-ensure` of one new name written in different cases, at once: one label, one call
/// created it, nineteen found it, none failed. Three names.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn labels_ensure_of_one_name_in_any_case_makes_one_label() {
    real_test("labels_one_name", 0, async |w| {
        for name in ["urgent", "needs review", "árbol"] {
            let spellings = [
                name.to_owned(),
                name.to_uppercase(),
                format!(" {name} "),
                name.chars()
                    .enumerate()
                    .map(|(n, c)| {
                        if n % 2 == 0 {
                            c.to_uppercase().next().unwrap()
                        } else {
                            c
                        }
                    })
                    .collect(),
            ];
            let calls = (0..20)
                .map(|n| {
                    (
                        either(w, n),
                        "labels-ensure",
                        json!({ "team_key": "ENG", "labels": [spellings[n % 4]] }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "labels-ensure");
            let created = answers
                .iter()
                .filter(|answer| !answer.done()["created"].as_array().expect("created").is_empty())
                .count();
            assert_eq!(created, 1, "{name}: {answers:#?}");
            assert_eq!(label_rows(w, w.team.id, name).await, 1, "{name}");
        }
    });
}

/// Review 2.8 M1 (a): eight calls at once, each ensuring the same three names in a different order:
/// every call succeeds, every name is created by exactly one call, one row per name.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn labels_ensure_of_several_names_in_different_orders() {
    real_test("labels_several", 0, async |w| {
        for round in 0..5 {
            let names: Vec<String> = ["one", "two", "three"]
                .iter()
                .map(|name| format!("{name}-{round}"))
                .collect();
            let calls = (0..8)
                .map(|n| {
                    let mut order = names.clone();
                    order.rotate_left(n % 3);
                    if n % 2 == 1 {
                        order.reverse();
                    }
                    (
                        either(w, n),
                        "labels-ensure",
                        json!({ "team_key": "ENG", "labels": order }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            assert_no_failure(&answers, "labels-ensure, several names");
            let mut created: Vec<String> = answers
                .iter()
                .flat_map(|answer| answer.done()["created"].as_array().expect("created").clone())
                .map(|name| name.as_str().expect("a name").to_owned())
                .collect();
            created.sort();
            let mut expected = names.clone();
            expected.sort();
            assert_eq!(created, expected, "round {round}: each name created exactly once");
            for name in &names {
                assert_eq!(label_rows(w, w.team.id, name).await, 1, "round {round}: {name}");
            }
        }
    });
}

/// Review 2.8 M1 (b): ten `labels-ensure` and ten web quick-creates (`POST /teams/ENG/labels`) of
/// one name at once: no tool call fails, every web call is a `201`, one row. Since the close-out both
/// writers lock the team row first, so they take turns and neither reaches its unique-key fallback
/// here; `label_renames_against_creates_of_one_name_never_fail` races the writer that does not lock
/// the team.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn labels_ensure_alongside_web_quick_creates() {
    real_test("labels_with_web", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut web_statuses = BTreeMap::new();
        for round in 0..5 {
            let name = format!("shared-{round}");
            let tool_calls: Vec<_> = (0..10)
                .map(|n| {
                    w.tool(
                        either(w, n),
                        "labels-ensure",
                        json!({ "team_key": "ENG", "labels": [name] }),
                    )
                })
                .collect();
            let web_calls: Vec<_> = (0..10)
                .map(|_| w.web_post(&web, "/teams/ENG/labels", json!({ "name": name })))
                .collect();
            let (answers, web_answers) = tokio::join!(
                stream::iter(tool_calls).buffered(10).collect::<Vec<_>>(),
                stream::iter(web_calls).buffered(10).collect::<Vec<_>>(),
            );
            assert_no_failure(&answers, "labels-ensure beside web creates");
            for (status, _) in &web_answers {
                *web_statuses.entry(*status).or_insert(0) += 1;
            }
            assert_eq!(label_rows(w, w.team.id, &name).await, 1, "round {round}");
        }
        eprintln!("[real_server] web quick-create statuses: {web_statuses:?}");
        assert_eq!(
            web_statuses.keys().copied().collect::<Vec<_>>(),
            [201],
            "every web create answered the label"
        );
    });
}

/// Close-out fix wave (task review I2): a label rename (`PATCH /labels/{id}`) takes no explicit team
/// lock. Three renames onto one new name race five web quick-creates and five `labels-ensure` of it,
/// twenty rounds, the creates staggered so the renames win some rounds: no create fails, every
/// rename answers success or "The name has already been taken.", one row holds the name. (The
/// rename's foreign-key check locks the team row too: see the forced-order test below.)
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn label_renames_against_creates_of_one_name_never_fail() {
    real_test("labels_rename_race", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut rename_statuses = BTreeMap::new();
        for round in 0..20 {
            let name = format!("raced-{round}");
            let mut olds = Vec::new();
            for n in 0..3 {
                let old = format!("old-{round}-{n}");
                olds.push(
                    create!(Label::factory() { team: &w.team, name: old.as_str(), color: "#64748b" })
                        .await
                        .expect("a label to rename"),
                );
            }
            let paths: Vec<String> = olds.iter().map(|old| format!("/labels/{}", old.id)).collect();
            let renames: Vec<_> = paths
                .iter()
                .map(|path| w.web_patch(&web, path, json!({ "name": name })))
                .collect();
            // Staggered by a few milliseconds per round, so the renames sometimes land inside a
            // create's window between its read and its insert.
            let lag = Duration::from_millis((round % 5) as u64 * 2);
            let (name, web) = (name.as_str(), &web);
            let creates: Vec<_> = (0..5)
                .map(|_| async move {
                    laravel::task::sleep(lag).await;
                    w.web_post(web, "/teams/ENG/labels", json!({ "name": name })).await
                })
                .collect();
            let ensures: Vec<_> = (0..5)
                .map(|n| async move {
                    laravel::task::sleep(lag).await;
                    w.tool(
                        either(w, n),
                        "labels-ensure",
                        json!({ "team_key": "ENG", "labels": [name] }),
                    )
                    .await
                })
                .collect();
            let (renamed, created, ensured) = tokio::join!(
                stream::iter(renames).buffered(3).collect::<Vec<_>>(),
                stream::iter(creates).buffered(5).collect::<Vec<_>>(),
                stream::iter(ensures).buffered(5).collect::<Vec<_>>(),
            );
            assert_no_failure(&ensured, "labels-ensure beside renames");
            for (status, body) in &created {
                assert_eq!(*status, 201, "round {round}: create {body}");
            }
            for (status, body) in &renamed {
                assert!(
                    (200..400).contains(status)
                        || (*status == 422 && body.contains("The name has already been taken.")),
                    "round {round}: rename {status} {body}"
                );
                *rename_statuses.entry(*status).or_insert(0) += 1;
            }
            assert_eq!(label_rows(w, w.team.id, name).await, 1, "round {round}");
        }
        eprintln!("[real_server] rename statuses: {rename_statuses:?}");
    });
}

/// Close-out (2.9 finding): twenty web quick-creates (`POST /teams/{key}/labels`) of one new name,
/// from two users at once: every caller gets the one label back as a success (`201` with its id),
/// none a `500`, and the team has one row. Three names, the second and third in mixed case.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn web_quick_creates_of_one_name_all_answer_the_one_label() {
    real_test("labels_web_race", 0, async |w| {
        let sessions = [w.web_session(&w.ada.user).await, w.web_session(&w.ben.user).await];
        for (round, name) in ["quick", "Quick-Two", "QUICK-THREE"].into_iter().enumerate() {
            let calls: Vec<_> = (0..20)
                .map(|n| {
                    let spelling = if n % 3 == 0 {
                        name.to_lowercase()
                    } else {
                        name.to_owned()
                    };
                    w.web_post(&sessions[n % 2], "/teams/ENG/labels", json!({ "name": spelling }))
                })
                .collect();
            let answers = stream::iter(calls).buffered(20).collect::<Vec<_>>().await;
            let ids: BTreeSet<u64> = answers
                .iter()
                .map(|(status, body)| {
                    assert_eq!(*status, 201, "round {round}: {body}");
                    serde_json::from_str::<Value>(body).expect("a JSON label")["id"]
                        .as_u64()
                        .expect("an id")
                })
                .collect();
            assert_eq!(ids.len(), 1, "round {round}: every caller got the same label");
            assert_eq!(label_rows(w, w.team.id, name).await, 1, "round {round}");
        }
    });
}

/// Close-out (Phase 1 review B-M3): ten `POST /workspace/invitations` of one new address at once.
/// Each locks the empty `(workspace, email)` range and then inserts, so two of them can deadlock;
/// the loser is retried and re-issues the winner's invitation, as a sequential second invite does.
/// No `500`, one invitation row. Three addresses.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn concurrent_invites_of_one_address_never_fail() {
    real_test("invites_race", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        for round in 0..3 {
            let email = format!("guest-{round}@example.test");
            let calls: Vec<_> = (0..10)
                .map(|_| {
                    w.web_post(
                        &web,
                        "/workspace/invitations",
                        json!({ "email": email, "role": "member" }),
                    )
                })
                .collect();
            let answers = stream::iter(calls).buffered(10).collect::<Vec<_>>().await;
            for (status, body) in &answers {
                assert!(*status < 400, "round {round}: {status} {body}");
            }
            let rows = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM workspace_invitations WHERE email = '{email}'"
                )))
                .await;
            assert_eq!(rows, 1, "round {round}");
        }
    });
}

/// Close-out (Phase 1 review B-M3): two users adopt, then connect, one GitHub id at the same time.
/// Both lock the empty range of rows holding the id and then write, so they can deadlock; the
/// loser is retried, finds the winner's row and is refused (`false`, "already linked"), never an
/// error. Twenty rounds of each, called directly on the real database (GitHub cannot be faked in
/// the served binary).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn concurrent_github_links_of_one_id_refuse_the_loser() {
    use app::actions::github_link::{self, Link};

    let link_of = |kind: &str, round: usize| Link {
        id: format!("{kind}-{round}"),
        login: Some(format!("{kind}{round}")),
        avatar: None,
    };
    real_test("github_link_race", 0, async |_w| {
        for round in 0..20 {
            let first = User::factory().create().await.expect("a user");
            let second = User::factory().create().await.expect("a user");
            let link = link_of("adopt", round);
            let (one, two) = tokio::join!(
                Box::pin(github_link::adopt(first.id, &link)),
                Box::pin(github_link::adopt(second.id, &link)),
            );
            let mut outcomes = vec![
                one.unwrap_or_else(|error| panic!("adopt round {round}: {error:#}")),
                two.unwrap_or_else(|error| panic!("adopt round {round}: {error:#}")),
            ];
            outcomes.sort();
            assert_eq!(outcomes, [false, true], "adopt round {round}: one holder");

            let link = link_of("connect", round);
            let (one, two) = tokio::join!(
                Box::pin(github_link::connect(first.id, &link)),
                Box::pin(github_link::connect(second.id, &link)),
            );
            let mut outcomes = vec![
                one.unwrap_or_else(|error| panic!("connect round {round}: {error:#}")),
                two.unwrap_or_else(|error| panic!("connect round {round}: {error:#}")),
            ];
            outcomes.sort();
            assert_eq!(outcomes, [false, true], "connect round {round}: one holder");
        }
    });
}

/// Close-out fix wave (task review I2), the order forced: a rename onto X is written and not yet
/// committed (the test holds it in a transaction) when a create of X starts. The create does not
/// get between the rename and its commit: it waits on a row lock (observed; consistent with InnoDB's
/// foreign-key check, since renaming changes the unique index `(team_id, name)`, which holds the
/// foreign key column, and the rename keeps a shared lock on the team row until it commits, which
/// the create's team lock waits for), then reads the renamed label and answers it. So no writer of
/// today reaches the unique-key fallback of the quick-create or of `labels-ensure`. Once for the web
/// quick-create (`201` with the renamed label's id), once for `labels-ensure` (reported existing).
///
/// Task 3.11 (review 2.11 N2): the outcome alone cannot tell the wait from the fallback (an insert
/// refused by the unique key, then read back, answers the same). So each round also asserts, on the
/// server's counters, that the call waited on a row lock (`Innodb_row_lock_waits`) and that no
/// duplicate-key error was raised (`performance_schema`, error 1062): the fallback raises one. Seen
/// red with the quick-create's team lock removed (the insert then meets the rename's uncommitted
/// key, waits, and is refused with 1062). Both counters are whole-server.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_create_waits_for_a_pending_rename_and_answers_the_renamed_label() {
    real_test("labels_rename_forced", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        for (round, via_tool) in [(0, false), (1, true)] {
            let name = format!("forced-{round}");
            let old =
                create!(Label::factory() { team: &w.team, name: format!("before-{round}").as_str(), color: "#64748b" })
                    .await
                    .expect("a label to rename");
            let (renamed_tx, renamed_rx) = tokio::sync::oneshot::channel();
            let (old_id, new_name) = (old.id, name.clone());
            let waits_before = global_status("Innodb_row_lock_waits").await;
            let duplicates_before = errors_raised(DUPLICATE_ENTRY).await;
            let side = db::transaction(async |_| {
                db::query!("UPDATE labels SET name = {new_name} WHERE id = {old_id}")
                    .update()
                    .await?;
                let _ = renamed_tx.send(());
                laravel::task::sleep(Duration::from_millis(1500)).await;
                Ok(Instant::now())
            });
            let call = async {
                renamed_rx.await.expect("the side transaction renamed the label");
                if via_tool {
                    let answer = w
                        .tool(&w.ben, "labels-ensure", json!({ "team_key": "ENG", "labels": [name] }))
                        .await;
                    assert_eq!(answer.done()["existing"], json!([name]), "labels-ensure: {answer:?}");
                } else {
                    let (status, body) = w.web_post(&web, "/teams/ENG/labels", json!({ "name": name })).await;
                    assert_eq!(status, 201, "web create: {body}");
                    let label: Value = serde_json::from_str(&body).expect("a JSON label");
                    assert_eq!(label["id"], json!(old_id), "the renamed label is the answer");
                }
            };
            let (side, answered) = tokio::join!(Box::pin(side), async {
                call.await;
                Instant::now()
            });
            let committed = side.expect("the side transaction");
            assert!(
                answered >= committed,
                "round {round}: the create waited for the rename's commit"
            );
            let waits = global_status("Innodb_row_lock_waits").await - waits_before;
            let duplicates = errors_raised(DUPLICATE_ENTRY).await - duplicates_before;
            eprintln!("[real_server] round {round}: row lock waits {waits}, duplicate-key errors {duplicates}");
            // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
            assert!(
                waits >= 1 && duplicates == 0,
                "round {round}: the create must wait on a lock ({waits} waits) and never reach the \
                 unique-key fallback ({duplicates} duplicate-key errors)"
            );
            assert_eq!(label_rows(w, w.team.id, &name).await, 1, "round {round}");
        }
    });
}

/// Review 2.8 M1 (c): while the team row is locked (the test holds it), a `labels-ensure` waits for
/// it, then succeeds.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn labels_ensure_waits_for_a_held_team_lock() {
    real_test("labels_held_lock", 0, async |w| {
        let door = w.door(&w.ada.user).await;
        let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
        let side = db::transaction(async |_| {
            door.lock(&w.team).await?;
            let _ = locked_tx.send(());
            laravel::task::sleep(Duration::from_millis(1500)).await;
            Ok(Instant::now())
        });
        let call = async {
            locked_rx.await.expect("the side transaction locked the team");
            let answer = w
                .tool(
                    &w.ben,
                    "labels-ensure",
                    json!({ "team_key": "ENG", "labels": ["held"] }),
                )
                .await;
            (answer, Instant::now())
        };
        let (released, (answer, answered)) = tokio::join!(Box::pin(side), call);
        let released = released.expect("the side transaction");
        assert!(answered >= released, "the call did not wait for the team lock");
        assert_eq!(answer.done()["created"], json!(["held"]));
        assert_eq!(label_rows(w, w.team.id, "held").await, 1);
    });
}

// ---------------------------------------------------------------------------------------------
// Review 2.7 U1: what the reads of `plans` and `issue_relations` lock
// ---------------------------------------------------------------------------------------------

/// The InnoDB locks one statement holds, read from `performance_schema.data_locks` while its
/// transaction is still open: `(table, index, lock mode, lock data)`.
async fn locks_held_by(statement: impl AsyncFnOnce() -> laravel::Result<()>) -> Vec<(String, String, String, String)> {
    Box::pin(db::transaction(async |_| {
        let thread = this_thread().await;
        statement().await?;
        let mut rows: Vec<(String, String, String, String)> = locks_of_thread(thread)
            .await
            .into_iter()
            .filter(|lock| lock.kind == "RECORD")
            .map(|lock| {
                (
                    lock.table,
                    lock.index.unwrap_or_default(),
                    lock.mode,
                    lock.data.unwrap_or_default(),
                )
            })
            .collect();
        rows.sort();
        Ok(rows)
    }))
    .await
    .expect("the probe transaction")
}

/// What a plan attach locks, observed on the real function (`plans::attach::attach_issue_plan`)
/// inside an open transaction: the issue's own row, the plan rows it demotes, and nothing else. In
/// particular no other issue row (the review asked whether the door's `IN (SELECT … issues …)`
/// scoping locks issue rows) and no next-key or gap lock on `plans`: those are what made attaches
/// to unrelated issues deadlock (`plan_updates_on_different_issues_never_fail`).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_plan_attach_locks_only_its_issue_and_its_plans() {
    use app::modules::plans::attach::{PlanDraft, attach_issue_plan};

    real_test("attach_probe", 2, async |w| {
        let door = w.door(&w.ada.user).await;
        let (planned, unplanned) = (w.issue(1), w.issue(2));
        for n in 0..2 {
            w.tool(
                &w.ada,
                "issues-update",
                json!({ "identifier": identifier(planned), "plan_content": format!("plan {n}"), "plan_format": "md" }),
            )
            .await
            .done();
        }
        for issue in [planned, unplanned] {
            let locks = locks_held_by(async || {
                let draft = PlanDraft {
                    content: "probe".into(),
                    format: "md".into(),
                    libs: Vec::new(),
                    created_by_user_id: Some(w.ada.user.id),
                };
                attach_issue_plan(&door, issue, draft).await.map(|_| ())
            })
            .await;
            eprintln!("[real_server] attach to {}:", identifier(issue));
            for lock in &locks {
                eprintln!("[real_server]     {lock:?}");
            }
            for (object, index, mode, data) in &locks {
                match object.as_str() {
                    "issues" => assert!(
                        index == "PRIMARY" && mode == "X,REC_NOT_GAP" && *data == issue.id.to_string(),
                        "{}: an issue lock beyond its own row: {locks:?}",
                        identifier(issue)
                    ),
                    "plans" => assert!(
                        mode.ends_with("REC_NOT_GAP"),
                        "{}: a next-key or gap lock on plans: {locks:?}",
                        identifier(issue)
                    ),
                    _ => {}
                }
            }
        }
    });
}

/// Review 2.7 U1, answered once for the statements as task 2.7 wrote them (`FOR UPDATE` reads of
/// an issue's plans and of an edge). Kept as a record: they lock no issue row, but they take
/// next-key locks up to the supremum of `plans` and on neighbouring edges of `issue_relations`,
/// which is why task 2.9 made both reads plain.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn locking_reads_of_plans_and_relations_lock_no_issue_row() {
    use app::modules::plans::models::{ISSUE_PLANABLE, Plan};

    real_test("lock_probe", 5, async |w| {
        let door = w.door(&w.ada.user).await;
        let (planned, unplanned) = (w.issue(1), w.issue(2));
        for n in 0..2 {
            w.tool(
                &w.ada,
                "issues-update",
                json!({ "identifier": identifier(planned), "plan_content": format!("plan {n}"), "plan_format": "md" }),
            )
            .await
            .done();
        }
        let (a, b, c) = (w.issue(3), w.issue(4), w.issue(5));
        w.tool(
            &w.ada,
            "issues-link",
            json!({ "from": identifier(a), "to": identifier(b), "type": "related" }),
        )
        .await
        .done();

        let plans_of = |issue: &Issue| {
            let id = issue.id;
            let door = &door;
            async move || {
                door.query::<Plan>()
                    .filter(Plan::planable_type.eq(ISSUE_PLANABLE) & Plan::planable_id.eq(id))
                    .order_by(Plan::id)
                    .lock_for_update()
                    .get()
                    .await
                    .map(|_| ())
            }
        };
        let edge = |from: &Issue, to: &Issue| {
            let (from, to) = (from.id, to.id);
            let door = &door;
            async move || {
                let ends = (IssueRelation::source_issue_id.eq(from) & IssueRelation::target_issue_id.eq(to))
                    | (IssueRelation::source_issue_id.eq(to) & IssueRelation::target_issue_id.eq(from));
                door.query::<IssueRelation>()
                    .filter(IssueRelation::kind.eq("related") & ends)
                    .order_by(IssueRelation::id)
                    .lock_for_update()
                    .get()
                    .await
                    .map(|_| ())
            }
        };

        let probes = [
            (
                "plans of an issue with two plans",
                locks_held_by(plans_of(planned)).await,
            ),
            ("plans of an issue with none", locks_held_by(plans_of(unplanned)).await),
            ("an edge that exists", locks_held_by(edge(a, b)).await),
            ("an edge that does not", locks_held_by(edge(a, c)).await),
        ];
        for (what, locks) in &probes {
            eprintln!("[real_server] FOR UPDATE read of {what}:");
            for lock in locks {
                eprintln!("[real_server]     {lock:?}");
            }
            let issue_rows: Vec<_> = locks.iter().filter(|(object, ..)| object == "issues").collect();
            assert!(
                issue_rows.is_empty(),
                "{what}: the read locks issue rows: {issue_rows:?}"
            );
        }
    });
}

// ---------------------------------------------------------------------------------------------
// Review 2.7 U2: a deadlock inside a nested savepoint is still retried
// ---------------------------------------------------------------------------------------------

/// `issues-update ENG-1 assignee=Ben` while the test's own transaction holds Ben's user row and
/// then asks for ENG-1's row. The tool's `UPDATE issues` runs inside `ws.update`'s savepoint and
/// needs a shared lock on Ben's row for the foreign key, so the two wait for each other: MySQL
/// picks the lighter transaction (the tool's; the test's has written many rows) and rolls it back
/// with 1213 from inside the savepoint. The tool must start again and succeed once the test's
/// transaction commits. When MySQL picks the test's transaction instead, the round is repeated.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_deadlock_inside_a_savepoint_is_retried() {
    real_test("savepoint_deadlock", 139, async |w| {
        let heavy: Vec<u64> = (100..140).map(|n| w.issue(n).id).collect();
        for round in 0..5_u64 {
            let issue = w.issue(1 + round);
            let before = w.lock_errors().await;
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
            let ben = w.ben.user.id;
            let side = async {
                let mut transaction = db::begin().await.expect("a transaction");
                // Weight: forty rows written, so MySQL rolls back the tool's transaction, not this one.
                db::query!(
                    transaction,
                    "UPDATE issues SET title = CONCAT(title, '.') WHERE id IN ({...heavy})"
                )
                .update()
                .await
                .expect("the heavy update");
                db::query!(transaction, "UPDATE users SET remember_token = 'p2t9' WHERE id = {ben}")
                    .update()
                    .await
                    .expect("Ben's row");
                let _ = ready_tx.send(());
                // The tool locks ENG-n, then waits for Ben's row inside its savepoint.
                laravel::task::sleep(Duration::from_millis(1000)).await;
                let id = issue.id;
                let survived = db::query!(transaction, "SELECT id FROM issues WHERE id = {id} FOR UPDATE")
                    .select()
                    .await
                    .is_ok();
                // Hold the issue a moment, so the retried attempt has to wait for it.
                laravel::task::sleep(Duration::from_millis(300)).await;
                if survived {
                    transaction.commit().await.expect("the commit");
                } else {
                    let _ = transaction.rollback().await;
                }
                survived
            };
            let call = async {
                ready_rx.await.expect("the side transaction is ready");
                w.tool(
                    &w.ada,
                    "issues-update",
                    json!({ "identifier": identifier(issue), "assignee": w.ben.user.email, "skip_plan": true }),
                )
                .await
            };
            let (side_survived, answer) = tokio::join!(side, call);
            let seen = w.lock_errors().await - before;
            eprintln!(
                "[real_server] round {round}: test transaction survived: {side_survived}, deadlocks {seen:?}, answer {answer:?}"
            );
            assert!(!answer.is_failure(), "round {round}: the tool failed: {answer:?}");
            if side_survived && seen.deadlocks > 0 {
                answer.done();
                let row = w.issue_row(issue.id).await;
                assert_eq!(
                    row.try_get::<Option<u64>>("assignee_user_id").expect("assignee"),
                    Some(ben)
                );
                let status = db::query!("SHOW ENGINE INNODB STATUS")
                    .select_one()
                    .await
                    .expect("status")
                    .expect("a row");
                let text: String = status.try_get("Status").expect("the status text");
                if let Some(section) = text.split("LATEST DETECTED DEADLOCK").nth(1) {
                    let section = section.split("TRANSACTIONS\n------------").next().unwrap_or(section);
                    eprintln!("[real_server] LATEST DETECTED DEADLOCK{section}");
                }
                return;
            }
        }
        panic!("MySQL never chose the tool's transaction as the deadlock victim in 5 rounds");
    });
}

// ---------------------------------------------------------------------------------------------
// Measurement (a): how long a call waits behind a lock that is never released in time
// ---------------------------------------------------------------------------------------------

/// The test holds ENG-1's row lock; `issues-update ENG-1` waits. How long until it answers, and
/// with what? Then the lock is released and the next call on ENG-1 is timed too (does a request the
/// server gave up on keep holding anything?).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_call_behind_a_held_lock_answers_within_a_bound() {
    real_test("held_issue_lock", 1, async |w| {
        let door = w.door(&w.ada.user).await;
        let issue = w.issue(1);
        let (locked_tx, locked_rx) = tokio::sync::oneshot::channel();
        let (answered_tx, answered_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            door.lock(issue).await?;
            let _ = locked_tx.send(());
            let _ = tokio::time::timeout(Duration::from_secs(200), answered_rx).await;
            Ok(())
        });
        let call = async {
            locked_rx.await.expect("the side transaction locked the issue");
            let started = Instant::now();
            let answer = w
                .tool(
                    &w.ada,
                    "issues-update",
                    json!({ "identifier": identifier(issue), "title": "waited", "skip_plan": true }),
                )
                .await;
            let waited = started.elapsed();
            let _ = answered_tx.send(());
            (answer, waited)
        };
        let (held, (answer, waited)) = tokio::join!(Box::pin(side), call);
        held.expect("the side transaction");
        eprintln!(
            "[real_server] blocked call answered after {:.1} s: {answer:?}",
            waited.as_secs_f64()
        );

        let started = Instant::now();
        let next = w
            .tool(
                &w.ada,
                "issues-update",
                json!({ "identifier": identifier(issue), "title": "after", "skip_plan": true }),
            )
            .await;
        eprintln!(
            "[real_server] the next call answered after {:.1} s: {next:?}",
            started.elapsed().as_secs_f64()
        );

        // Whatever the blocked call answered, it committed nothing.
        let kinds: Vec<Value> = w
            .activities(issue.id)
            .await
            .into_iter()
            .map(|(_, payload)| payload)
            .collect();
        assert!(
            !kinds.iter().any(|payload| payload["to"] == "waited"),
            "the abandoned call wrote: {kinds:?}"
        );
        assert!(
            waited < Duration::from_secs(BLOCKED_CALL_BOUND_SECONDS),
            "a blocked call waited {waited:?}"
        );
        assert!(
            matches!(answer, Answer::Rpc(-32603, _)),
            "a blocked call must fail cleanly: {answer:?}"
        );
        next.done();
    });
}

/// See `a_call_behind_a_held_lock_answers_within_a_bound`.
const BLOCKED_CALL_BOUND_SECONDS: u64 = 25;

// ---- Phase 3 task 11 ----

/// A server status counter (`SHOW GLOBAL STATUS`): whole server, like [`World::lock_errors`].
async fn global_status(name: &str) -> u64 {
    let row = db::query!("SHOW GLOBAL STATUS WHERE Variable_name = {name}")
        .select_one()
        .await
        .expect("SHOW GLOBAL STATUS")
        .expect("the status variable");
    row.try_get::<String>("Value")
        .expect("Value")
        .parse()
        .expect("a number")
}

/// MySQL's `ER_DUP_ENTRY`, raised when an insert or update meets the unique key.
const DUPLICATE_ENTRY: u64 = 1062;

/// How many times the server raised error `number`, from `performance_schema` (whole server).
async fn errors_raised(number: u64) -> u64 {
    db::query!(
        "SELECT CAST(SUM_ERROR_RAISED AS UNSIGNED) FROM performance_schema.events_errors_summary_global_by_error
         WHERE ERROR_NUMBER = {number}"
    )
    .scalar::<u64>()
    .await
    .expect("performance_schema is readable")
    .unwrap_or(0)
}

/// Task 3.11, review M11, the order forced: `issues-update ENG-1 milestone=Alpha` reads ENG-1 in
/// project Roadmap (Alpha's) while the test holds the issue's row and has moved it to project Other
/// (not committed yet). The call resolves Alpha against Roadmap, then waits for the issue lock; when
/// it gets it, the locked row is in Other, which has no Alpha. Before: `null` stored, and the answer
/// listed `project_milestone_id` (and the title) as updated. Now: the tool's "not found" text for
/// the project the issue is in, nothing written. That the call did wait for the lock is checked on
/// InnoDB's row lock wait counter.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_milestone_resolved_before_a_concurrent_project_move_is_refused() {
    real_test("milestone_vs_project_move", 1, async |w| {
        let project = |name: &'static str, slug: &'static str| {
            create!(Project::factory() {
                workspace: &w.workspace,
                name: name,
                slug: slug,
                creator_user_id: w.ada.user.id,
            })
        };
        let roadmap = project("Roadmap", "roadmap").await.expect("roadmap");
        let other = project("Other", "other").await.expect("other");
        create!(ProjectMilestone::factory() { project: &roadmap, name: "Alpha", sort_order: 0_u32 })
            .await
            .expect("Alpha");
        let issue = w.issue(1);
        let (issue_id, roadmap_id, other_id) = (issue.id, roadmap.id, other.id);
        db::query!("UPDATE issues SET project_id = {roadmap_id} WHERE id = {issue_id}")
            .update()
            .await
            .expect("ENG-1 in Roadmap");

        let door = w.door(&w.ada.user).await;
        let waits_before = global_status("Innodb_row_lock_waits").await;
        let (moved_tx, moved_rx) = tokio::sync::oneshot::channel();
        let side = db::transaction(async |_| {
            door.lock(issue).await?;
            db::query!("UPDATE issues SET project_id = {other_id} WHERE id = {issue_id}")
                .update()
                .await?;
            let _ = moved_tx.send(());
            laravel::task::sleep(Duration::from_millis(1500)).await;
            Ok(())
        });
        let call = async {
            moved_rx.await.expect("the side transaction moved the issue");
            w.tool(
                &w.ada,
                "issues-update",
                json!({ "identifier": "ENG-1", "milestone": "Alpha", "title": "not saved", "skip_plan": true }),
            )
            .await
        };
        let (side, answer) = tokio::join!(Box::pin(side), call);
        side.expect("the side transaction");
        let waits = global_status("Innodb_row_lock_waits").await - waits_before;

        let row = w.issue_row(issue_id).await;
        let stored: (Option<u64>, Option<u64>) = (
            row.try_get("project_id").expect("project_id"),
            row.try_get("project_milestone_id").expect("project_milestone_id"),
        );
        let title = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM issues WHERE id = {issue_id} AND title = 'not saved'"
            )))
            .await;
        eprintln!("[real_server] milestone_vs_project_move: row lock waits {waits}, answer {answer:?}");
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert!(waits >= 1, "the call did not wait for the issue lock");
        assert!(
            matches!(&answer, Answer::Refused(text) if text.starts_with("Milestone 'Alpha' not found in project 'Other'")),
            "{answer:?}"
        );
        assert_eq!((stored, title), ((Some(other_id), None), 0), "nothing written");
    });
}

// ---------------------------------------------------------------------------------------------
// A5 (D54): a team created without a key at the same time as another of the same name
// ---------------------------------------------------------------------------------------------

/// The keys of the workspace's teams named `name`.
async fn team_keys(w: &World, name: &str) -> BTreeSet<String> {
    let workspace_id = w.workspace.id;
    db::query!("SELECT `key` FROM teams WHERE workspace_id = {workspace_id} AND name = {name}")
        .select()
        .await
        .expect("the team query")
        .into_iter()
        .map(|row| row.try_get::<String>("key").expect("key"))
        .collect()
}

/// The keys `base`, `base2` .. `base{count}`.
fn suffixed_keys(base: &str, count: usize) -> BTreeSet<String> {
    (1..=count)
        .map(|n| if n == 1 { base.to_owned() } else { format!("{base}{n}") })
        .collect()
}

/// Task 3.11, A5 (D54, Phase 1 B-M4): teams created at once with one name and no key all succeed,
/// each with its own key from PHP's sequence (`DES`, `DES2`, ..), never "The key has already been
/// taken." Two web `POST /teams`, two `teams-create`, then five of each at once; every team gets its
/// six states, and InnoDB counts no deadlock. A loser of the race waits on the workspace lock for the
/// winner's commit, then sees the winner's key and takes the next suffix. Red before the lock: the
/// first pair answered 422 "The key has already been taken.".
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn teams_created_at_once_without_a_key_take_the_next_suffix() {
    real_test("team_key_race", 0, async |w| {
        let before = w.lock_errors().await;
        let web = w.web_session(&w.ada.user).await;

        let calls: Vec<_> = (0..2)
            .map(|_| w.web_post(&web, "/teams", json!({ "name": "Design" })))
            .collect();
        let answers = stream::iter(calls).buffered(2).collect::<Vec<_>>().await;
        for (status, body) in &answers {
            assert_eq!(*status, 302, "web create: {body}");
        }
        assert_eq!(team_keys(w, "Design").await, suffixed_keys("DES", 2), "web");

        let calls = (0..2)
            .map(|_| (&w.ada, "teams-create", json!({ "name": "Marketing" })))
            .collect();
        let answers = w.all_at_once(calls).await;
        let keys: BTreeSet<String> = answers
            .iter()
            .map(|answer| answer.done()["key"].as_str().expect("a key").to_owned())
            .collect();
        assert_eq!(keys, suffixed_keys("MAR", 2), "teams-create: {answers:?}");
        assert_eq!(team_keys(w, "Marketing").await, suffixed_keys("MAR", 2), "teams-create");

        let web_calls = (0..5).map(|_| {
            Box::pin(async {
                let (status, body) = w.web_post(&web, "/teams", json!({ "name": "Platform" })).await;
                assert_eq!(status, 302, "web create: {body}");
            }) as std::pin::Pin<Box<dyn Future<Output = ()> + '_>>
        });
        let tool_calls = (0..5).map(|_| {
            Box::pin(async {
                w.tool(&w.ada, "teams-create", json!({ "name": "Platform" }))
                    .await
                    .done();
            }) as std::pin::Pin<Box<dyn Future<Output = ()> + '_>>
        });
        let calls: Vec<_> = web_calls.chain(tool_calls).collect();
        stream::iter(calls).buffered(10).collect::<Vec<_>>().await;
        assert_eq!(
            team_keys(w, "Platform").await,
            suffixed_keys("PLA", 10),
            "web and teams-create"
        );

        let states = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM workflow_states JOIN teams ON teams.id = workflow_states.team_id \
                 WHERE teams.workspace_id = {} AND teams.name IN ('Design', 'Marketing', 'Platform')",
                w.workspace.id
            )))
            .await;
        assert_eq!(states, 14 * 6, "every team got its six states");
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!((w.lock_errors().await - before).deadlocks, 0, "no deadlock");
    });
}

/// Task 3.11, A5 (D54): the guard against the other fix. Ten users create a workspace at once
/// (onboarding: the workspace, the owner and the first team in one transaction, the team key
/// generated from the name). Each new workspace's keys sit at the end of
/// `teams_workspace_id_key_unique`, so a locking probe of a key that does not exist yet takes the
/// gap before the supremum, which all of them share, and their inserts deadlock (measured: see
/// framework-notes, task 3.11: 9 of 10 answered 500). Team creation takes its own workspace's row
/// lock instead (a row this transaction inserted): no failure, no deadlock, ten workspaces, each
/// with its `ACM` team.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn onboardings_at_once_never_fail() {
    real_test("onboarding_race", 0, async |w| {
        let before = w.lock_errors().await;
        let mut sessions = Vec::new();
        for _ in 0..10 {
            let user = User::factory().create().await.expect("a user");
            sessions.push(w.web_session(&user).await);
        }
        let calls: Vec<_> = sessions
            .iter()
            .map(|web| w.web_post(web, "/workspaces", json!({ "name": "Acme" })))
            .collect();
        let answers = stream::iter(calls).buffered(10).collect::<Vec<_>>().await;
        for (status, body) in &answers {
            assert_eq!(*status, 302, "onboarding: {body}");
        }
        let teams = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM teams WHERE `key` = 'ACM' AND workspace_id <> {}",
                w.workspace.id
            )))
            .await;
        assert_eq!(teams, 10, "one ACM team per new workspace");
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!((w.lock_errors().await - before).deadlocks, 0, "no deadlock");
    });
}

/// Task 3.11, the door's `lock_workspace`: held by the test on workspace A, it does not delay a team
/// create in workspace B (no row lock wait on the server's counter; the time is printed, not
/// asserted, so a slow shared runner cannot fail it: review m7), and it holds exactly one record
/// lock (no gap) on `workspaces.PRIMARY`. Outside a transaction it is an error. Seen red with the
/// lock widened to `id >= ?` (B's row, created after A's, was locked too: the create in B waited
/// for the hold, 1 row lock wait). The wait counter is whole-server: another client's wait during
/// the call would fail it on a shared server (exact on CI's own MySQL).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_workspace_lock_holds_one_row_and_never_delays_another_workspace() {
    real_test("workspace_lock", 0, async |w| {
        let door = w.door(&w.ada.user).await;
        assert!(door.lock_workspace().await.is_err(), "outside a transaction");

        let locks = locks_held_by(async || door.lock_workspace().await).await;
        let workspace = w.workspace.id.to_string();
        assert_eq!(
            locks,
            [(
                "workspaces".to_owned(),
                "PRIMARY".to_owned(),
                "X,REC_NOT_GAP".to_owned(),
                workspace
            )],
            "one record lock on A's row"
        );

        let other = create!(Workspace::factory() { owner: &w.ada.user, slug: "other-b" })
            .await
            .expect("workspace B");
        create!(WorkspaceMember::factory() { workspace: &other, user: &w.ada.user, role: "owner" })
            .await
            .expect("ada owns B");
        let (held_tx, held_rx) = tokio::sync::oneshot::channel();
        let side = db::transaction(async |_| {
            door.lock_workspace().await?;
            let _ = held_tx.send(());
            laravel::task::sleep(Duration::from_millis(1500)).await;
            Ok(())
        });
        let call = async {
            held_rx.await.expect("the side transaction locked A");
            let waits_before = global_status("Innodb_row_lock_waits").await;
            let started = Instant::now();
            let answer = w
                .tool(
                    &w.ada,
                    "teams-create",
                    json!({ "name": "Elsewhere", "workspace_slug": "other-b" }),
                )
                .await;
            (
                answer,
                started.elapsed(),
                global_status("Innodb_row_lock_waits").await - waits_before,
            )
        };
        let (held, (answer, took, waits)) = tokio::join!(Box::pin(side), call);
        held.expect("the side transaction");
        eprintln!("[real_server] workspace_lock: B's create took {took:?}, row lock waits {waits}");
        assert_eq!(answer.done()["key"], "ELS", "{answer:?}");
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!(waits, 0, "A's lock delayed B's create ({took:?})");
    });
}
/// Task 3.11 (taken from task 3.12's list at the controller's request): twenty web `POST /projects`
/// with team keys at once, five rounds, half linking `ENG` and half `ENG` and `OPS`. Each new
/// project's team links go through `attach_new`; with `attach`, the `FOR UPDATE` read of the
/// brand-new `project_id` took the supremum gap of `project_teams` and the creates deadlocked. None
/// may fail, each project gets its links, and InnoDB counts no deadlock.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn project_creates_with_teams_never_deadlock() {
    real_test("project_creates", 0, async |w| {
        let ops = create!(Team::factory() { workspace: &w.workspace, key: "OPS", name: "Operations" })
            .await
            .expect("a second team");
        let before = w.lock_errors().await;
        let web = w.web_session(&w.ada.user).await;
        for round in 0..5 {
            let calls: Vec<_> = (0..20)
                .map(|n| {
                    let keys = if n % 2 == 0 {
                        json!(["ENG"])
                    } else {
                        json!(["ENG", "OPS"])
                    };
                    w.web_post(
                        &web,
                        "/projects",
                        json!({ "name": format!("Project {round}-{n}"), "team_keys": keys }),
                    )
                })
                .collect();
            let answers = stream::iter(calls).buffered(20).collect::<Vec<_>>().await;
            for (status, body) in &answers {
                assert_eq!(*status, 302, "round {round}: {body}");
            }
            let links = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_teams JOIN projects ON projects.id = project_teams.project_id \
                     WHERE projects.name LIKE 'Project {round}-%' AND project_teams.team_id IN ({}, {})",
                    w.team.id, ops.id
                )))
                .await;
            assert_eq!(links, 30, "round {round}: ten projects with one team, ten with two");
        }
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!((w.lock_errors().await - before).deadlocks, 0, "no deadlock");
    });
}

/// Task 3.11 fix round 1 (review I1): team creation's workspace lock mixed with the writers that
/// insert rows with a foreign key to `workspaces`. Ten rounds, each at once: four web `POST /teams`, eight
/// `POST /projects` linking `ENG` and eight `issues-create` in `ENG`. While a team creation WAITS for
/// the workspace row's `X` lock, every later foreign-key `S` request on that row queues behind it
/// (InnoDB queues behind waiting locks too), so a project create holding `S` on the workspace and
/// waiting on `ENG`'s row, an issue create holding `ENG`'s row (the counter) and waiting on the
/// workspace, and the queued team creation make a cycle. No answer may fail; the deadlocks InnoDB
/// picks must be absorbed by the retries of every root involved. Prints the deadlocks, the lock wait
/// timeouts and the slowest answer.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn team_creates_mixed_with_project_and_issue_creates_never_fail() {
    real_test("mixed_workspace_writers", 0, async |w| {
        let before = w.lock_errors().await;
        let web = w.web_session(&w.ada.user).await;
        let mut failures: Vec<String> = Vec::new();
        let mut slowest = Duration::ZERO;
        for round in 0..10 {
            type Call<'a> = std::pin::Pin<Box<dyn Future<Output = (Duration, Result<(), String>)> + 'a>>;
            let mut calls: Vec<Call<'_>> = Vec::new();
            for n in 0..4 {
                let web = &web;
                calls.push(Box::pin(async move {
                    let started = Instant::now();
                    let (status, body) = w
                        .web_post(web, "/teams", json!({ "name": format!("Mixed {round} {n}") }))
                        .await;
                    let ok = if status == 302 {
                        Ok(())
                    } else {
                        Err(format!("POST /teams {status}: {body}"))
                    };
                    (started.elapsed(), ok)
                }));
            }
            for n in 0..8 {
                let web = &web;
                calls.push(Box::pin(async move {
                    let started = Instant::now();
                    let (status, body) = w
                        .web_post(
                            web,
                            "/projects",
                            json!({ "name": format!("Mixed project {round}-{n}"), "team_keys": ["ENG"] }),
                        )
                        .await;
                    let ok = if status == 302 {
                        Ok(())
                    } else {
                        Err(format!("POST /projects {status}: {body}"))
                    };
                    (started.elapsed(), ok)
                }));
            }
            for n in 0..8_usize {
                calls.push(Box::pin(async move {
                    let started = Instant::now();
                    let answer = w
                        .tool(
                            either(w, n),
                            "issues-create",
                            json!({
                                "team_key": "ENG",
                                "title": format!("mixed {round}-{n}"),
                                "skip_scrum": true,
                                "skip_plan": true,
                            }),
                        )
                        .await;
                    let ok = match answer {
                        Answer::Done(_) => Ok(()),
                        other => Err(format!("issues-create: {other:?}")),
                    };
                    (started.elapsed(), ok)
                }));
            }
            let count = calls.len();
            for (took, answer) in stream::iter(calls).buffered(count).collect::<Vec<_>>().await {
                slowest = slowest.max(took);
                if let Err(failure) = answer {
                    failures.push(format!("round {round}: {failure}"));
                }
            }
        }
        let seen = w.lock_errors().await - before;
        eprintln!(
            "[real_server] mixed_workspace_writers: deadlocks {}, lock wait timeouts {}, failed answers {}, slowest {slowest:?}",
            seen.deadlocks,
            seen.timeouts,
            failures.len()
        );
        assert!(failures.is_empty(), "{} failed answers: {failures:#?}", failures.len());
    });
}
/// Task 3.11 fix round 1 (review m6): the TYPED-key race. Two creates that type the same key at
/// once: one gets the team, the other PHP's validation answer (web 422 "The key has already been
/// taken.", `teams-create` "Team key '..' already exists in this workspace."), never a 500 and never
/// a team stored under another key. Typed keys never take a suffix (only generated ones do).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn creates_that_type_the_same_key_give_one_team_and_one_refusal() {
    real_test("typed_key_race", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        for round in 0..3 {
            let key = format!("ALP{round}");
            let calls: Vec<_> = (0..2)
                .map(|n| {
                    w.web_post(
                        &web,
                        "/teams",
                        json!({ "name": format!("Alpha {round} {n}"), "key": key }),
                    )
                })
                .collect();
            let mut statuses: Vec<u16> = Vec::new();
            for (status, body) in stream::iter(calls).buffered(2).collect::<Vec<_>>().await {
                if status == 422 {
                    assert!(
                        body.contains("The key has already been taken."),
                        "round {round}: {body}"
                    );
                }
                statuses.push(status);
            }
            statuses.sort_unstable();
            assert_eq!(statuses, [302, 422], "round {round}: web");

            let key = format!("BET{round}");
            let calls = (0..2)
                .map(|n| {
                    (
                        &w.ada,
                        "teams-create",
                        json!({ "name": format!("Beta {round} {n}"), "key": key }),
                    )
                })
                .collect();
            let answers = w.all_at_once(calls).await;
            let done = answers
                .iter()
                .filter(|answer| matches!(answer, Answer::Done(_)))
                .count();
            let refused = refused_with(&answers, &format!("Team key '{key}' already exists in this workspace."));
            assert_eq!((done, refused.len()), (1, 1), "round {round}: {answers:?}");

            for prefix in ["Alpha", "Beta"] {
                let teams = w
                    .count(sql(format!(
                        "SELECT COUNT(*) FROM teams WHERE workspace_id = {} AND name LIKE '{prefix} {round} %'",
                        w.workspace.id
                    )))
                    .await;
                assert_eq!(teams, 1, "round {round}: one {prefix} team, under the typed key");
            }
            let typed = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM teams WHERE workspace_id = {} AND `key` IN ('ALP{round}', 'BET{round}')",
                    w.workspace.id
                )))
                .await;
            assert_eq!(typed, 2, "round {round}: the winners kept the typed keys");
        }
    });
}
// ---- end Phase 3 task 11 ----

// ---- Phase 3 task 12 ----
//
// Phase 3's writes against the real server. Each probe prints its answers as a histogram (each run
// of digits folded to one `#`) beside the harness's deadlock, lock-wait-timeout and row-lock-wait
// deltas. Those three counters are whole-server: exact on CI's own MySQL, approximate on a shared
// one; a probe asserts on one only where it says so (only `projects_create_with_teams_never_deadlocks`
// does, deadlocks = 0). The forced orders wait on `performance_schema.data_lock_waits` filtered by
// the holder's thread id, which no other client can satisfy, instead of sleeping.

/// What one request of a mixed batch came back with.
#[derive(Debug)]
enum Outcome {
    Web(u16, String),
    Tool(Answer),
}

impl Outcome {
    /// The histogram's key: the status (and, for a refusal, the start of its text).
    fn label(&self) -> String {
        let short = |text: &str| -> String {
            let mut folded = String::new();
            for c in text.chars().take(70) {
                if !c.is_ascii_digit() {
                    folded.push(c);
                } else if !folded.ends_with('#') {
                    folded.push('#');
                }
            }
            folded
        };
        match self {
            Outcome::Web(status, body) if *status >= 400 => format!("web {status} {}", short(body)),
            Outcome::Web(status, _) => format!("web {status}"),
            Outcome::Tool(Answer::Done(_)) => "tool done".to_owned(),
            Outcome::Tool(Answer::Refused(text)) => format!("tool refused: {}", short(text)),
            Outcome::Tool(Answer::Rpc(code, _)) => format!("tool rpc {code}"),
            Outcome::Tool(Answer::Http(status, _)) => format!("tool http {status}"),
        }
    }

    /// A web answer's JSON body.
    fn json(&self) -> Value {
        match self {
            Outcome::Web(_, body) => serde_json::from_str(body).unwrap_or(Value::Null),
            Outcome::Tool(answer) => answer.done().clone(),
        }
    }
}

type Call<'a> = std::pin::Pin<Box<dyn Future<Output = Outcome> + 'a>>;

fn post<'a>(w: &'a World, web: &'a Web, path: String, body: Value) -> Call<'a> {
    Box::pin(async move {
        let (status, body) = w.web_post(web, &path, body).await;
        Outcome::Web(status, body)
    })
}

fn delete<'a>(w: &'a World, web: &'a Web, path: String) -> Call<'a> {
    Box::pin(async move {
        let (status, body) = w.web_delete(web, &path).await;
        Outcome::Web(status, body)
    })
}

fn call<'a>(w: &'a World, member: &'a Member, tool: &'a str, arguments: Value) -> Call<'a> {
    Box::pin(async move { Outcome::Tool(w.tool(member, tool, arguments).await) })
}

/// `calls` at once, answers in the order given.
async fn at_once(calls: Vec<Call<'_>>) -> Vec<Outcome> {
    let count = calls.len();
    stream::iter(calls).buffered(count.max(1)).collect().await
}

fn tally(histogram: &mut BTreeMap<String, usize>, outcomes: &[Outcome]) {
    for outcome in outcomes {
        *histogram.entry(outcome.label()).or_default() += 1;
    }
}

fn print_histogram(name: &str, histogram: &BTreeMap<String, usize>) {
    eprintln!("[real_server] {name}: statuses {histogram:?}");
}

impl World {
    /// A same-origin `DELETE` from `web`'s browser; the status and the body.
    async fn web_delete(&self, web: &Web, path: &str) -> (u16, String) {
        let response = self
            .http
            .delete(format!("{}{path}", self.base))
            .header("accept", "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("cookie", &web.cookie)
            .timeout(Duration::from_secs(240))
            .send()
            .await;
        match response {
            Ok(response) => (response.status().as_u16(), response.text().into_owned()),
            Err(error) => (0, error.to_string()),
        }
    }

    /// A same-origin form `POST` (`application/x-www-form-urlencoded`) from `web`'s browser.
    async fn web_form(&self, web: &Web, path: &str, fields: &[(&str, &str)]) -> (u16, String) {
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .header("accept", "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("cookie", &web.cookie)
            .form(fields.to_vec())
            .timeout(Duration::from_secs(240))
            .send()
            .await;
        match response {
            Ok(response) => (response.status().as_u16(), response.text().into_owned()),
            Err(error) => (0, error.to_string()),
        }
    }

    /// A live project of the workspace named and slugged `slug`, created by Ada.
    async fn project(&self, slug: &str) -> Project {
        create!(Project::factory() {
            workspace: &self.workspace,
            name: slug,
            slug: slug,
            creator_user_id: self.ada.user.id,
        })
        .await
        .expect("a project")
    }

    /// The column `n` of every row, as numbers (`SELECT <column> AS n ..`).
    async fn numbers(&self, sql: AssertSqlSafe<String>) -> Vec<u64> {
        db::default_connection()
            .expect("a connection")
            .query(sql)
            .select()
            .await
            .expect("the numbers")
            .into_iter()
            .map(|row| row.try_get::<u64>("n").expect("a number"))
            .collect()
    }
}

/// The connection's `performance_schema` thread id (inside a transaction: the transaction's).
async fn this_thread() -> u64 {
    db::query!("SELECT PS_CURRENT_THREAD_ID()")
        .scalar::<u64>()
        .await
        .expect("PS_CURRENT_THREAD_ID")
        .expect("a thread id")
}

/// Waits (10 s at most) until some transaction waits for a lock that the connection with thread id
/// `thread` holds (`performance_schema.data_lock_waits`, read on another connection). A thread id
/// names one connection, so other clients of the server cannot make this true: it replaces the
/// sleeps of the older forced-order tests.
async fn wait_for_a_waiter_on(thread: u64) {
    assert!(
        a_waiter_on(thread, Duration::from_secs(10)).await,
        "nobody waited on thread {thread}'s locks within 10 s"
    );
}

/// Whether some transaction waits for a lock the connection `thread` holds within `within` (see
/// [`wait_for_a_waiter_on`]); `false` lets a forced-order probe report a request that never queued
/// (it answered before reaching the lock) instead of panicking with its transaction open.
async fn a_waiter_on(thread: u64, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    loop {
        let outside = db::default_connection().expect("a connection").outside_transaction();
        let waiting = db::query!(
            outside,
            "SELECT COUNT(*) FROM performance_schema.data_lock_waits WHERE BLOCKING_THREAD_ID = {thread}"
        )
        .scalar::<i64>()
        .await
        .expect("performance_schema.data_lock_waits")
        .unwrap_or(0);
        if waiting > 0 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        laravel::task::sleep(Duration::from_millis(20)).await;
    }
}

const STARTS: &str = "2026-01-05";
const ENDS: &str = "2026-01-18";

/// Brief 1 and task 3.6 (D33): twenty web `POST /cycles?team=ENG` and twenty `cycles-create` on one
/// team at once, without a number, three rounds: every call succeeds and the team's numbers are
/// 1..=40, then ..=80, then ..=120, without a gap or a duplicate. `create_cycle` locks the team row as
/// its first statement and reads `max(number)` behind it. Red with `ws.lock(team)` removed: calls
/// that read the same maximum meet the unique key and answer "The number has already been taken.".
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn cycle_creates_without_a_number_take_consecutive_numbers() {
    real_test("cycle_numbers", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        for round in 1..=3_u64 {
            let mut calls = Vec::new();
            for n in 0..20 {
                calls.push(post(
                    w,
                    &web,
                    "/cycles?team=ENG".into(),
                    json!({ "starts_at": STARTS, "ends_at": ENDS }),
                ));
                calls.push(call(
                    w,
                    either(w, n),
                    "cycles-create",
                    json!({ "team_key": "ENG", "starts_at": STARTS, "ends_at": ENDS }),
                ));
            }
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            let failed: Vec<&Outcome> = outcomes
                .iter()
                .filter(|outcome| !matches!(outcome, Outcome::Web(302, _) | Outcome::Tool(Answer::Done(_))))
                .collect();
            assert!(failed.is_empty(), "round {round}: {failed:#?}");
            let numbers = w
                .numbers(sql(format!(
                    "SELECT number AS n FROM cycles WHERE team_id = {} ORDER BY number",
                    w.team.id
                )))
                .await;
            assert_eq!(numbers, (1..=40 * round).collect::<Vec<u64>>(), "round {round}");
        }
        print_histogram("cycle_numbers", &histogram);
    });
}

/// Brief 1: ten creates with the same explicit number at once (five web, five `cycles-create`), three
/// rounds: one cycle, and nine answers "The number has already been taken." (web `422` on `number`,
/// the tool's refusal), never a `500` or `-32603` (PHP: the unique key's `500`, D33). The team lock
/// makes the losers see the winner's row; the unique key is the backstop (`NumberTaken` on its
/// refusal), so this stays green with the lock removed and goes red only with the backstop removed
/// too (the losers' inserts fail with a duplicate key).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn cycle_creates_of_one_number_give_one_cycle_and_refusals() {
    real_test("cycle_number_taken", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        for round in 0..3_u64 {
            let number = 100 + round;
            let mut calls = Vec::new();
            for n in 0..5 {
                calls.push(post(
                    w,
                    &web,
                    "/cycles?team=ENG".into(),
                    json!({ "starts_at": STARTS, "ends_at": ENDS, "number": number }),
                ));
                calls.push(call(
                    w,
                    either(w, n),
                    "cycles-create",
                    json!({ "team_key": "ENG", "starts_at": STARTS, "ends_at": ENDS, "number": number }),
                ));
            }
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            const TAKEN: &str = "The number has already been taken.";
            let won = outcomes
                .iter()
                .filter(|outcome| matches!(outcome, Outcome::Web(302, _) | Outcome::Tool(Answer::Done(_))))
                .count();
            let refused = outcomes
                .iter()
                .filter(|outcome| match outcome {
                    Outcome::Web(422, body) => body.contains(TAKEN),
                    Outcome::Tool(Answer::Refused(text)) => text == TAKEN,
                    _ => false,
                })
                .count();
            assert_eq!((won, refused), (1, 9), "round {round}: {outcomes:#?}");
            let stored = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM cycles WHERE team_id = {} AND number = {number}",
                    w.team.id
                )))
                .await;
            assert_eq!(stored, 1, "round {round}");
        }
        print_histogram("cycle_number_taken", &histogram);
    });
}

/// `(version, is_current)` of a project's plans, by version.
async fn project_plans(project: &Project) -> Vec<(u32, bool)> {
    let planable = PROJECT_PLANABLE;
    db::query!(
        "SELECT version, is_current FROM plans WHERE planable_type = {planable} AND planable_id = {project.id}
         ORDER BY version"
    )
    .select()
    .await
    .expect("plans")
    .into_iter()
    .map(|row| {
        (
            row.try_get("version").expect("version"),
            row.try_get("is_current").expect("is_current"),
        )
    })
    .collect()
}

/// Brief 2: twenty `projects-update` with a plan on one project at once, three projects: one current
/// plan, versions 1..=20. The tool's transaction locks the project first (`lock_project`), so the
/// plain read of the plans in `attach_plan` sees the previous call's commit. Red with a plain read of
/// the project's plans placed before `lock_project` (the precondition broken: the snapshot predates
/// the lock): duplicate versions and several current plans.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn project_plan_updates_on_one_project_leave_one_current_plan() {
    real_test("project_plans_one", 0, async |w| {
        let mut histogram = BTreeMap::new();
        for round in 0..3 {
            let slug = format!("planned-{round}");
            let project = w.project(&slug).await;
            let calls = (0..20)
                .map(|n| {
                    call(
                        w,
                        either(w, n),
                        "projects-update",
                        json!({ "slug": slug, "plan_content": format!("plan {n}"), "plan_format": "md" }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes
                    .iter()
                    .all(|outcome| matches!(outcome, Outcome::Tool(Answer::Done(_)))),
                "round {round}: {outcomes:#?}"
            );
            let plans = project_plans(&project).await;
            let versions: Vec<u32> = plans.iter().map(|(version, _)| *version).collect();
            let current = plans.iter().filter(|(_, current)| *current).count();
            assert_eq!(versions, (1..=20).collect::<Vec<u32>>(), "round {round}: versions");
            assert_eq!(current, 1, "round {round}: current plans");
        }
        print_histogram("project_plans_one", &histogram);
    });
}

/// Brief 2: twenty projects without a plan each get one at once, three rounds: none fails, each has
/// exactly plan version 1, current (the plain plan read of task 2.9 holds for `Planable::Project`).
/// Red with the plan read made `FOR UPDATE` again: next-key locks up to the supremum of the plans
/// index, deadlocks the retries do not always absorb.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn project_plan_updates_on_different_projects_never_fail() {
    real_test("project_plans_many", 0, async |w| {
        let mut histogram = BTreeMap::new();
        for round in 0..3 {
            let mut projects = Vec::new();
            for n in 0..20 {
                projects.push(w.project(&format!("many-{round}-{n}")).await);
            }
            let calls = projects
                .iter()
                .enumerate()
                .map(|(n, project)| {
                    call(
                        w,
                        either(w, n),
                        "projects-update",
                        json!({ "slug": project.slug, "plan_content": "plan", "plan_format": "md" }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes
                    .iter()
                    .all(|outcome| matches!(outcome, Outcome::Tool(Answer::Done(_)))),
                "round {round}: {outcomes:#?}"
            );
            for project in &projects {
                assert_eq!(
                    project_plans(project).await,
                    [(1, true)],
                    "round {round}: {}",
                    project.slug
                );
            }
        }
        print_histogram("project_plans_many", &histogram);
    });
}

/// `times` toggles of `body` by `web`'s user at once: every answer a `200`; how many starred and how
/// many unstarred.
async fn toggles(
    w: &World,
    web: &Web,
    body: Value,
    times: usize,
    histogram: &mut BTreeMap<String, usize>,
) -> (usize, usize) {
    let calls = (0..times)
        .map(|_| post(w, web, "/favourites/toggle".into(), body.clone()))
        .collect();
    let outcomes = at_once(calls).await;
    tally(histogram, &outcomes);
    assert!(
        outcomes.iter().all(|outcome| matches!(outcome, Outcome::Web(200, _))),
        "{outcomes:#?}"
    );
    let on = outcomes
        .iter()
        .filter(|outcome| outcome.json()["starred"] == true)
        .count();
    (on, times - on)
}

/// Brief 3 (D41): one user toggles one page favourite ten, nine and ten times at once. The toggles run
/// one after the other behind the user's membership row lock, so the answers alternate (`starred`
/// true for half, rounded up) and the row count at the end is the parity of the count, never two
/// rows (PHP: no lock, and the unique key has a `NULL` for a page favourite, so two rows). Then ten
/// toggles of one project favourite (a target, which the unique key covers): never a `500`, no row
/// left. Red with the membership lock removed: in round 0 all ten answered `starred: true` and left
/// ten page rows.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn favourite_toggles_of_one_user_never_double_a_row() {
    real_test("favourite_toggles", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        for (round, times) in [10_usize, 9, 10].into_iter().enumerate() {
            let href = format!("/page-{round}");
            let (on, off) = toggles(
                w,
                &web,
                json!({ "kind": "page", "href": href, "label": "Page" }),
                times,
                &mut histogram,
            )
            .await;
            assert_eq!((on, off), (times.div_ceil(2), times / 2), "round {round}");
            let rows = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM user_favourites WHERE user_id = {} AND href = '{href}'",
                    w.ada.user.id
                )))
                .await;
            assert_eq!(rows, i64::try_from(times % 2).expect("0 or 1"), "round {round}");
        }

        let project = w.project("starred").await;
        let (on, off) = toggles(
            w,
            &web,
            json!({
                "kind": "project",
                "target_type": "project",
                "target_id": project.id,
                "href": "/projects/starred",
                "label": "Starred",
            }),
            10,
            &mut histogram,
        )
        .await;
        assert_eq!((on, off), (5, 5), "the project favourite");
        let rows = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM user_favourites WHERE user_id = {} AND target_id = {}",
                w.ada.user.id, project.id
            )))
            .await;
        assert_eq!(rows, 0, "the project favourite");
        print_histogram("favourite_toggles", &histogram);
    });
}

/// The id of Ada's favourite with `href`.
async fn favourite_id(w: &World, href: &str) -> u64 {
    let user = w.ada.user.id;
    db::query!("SELECT id FROM user_favourites WHERE user_id = {user} AND href = {href}")
        .scalar::<u64>()
        .await
        .expect("the favourite query")
        .expect("the favourite")
}

/// Review 3.8 R1 (M8): `DELETE /favourites/{id}` reads the favourite, then waits for the membership
/// lock while a toggle of the same user holds it and removes that favourite. Forced order: the test's
/// transaction takes Ada's membership lock and deletes the row (what the toggle does), the request
/// reads the row (still committed) and queues on the lock (seen in `data_lock_waits`), then the test
/// commits. The request must answer `404 Favourite not found.` (the row read again under the lock),
/// never a door error. Red with the re-read removed: the door refuses the vanished row (`403`).
/// Then ten rounds of a real toggle and a `DELETE` of one favourite at once: either the toggle
/// removed it first (the delete is a `404`, no row) or the delete went first (the toggle stars it
/// again, one row); nothing else. The rounds may all fall one way (a final run had ten "toggle
/// first"): they guard the outcomes, while the forced order above is what proves the re-read.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_favourite_delete_behind_a_removal_answers_not_found() {
    real_test("favourite_delete_race", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let star = |href: &str| json!({ "kind": "page", "href": href, "label": "Race" });
        let (status, body) = w.web_post(&web, "/favourites/toggle", star("/race")).await;
        assert_eq!((status, body.as_str()), (200, r#"{"starred":true}"#));
        let id = favourite_id(w, "/race").await;

        let door = w.door(&w.ada.user).await;
        let membership = door
            .query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.eq(w.ada.user.id))
            .first()
            .await
            .expect("the membership query")
            .expect("Ada's membership");
        let favourite = door
            .query::<UserFavourite>()
            .filter(UserFavourite::id.eq(id))
            .first()
            .await
            .expect("the favourite query")
            .expect("the favourite");
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let side = db::transaction(async |_| {
            door.lock(&membership).await?;
            let thread = this_thread().await;
            door.force_delete(&favourite).await?;
            let _ = ready_tx.send(());
            wait_for_a_waiter_on(thread).await;
            Ok(())
        });
        let request = async {
            ready_rx.await.expect("the side transaction removed the favourite");
            w.web_delete(&web, &format!("/favourites/{id}")).await
        };
        let (side, (status, body)) = tokio::join!(Box::pin(side), request);
        side.expect("the side transaction");
        eprintln!("[real_server] favourite_delete_race: forced order answered {status} {body}");
        assert_eq!(status, 404, "{body}");
        assert!(body.contains("Favourite not found."), "{body}");

        let mut orders: BTreeMap<&str, usize> = BTreeMap::new();
        let mut histogram = BTreeMap::new();
        for round in 0..10 {
            let href = format!("/mixed-{round}");
            let (status, _) = w.web_post(&web, "/favourites/toggle", star(&href)).await;
            assert_eq!(status, 200);
            let id = favourite_id(w, &href).await;
            // Sent in either order (the delete has one more read before the lock than the toggle).
            let mut outcomes = if round % 2 == 0 {
                at_once(vec![
                    post(w, &web, "/favourites/toggle".into(), star(&href)),
                    delete(w, &web, format!("/favourites/{id}")),
                ])
                .await
            } else {
                at_once(vec![
                    delete(w, &web, format!("/favourites/{id}")),
                    post(w, &web, "/favourites/toggle".into(), star(&href)),
                ])
                .await
            };
            if round % 2 == 1 {
                outcomes.swap(0, 1);
            }
            tally(&mut histogram, &outcomes);
            let rows = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM user_favourites WHERE user_id = {} AND href = '{href}'",
                    w.ada.user.id
                )))
                .await;
            let order = match (&outcomes[0], &outcomes[1], rows) {
                (Outcome::Web(200, toggle), Outcome::Web(404, _), 0) if toggle == r#"{"starred":false}"# => {
                    "toggle first"
                }
                (Outcome::Web(200, toggle), Outcome::Web(302 | 303, _), 1) if toggle == r#"{"starred":true}"# => {
                    "delete first"
                }
                _ => panic!("round {round}: rows {rows}, {outcomes:#?}"),
            };
            *orders.entry(order).or_default() += 1;
        }
        eprintln!("[real_server] favourite_delete_race: orders {orders:?}");
        print_histogram("favourite_delete_race", &histogram);
    });
}

/// Brief 4 (D42): ten `POST /initiatives/{slug}/projects` of one project at once keep one link (each
/// later attach moves it last: `sort_order` ends at 10); ten of ten different projects make ten links
/// with the places 1..=10. Three rounds. The initiative's row lock comes first. PHP: `max` read with
/// no lock, then `syncWithoutDetaching` (duplicate places, and a duplicate-key `500` for one project).
/// Red with the initiative lock removed.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn initiative_attaches_at_once_keep_one_link_and_distinct_places() {
    real_test("initiative_attach", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        for round in 0..3 {
            let one = format!("one-{round}");
            let initiative = create!(Initiative::factory() { workspace_id: w.workspace.id, slug: one.as_str() })
                .await
                .expect("an initiative");
            let solo = w.project(&format!("solo-{round}")).await;
            let calls = (0..10)
                .map(|_| {
                    post(
                        w,
                        &web,
                        format!("/initiatives/{one}/projects"),
                        json!({ "project_id": solo.id }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes.iter().all(|outcome| matches!(outcome, Outcome::Web(302, _))),
                "round {round}: {outcomes:#?}"
            );
            let places = w
                .numbers(sql(format!(
                    "SELECT sort_order AS n FROM initiative_projects WHERE initiative_id = {} ORDER BY sort_order",
                    initiative.id
                )))
                .await;
            assert_eq!(places, [10], "round {round}: one link, moved last ten times");

            let many = format!("many-{round}");
            let initiative = create!(Initiative::factory() { workspace_id: w.workspace.id, slug: many.as_str() })
                .await
                .expect("an initiative");
            let mut projects = Vec::new();
            for n in 0..10 {
                projects.push(w.project(&format!("linked-{round}-{n}")).await);
            }
            let calls = projects
                .iter()
                .map(|project| {
                    post(
                        w,
                        &web,
                        format!("/initiatives/{many}/projects"),
                        json!({ "project_id": project.id }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes.iter().all(|outcome| matches!(outcome, Outcome::Web(302, _))),
                "round {round}: {outcomes:#?}"
            );
            let places = w
                .numbers(sql(format!(
                    "SELECT sort_order AS n FROM initiative_projects WHERE initiative_id = {} ORDER BY sort_order",
                    initiative.id
                )))
                .await;
            assert_eq!(places, (1..=10).collect::<Vec<u64>>(), "round {round}: ten places");
        }
        print_histogram("initiative_attach", &histogram);
    });
}

/// Brief 5: ten `POST /projects/{slug}/members` of one user at once, three projects: all succeed, one
/// row and one `member_added` activity. `add_member` locks the project first, then checks and
/// inserts. PHP's `firstOrCreate` without a lock: the losers meet the unique key (`500`). Red with
/// `lock_project` removed from `add_member`.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn member_adds_of_one_user_make_one_row_and_one_activity() {
    real_test("member_adds", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        for round in 0..3 {
            let slug = format!("crew-{round}");
            let project = w.project(&slug).await;
            let calls = (0..10)
                .map(|_| {
                    post(
                        w,
                        &web,
                        format!("/projects/{slug}/members"),
                        json!({ "user_id": w.ben.user.id, "role": "contributor" }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes.iter().all(|outcome| matches!(outcome, Outcome::Web(302, _))),
                "round {round}: {outcomes:#?}"
            );
            let rows = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_members WHERE project_id = {} AND user_id = {}",
                    project.id, w.ben.user.id
                )))
                .await;
            let added = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_activities WHERE project_id = {} AND kind = 'member_added'",
                    project.id
                )))
                .await;
            assert_eq!((rows, added), (1, 1), "round {round}");
        }
        print_histogram("member_adds", &histogram);
    });
}

/// Final consistency review I2 (Phase 3 close-out): the first label of twenty projects that have
/// none, attached at once, five rounds. `attach_label` holds its own project's row, then
/// `ws.pivot(..).attach` reads `project_labels WHERE project_id = ? FOR UPDATE`: for a project with
/// no links that read locks the gap after the last existing entry, which every label-less project
/// above the highest labelled one shares, and each insert then waits for the others' gap locks: a
/// deadlock, a `500` for the victim. The root runs under `actions::deadlocks::retrying_deadlocks`
/// (five whole-root attempts with a short random pause; re-runnable: nothing leaves the database).
/// Since task 4.1 (D73) the attach reads the links with `Pivot::attach_locked`, plainly under the
/// project's lock, so there is no gap lock left to deadlock on; the retry stays as a backstop. No
/// answer may fail; every project gets its label. Prints the deadlocks InnoDB counted.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn first_label_attaches_on_different_projects_never_fail() {
    real_test("first_labels", 0, async |w| {
        let label = create!(Label::factory() { team: &w.team, name: "probe" })
            .await
            .expect("a label");
        let before = w.lock_errors().await;
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        for round in 0..5 {
            let mut slugs = Vec::new();
            for n in 0..20 {
                let slug = format!("bare-{round}-{n}");
                let project = w.project(&slug).await;
                db::query!(
                    "INSERT INTO project_teams (project_id, team_id, created_at, updated_at) \
                     VALUES ({project.id}, {w.team.id}, NOW(), NOW())"
                )
                .update()
                .await
                .expect("the project on the team");
                slugs.push(slug);
            }
            let calls = slugs
                .iter()
                .map(|slug| {
                    post(
                        w,
                        &web,
                        format!("/projects/{slug}/labels"),
                        json!({ "label_id": label.id }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            failures.extend(
                outcomes
                    .iter()
                    .filter(|outcome| !matches!(outcome, Outcome::Web(302, _)))
                    .map(|outcome| format!("round {round}: {outcome:?}")),
            );
            let links = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_labels JOIN projects ON projects.id = project_labels.project_id \
                     WHERE projects.slug LIKE 'bare-{round}-%' AND project_labels.label_id = {}",
                    label.id
                )))
                .await;
            if failures.is_empty() {
                assert_eq!(links, 20, "round {round}: one link per project");
            }
        }
        print_histogram("first_labels", &histogram);
        // Whole-server counter, printed only: another client of a shared MySQL could add to it.
        eprintln!(
            "[real_server] first_labels: deadlocks {}",
            (w.lock_errors().await - before).deadlocks
        );
        assert!(failures.is_empty(), "{failures:#?}");
    });
}

/// Brief 6: `DELETE /projects/{slug}` while ten `issues-update` calls edit its issues, five rounds.
/// The trash locks the project, then stamps its issues with one `UPDATE` (taking their row locks in
/// one statement); each update locks its issue first. So no cycle: whichever holds an issue first
/// goes first. Every issue ends trashed at the project's instant; an update that ran before the trash
/// is written (its title), one that came after is "Issue ENG-n not found.", nothing else. A "not
/// found" here may come from the lookup (the trash committed first) as well as from the lock, so the
/// rounds may never hit the narrow interleaving; the forced orders below are what prove it.
///
/// Then the order forced, for each caller of the issue edit (`issues-update`, `issues-transition`,
/// web `PATCH /issues/{identifier}`): the test's transaction trashes the project (`trash_project`,
/// uncommitted) and holds the issue rows; the call reads the issue (still live: the trash is not
/// committed) and queues on its row lock (seen in `data_lock_waits`); the test commits. The call
/// answers "not found" too (the tools' "Issue ENG-n not found.", the page's `404 Issue not found.`)
/// and writes nothing. Red before the fix: the lock's `OutsideWorkspace` (`-32603`, a web `403` "The
/// row is not in this workspace."), for 12 and 28 of the 50 racing updates in two runs and for all
/// three forced calls.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_project_trash_against_issue_updates() {
    real_test("trash_vs_updates", 53, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        let (mut written, mut missing) = (0, 0);
        let mut failures: Vec<String> = Vec::new();
        for round in 0..5_u64 {
            let slug = format!("doomed-{round}");
            let project = w.project(&slug).await;
            let issues: Vec<&Issue> = (1..=10).map(|n| w.issue(round * 10 + n)).collect();
            let ids: Vec<u64> = issues.iter().map(|issue| issue.id).collect();
            db::query!("UPDATE issues SET project_id = {project.id} WHERE id IN ({...ids})")
                .update()
                .await
                .expect("the issues in the project");

            let mut calls: Vec<Call<'_>> = issues
                .iter()
                .enumerate()
                .map(|(n, issue)| {
                    call(
                        w,
                        either(w, n),
                        "issues-update",
                        json!({ "identifier": identifier(issue), "title": format!("updated {round}-{n}"), "skip_plan": true }),
                    )
                })
                .collect();
            let at = usize::try_from(round * 2).expect("small");
            calls.insert(at, delete(w, &web, format!("/projects/{slug}")));
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                matches!(outcomes[at], Outcome::Web(302, _)),
                "round {round}: the trash: {:?}",
                outcomes[at]
            );
            let updates = outcomes.iter().enumerate().filter(|(index, _)| *index != at);
            for (n, (_, outcome)) in updates.enumerate() {
                let issue = issues[n];
                let titled = w
                    .count(sql(format!(
                        "SELECT COUNT(*) FROM issues WHERE id = {} AND title = 'updated {round}-{n}'",
                        issue.id
                    )))
                    .await;
                match outcome {
                    Outcome::Tool(Answer::Done(_)) => {
                        assert_eq!(titled, 1, "round {round}: {} answered done", identifier(issue));
                        written += 1;
                    }
                    Outcome::Tool(Answer::Refused(text))
                        if *text == format!("Issue {} not found.", identifier(issue)) =>
                    {
                        assert_eq!(titled, 0, "round {round}: {} not found yet written", identifier(issue));
                        missing += 1;
                    }
                    other => failures.push(format!("round {round}: {}: {other:?}", identifier(issue))),
                }
            }
            let trashed = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM issues WHERE id IN ({}) AND deleted_at = \
                     (SELECT deleted_at FROM projects WHERE id = {})",
                    ids.iter().map(u64::to_string).collect::<Vec<_>>().join(", "),
                    project.id
                )))
                .await;
            assert_eq!(
                trashed, 10,
                "round {round}: every issue trashed at the project's instant"
            );
        }
        eprintln!(
            "[real_server] trash_vs_updates: updates written {written}, not found {missing}, failed {}",
            failures.len()
        );
        print_histogram("trash_vs_updates", &histogram);

        // The order forced, once per caller of the issue edit (`save_edit`).
        let door = w.door(&w.ada.user).await;
        for (number, path) in [(51, "issues-update"), (52, "issues-transition"), (53, "PATCH /issues")] {
            let issue = w.issue(number);
            let typed = identifier(issue);
            let request = match path {
                "issues-update" => call(
                    w,
                    &w.ada,
                    path,
                    json!({ "identifier": typed, "title": "forced", "skip_plan": true }),
                ),
                "issues-transition" => call(w, &w.ada, path, json!({ "identifier": typed, "to": "Done" })),
                _ => Box::pin(async {
                    let (status, body) = w
                        .web_patch(&web, &format!("/issues/{typed}"), json!({ "title": "forced" }))
                        .await;
                    Outcome::Web(status, body)
                }) as Call<'_>,
            };
            let (answer, untouched) =
                behind_an_uncommitted_trash(w, &door, &format!("doomed-forced-{number}"), issue, request).await;
            eprintln!("[real_server] trash_vs_updates: forced order, {path} answered {answer:?}");
            if !not_found(&answer, &format!("Issue {typed} not found."), "Issue not found.") {
                failures.push(format!("forced, {path}: {answer:?}"));
            }
            assert!(untouched, "forced, {path}: something was written");
        }
        assert!(failures.is_empty(), "{} failed: {failures:#?}", failures.len());
    });
}

/// What an issue write could leave behind, as one JSON text: the columns the writes change and how
/// many comments, resources, relations, activity rows and label links the issue has.
async fn issue_trace(id: u64) -> String {
    db::query!(
        "SELECT CAST(JSON_ARRAY(title, workflow_state_id, assignee_user_id, parent_issue_id, archived_at,
                git_branch_name, started_at,
                (SELECT COUNT(*) FROM comments WHERE issue_id = {id}),
                (SELECT COUNT(*) FROM issue_resources WHERE issue_id = {id}),
                (SELECT COUNT(*) FROM issue_relations WHERE source_issue_id = {id} OR target_issue_id = {id}),
                (SELECT COUNT(*) FROM issue_activities WHERE issue_id = {id}),
                (SELECT COUNT(*) FROM issue_labels WHERE issue_id = {id})) AS CHAR)
         FROM issues WHERE id = {id}"
    )
    .scalar::<String>()
    .await
    .expect("the trace query")
    .expect("the issue")
}

/// A forced order for one write about `issue`: a new project `slug` takes the issue, the test's own
/// transaction trashes the project (`trash_project`, not committed) and so holds the issue's row,
/// `request` reads the issue (still live) and queues on that row (seen in `data_lock_waits`), and
/// the test commits. Returns the answer, and whether the request did queue on the lock and the issue
/// was left exactly as it was, trashed at the project's instant (nothing written, no second trash).
async fn behind_an_uncommitted_trash(
    w: &World,
    door: &CurrentWorkspace,
    slug: &str,
    issue: &Issue,
    request: Call<'_>,
) -> (Outcome, bool) {
    let project = w.project(slug).await;
    db::query!("UPDATE issues SET project_id = {project.id} WHERE id = {issue.id}")
        .update()
        .await
        .expect("the issue in the project");
    let before = issue_trace(issue.id).await;
    let (answer, waited) = behind_a_held_trash(door, &project, request).await;
    let trashed_with_it = w
        .count(sql(format!(
            "SELECT COUNT(*) FROM issues WHERE id = {} AND deleted_at = (SELECT deleted_at FROM projects WHERE id = {})",
            issue.id, project.id
        )))
        .await;
    if !waited {
        eprintln!("[real_server] the request never queued on the trash's locks: {answer:?}");
    }
    let untouched = issue_trace(issue.id).await == before && trashed_with_it == 1;
    (answer, waited && untouched)
}

/// `request` sent while the test's own transaction runs `trash_project` on `project` (not committed);
/// the test commits once the request queues on one of its locks, or after 5 s if it never does.
/// Returns the answer and whether it queued.
async fn behind_a_held_trash(door: &CurrentWorkspace, project: &Project, request: Call<'_>) -> (Outcome, bool) {
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let side = db::transaction(async |_| {
        let thread = this_thread().await;
        trash_project(door, project).await?;
        let _ = ready_tx.send(());
        Ok(a_waiter_on(thread, Duration::from_secs(5)).await)
    });
    let request = async {
        ready_rx.await.expect("the side transaction trashed the project");
        request.await
    };
    let (waited, answer) = tokio::join!(Box::pin(side), request);
    (answer, waited.expect("the side transaction"))
}

/// A tool's refusal with exactly `tool_text`, or a web `404` whose message is `web_text`.
fn not_found(outcome: &Outcome, tool_text: &str, web_text: &str) -> bool {
    match outcome {
        Outcome::Tool(Answer::Refused(text)) => text == tool_text,
        Outcome::Web(404, body) => body.contains(web_text),
        _ => false,
    }
}

/// Fix round 1 (review I1, m1): every other write about an issue, forced behind a project trash that
/// takes the issue (see [`behind_an_uncommitted_trash`]). Each answers its own "not found" (the
/// tool's lookup text; the page's `404 Issue not found.`) and writes nothing: `issues-update` with a
/// `parent` (the pair lock's branch: the issue gone, the parent live), `issues-start`, `issues-link`,
/// `issues-archive`, `POST /issues/{identifier}/archive`, `issues-delete`, `DELETE
/// /issues/{identifier}`, `issues-comment` (the insert's foreign key waits on the issue row) and a
/// link through `POST /issues/{identifier}/resources`. Red before the fix (`-32603`, web `403`), and
/// for the parent case with the pair branch's issue check removed.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn issue_writes_behind_a_project_trash_answer_not_found() {
    real_test("issue_writes_behind_trash", 10, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let door = w.door(&w.ada.user).await;
        let partner = identifier(w.issue(10));
        let mut failures: Vec<String> = Vec::new();
        let paths = [
            "issues-update parent",
            "issues-start",
            "issues-link",
            "issues-archive",
            "POST archive",
            "issues-delete",
            "DELETE issue",
            "issues-comment",
            "POST resources",
        ];
        for (n, path) in (1_u64..).zip(paths) {
            let issue = w.issue(n);
            let typed = identifier(issue);
            let (request, tool_text) = match path {
                "issues-update parent" => (
                    call(
                        w,
                        &w.ada,
                        "issues-update",
                        json!({ "identifier": typed, "parent": partner, "skip_plan": true }),
                    ),
                    format!("Issue {typed} not found."),
                ),
                "issues-start" => (
                    call(w, &w.ada, "issues-start", json!({ "identifier": typed })),
                    format!("Issue {typed} not found."),
                ),
                "issues-link" => (
                    call(
                        w,
                        &w.ada,
                        "issues-link",
                        json!({ "from": typed, "to": partner, "type": "related" }),
                    ),
                    format!("{typed} not found."),
                ),
                "issues-archive" => (
                    call(w, &w.ada, "issues-archive", json!({ "identifier": typed })),
                    format!("Issue {typed} not found."),
                ),
                "issues-delete" => (
                    call(
                        w,
                        &w.ada,
                        "issues-delete",
                        json!({ "identifier": typed, "confirm": true }),
                    ),
                    format!("Issue {typed} not found."),
                ),
                "issues-comment" => (
                    call(
                        w,
                        &w.ada,
                        "issues-comment",
                        json!({ "identifier": typed, "body": "behind" }),
                    ),
                    format!("Issue {typed} not found."),
                ),
                "POST archive" => (
                    post(w, &web, format!("/issues/{typed}/archive"), json!({})),
                    String::new(),
                ),
                "DELETE issue" => (delete(w, &web, format!("/issues/{typed}")), String::new()),
                _ => (
                    Box::pin(async {
                        let (status, body) = w
                            .web_form(
                                &web,
                                &format!("/issues/{typed}/resources"),
                                &[
                                    ("type", "link"),
                                    ("name", "Behind"),
                                    ("url", "https://example.com/behind"),
                                ],
                            )
                            .await;
                        Outcome::Web(status, body)
                    }) as Call<'_>,
                    String::new(),
                ),
            };
            let (answer, untouched) =
                behind_an_uncommitted_trash(w, &door, &format!("behind-{n}"), issue, request).await;
            eprintln!(
                "[real_server] issue_writes_behind_trash: {path} answered {answer:?}, nothing written {untouched}"
            );
            if !not_found(&answer, &tool_text, "Issue not found.") || !untouched {
                failures.push(format!("{path}: {answer:?}, nothing written {untouched}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {}: {failures:#?}",
            failures.len(),
            paths.len()
        );
    });
}

/// Fix round 1 (review I2): the project writes forced behind an uncommitted trash of the project
/// (the test's transaction runs `trash_project` and holds the project row; the request reads the
/// project live and queues on its lock; the test commits). The web edit (`PATCH /projects/{slug}`),
/// the web milestone add and the web milestone edit answer `404 Project not found.` like the tools
/// (`projects-update`, `projects-add-milestone`: "Project '{slug}' not found."), and nothing is
/// written. Red before the fix: the three web routes answered `403 "The row is not in this
/// workspace."` (their shared functions locked with `ws.lock`, not `lock_project`).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn project_writes_behind_a_trash_answer_not_found() {
    real_test("project_writes_behind_trash", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let door = w.door(&w.ada.user).await;
        let mut failures: Vec<String> = Vec::new();
        let paths = [
            "PATCH project",
            "POST milestone",
            "PATCH milestone",
            "projects-update",
            "projects-add-milestone",
        ];
        for (n, path) in paths.into_iter().enumerate() {
            let slug = format!("behind-{n}");
            let project = w.project(&slug).await;
            let milestone = create!(ProjectMilestone::factory() { project: &project, name: "Kept", sort_order: 1_u32 })
                .await
                .expect("a milestone");
            let request = match path {
                "PATCH project" => Box::pin(async {
                    let (status, body) = w
                        .web_patch(&web, &format!("/projects/{slug}"), json!({ "name": "Renamed" }))
                        .await;
                    Outcome::Web(status, body)
                }) as Call<'_>,
                "POST milestone" => post(
                    w,
                    &web,
                    format!("/projects/{slug}/milestones"),
                    json!({ "name": "Added" }),
                ),
                "PATCH milestone" => Box::pin(async {
                    let (status, body) = w
                        .web_patch(
                            &web,
                            &format!("/projects/{slug}/milestones/{}", milestone.id),
                            json!({ "name": "Renamed" }),
                        )
                        .await;
                    Outcome::Web(status, body)
                }),
                "projects-update" => call(
                    w,
                    &w.ada,
                    path,
                    json!({ "slug": slug, "name": "Renamed", "skip_plan": true }),
                ),
                _ => call(w, &w.ada, path, json!({ "project_slug": slug, "name": "Added" })),
            };
            let before = w.lock_errors().await;
            let (answer, waited) = behind_a_held_trash(&door, &project, request).await;
            let seen = w.lock_errors().await - before;
            let written = w
                .count(sql(format!(
                    "SELECT (SELECT COUNT(*) FROM projects WHERE id = {0} AND name <> '{slug}')
                          + (SELECT COUNT(*) FROM project_milestones WHERE project_id = {0} AND name <> 'Kept')
                          + (SELECT COUNT(*) FROM project_activities WHERE project_id = {0} AND kind <> 'trashed')",
                    project.id
                )))
                .await;
            eprintln!(
                "[real_server] project_writes_behind_trash: {path} answered {answer:?}, queued {waited}, rows written {written}, {seen:?}"
            );
            let tool_text = format!("Project '{slug}' not found.");
            if !not_found(&answer, &tool_text, "Project not found.") || written != 0 || !waited {
                failures.push(format!("{path}: {answer:?}, queued {waited}, rows written {written}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {}: {failures:#?}",
            failures.len(),
            paths.len()
        );
    });
}

/// Controller's item from the 3.3 re-review: does `force_delete_project`'s retry fire? The order
/// forced: the test's transaction (weighed down with forty row writes, so InnoDB rolls back the
/// other one) edits a live issue that still carries the trashed project's id and holds its row;
/// `DELETE /projects/{slug}/force` locks the project and its foreign-key walk queues for that issue
/// (seen in `data_lock_waits`); the test then reads the project row with a shared lock, which the
/// force delete holds: a deadlock. When InnoDB picks the force delete, its retry must take the
/// project again (queued behind the test's shared lock, seen again), and succeed once the test
/// commits: `302` to `/trash`, the project gone, the issue released. When InnoDB picks the test's
/// transaction, the round is repeated on a new project. Red with one attempt: a `500` ("Deadlock
/// found when trying to get lock" in the server log).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_force_delete_absorbs_a_deadlock_with_an_issue_edit() {
    real_test("force_delete_deadlock", 49, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let heavy: Vec<u64> = (10..50).map(|n| w.issue(n).id).collect();
        for round in 0..5_u64 {
            let slug = format!("gone-{round}");
            let project = w.project(&slug).await;
            let issue = w.issue(1 + round);
            let (project_id, issue_id) = (project.id, issue.id);
            db::query!("UPDATE issues SET project_id = {project_id} WHERE id = {issue_id}")
                .update()
                .await
                .expect("the issue in the project");
            let (status, body) = w.web_delete(&web, &format!("/projects/{slug}")).await;
            assert_eq!(status, 302, "the trash: {body}");
            // A live issue that still carries the trashed project's id.
            db::query!("UPDATE issues SET deleted_at = NULL WHERE id = {issue_id}")
                .update()
                .await
                .expect("the issue back");

            let before = w.lock_errors().await;
            let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
            let side = async {
                let mut transaction = db::begin().await.expect("a transaction");
                db::query!(
                    transaction,
                    "UPDATE issues SET title = CONCAT(title, '.') WHERE id IN ({...heavy})"
                )
                .update()
                .await
                .expect("the heavy update");
                db::query!(transaction, "SELECT id FROM issues WHERE id = {issue_id} FOR UPDATE")
                    .select()
                    .await
                    .expect("the issue's row");
                let thread = db::query!(transaction, "SELECT PS_CURRENT_THREAD_ID()")
                    .scalar::<u64>()
                    .await
                    .expect("the thread id")
                    .expect("a thread id");
                let _ = ready_tx.send(());
                // The force delete's walk waits for the issue. Every way out of here ends the
                // transaction, so a failed round never leaves it open (review m5).
                if !a_waiter_on(thread, Duration::from_secs(10)).await {
                    let _ = transaction.rollback().await;
                    return false;
                }
                let survived = db::query!(transaction, "SELECT id FROM projects WHERE id = {project_id} FOR SHARE")
                    .select()
                    .await
                    .is_ok();
                if survived {
                    // The retried attempt waits for the project (with one attempt nothing comes,
                    // and the request has answered its 500).
                    let retried = a_waiter_on(thread, Duration::from_secs(5)).await;
                    transaction.commit().await.expect("the commit");
                    eprintln!("[real_server] force_delete_deadlock: the retry queued on the project: {retried}");
                } else {
                    let _ = transaction.rollback().await;
                }
                survived
            };
            let request = async {
                ready_rx.await.expect("the side transaction holds the issue");
                w.web_delete(&web, &format!("/projects/{slug}/force")).await
            };
            let (side_survived, (status, body)) = tokio::join!(side, request);
            let seen = w.lock_errors().await - before;
            eprintln!(
                "[real_server] force_delete_deadlock round {round}: test transaction survived {side_survived}, {seen:?}, answered {status}"
            );
            assert_eq!(status, 302, "round {round}: the force delete failed: {body}");
            let left = w
                .count(sql(format!("SELECT COUNT(*) FROM projects WHERE id = {project_id}")))
                .await;
            let row = w.issue_row(issue_id).await;
            let released: Option<u64> = row.try_get("project_id").expect("project_id");
            assert_eq!((left, released), (0, None), "round {round}");
            // The test's transaction survived its `FOR SHARE`, which closes a cycle with the force
            // delete: only the force delete's rollback as the victim lets it through, so the `302`
            // came from the retry. The deadlock counter (whole server) is printed, not relied on.
            if side_survived {
                let status = db::query!("SHOW ENGINE INNODB STATUS")
                    .select_one()
                    .await
                    .expect("status")
                    .expect("a row");
                let text: String = status.try_get("Status").expect("the status text");
                if let Some(section) = text.split("LATEST DETECTED DEADLOCK").nth(1) {
                    let section = section.split("TRANSACTIONS\n------------").next().unwrap_or(section);
                    eprintln!("[real_server] LATEST DETECTED DEADLOCK{section}");
                }
                return;
            }
        }
        panic!("InnoDB never chose the force delete as the deadlock victim in 5 rounds");
    });
}

/// Brief 7: ten `POST /projects/{slug}/milestones` without a `sort_order` at once, three projects.
/// No failure, and the places are 1..=10 with ten `milestone_added` activities: `add_milestone` locks
/// the project before it reads `max(sort_order)`. PHP reads the maximum without a lock and no unique
/// index stops two writers, so PHP stores duplicate places under this race (the port does not: the
/// project lock every project write takes first). Red with that lock removed: duplicate places.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn milestone_adds_at_once_take_distinct_places() {
    real_test("milestone_adds", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        for round in 0..3 {
            let slug = format!("staged-{round}");
            let project = w.project(&slug).await;
            let calls = (0..10)
                .map(|n| {
                    post(
                        w,
                        &web,
                        format!("/projects/{slug}/milestones"),
                        json!({ "name": format!("M{n}") }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes.iter().all(|outcome| matches!(outcome, Outcome::Web(302, _))),
                "round {round}: {outcomes:#?}"
            );
            let places = w
                .numbers(sql(format!(
                    "SELECT sort_order AS n FROM project_milestones WHERE project_id = {} ORDER BY sort_order",
                    project.id
                )))
                .await;
            let added = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_activities WHERE project_id = {} AND kind = 'milestone_added'",
                    project.id
                )))
                .await;
            assert_eq!(places, (1..=10).collect::<Vec<u64>>(), "round {round}: places");
            assert_eq!(added, 10, "round {round}: activities");
        }
        print_histogram("milestone_adds", &histogram);
    });
}

/// Review 3.2 M11, the MCP half (task 3.11 has the web one, `project_creates_with_teams_never_deadlock`):
/// twenty `projects-create` with team keys at once, five rounds, half linking `ENG` and half `ENG`
/// and `OPS`. None may fail and every project gets its links; InnoDB counts no deadlock (whole-server
/// counter: exact on CI's own MySQL). Red with `attach` in place of `attach_new` in `create_project`.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn projects_create_with_teams_never_deadlocks() {
    real_test("projects_create_tool", 0, async |w| {
        let ops = create!(Team::factory() { workspace: &w.workspace, key: "OPS", name: "Operations" })
            .await
            .expect("a second team");
        let before = w.lock_errors().await;
        let mut histogram = BTreeMap::new();
        for round in 0..5 {
            let calls = (0..20)
                .map(|n| {
                    let keys = if n % 2 == 0 {
                        json!(["ENG"])
                    } else {
                        json!(["ENG", "OPS"])
                    };
                    call(
                        w,
                        either(w, n),
                        "projects-create",
                        json!({
                            "name": format!("Tool project {round}-{n}"),
                            "team_keys": keys,
                            "skip_scrum": true,
                            "skip_plan": true,
                        }),
                    )
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            assert!(
                outcomes
                    .iter()
                    .all(|outcome| matches!(outcome, Outcome::Tool(Answer::Done(_)))),
                "round {round}: {outcomes:#?}"
            );
            let links = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_teams JOIN projects ON projects.id = project_teams.project_id \
                     WHERE projects.name LIKE 'Tool project {round}-%' AND project_teams.team_id IN ({}, {})",
                    w.team.id, ops.id
                )))
                .await;
            assert_eq!(links, 30, "round {round}: ten projects with one team, ten with two");
        }
        print_histogram("projects_create_tool", &histogram);
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!((w.lock_errors().await - before).deadlocks, 0, "no deadlock");
    });
}
// ---- end Phase 3 task 12 ----

// ---- Phase 4 task 0 ----

/// Task 4.0 (D73), at the door: the first join row of many owners that have none, at once, each in
/// its own root transaction that locks the owner first (the shape `attach_label` has). With
/// `Pivot::attach` the `FOR UPDATE` read of an owner with no join rows locks the gap after the
/// highest owner that has some, which every one of these owners shares, and their inserts deadlock
/// (the close-out's `first_label_attaches_on_different_projects_never_fail`: 75 of 100 failed before
/// a retry absorbed them). `Pivot::attach_locked` reads them plainly under the owner's lock: no
/// retry here, and no deadlock.
#[test]
#[ignore]
fn first_attaches_through_the_door_never_deadlock() {
    real_test("door_first_attaches", 0, async |w| {
        let ws = CurrentWorkspace::for_member(w.workspace.clone(), w.ada.user.id)
            .await
            .expect("the door")
            .expect("Ada is a member");
        let label = create!(Label::factory() { team: &w.team, name: "door-probe" })
            .await
            .expect("a label");
        let before = w.lock_errors().await;
        let mut failures: Vec<String> = Vec::new();
        for round in 0..5 {
            let mut projects = Vec::new();
            for n in 0..20 {
                projects.push(w.project(&format!("door-{round}-{n}")).await);
            }
            let attaches = projects.iter().map(|project| {
                let ws = &ws;
                let label = label.id;
                async move {
                    db::transaction(async |_| {
                        ws.lock(project).await?;
                        ws.pivot(ProjectLabel::project_id, project.id, ProjectLabel::label_id)
                            .attach_locked(&[label])
                            .await
                    })
                    .await
                }
            });
            let outcomes: Vec<laravel::Result<Vec<u64>>> = stream::iter(attaches).buffered(20).collect().await;
            for (n, outcome) in outcomes.iter().enumerate() {
                match outcome {
                    Ok(ids) if ids.as_slice() == [label.id] => {}
                    other => failures.push(format!("round {round}, project {n}: {other:?}")),
                }
            }
            let links = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM project_labels JOIN projects ON projects.id = project_labels.project_id \
                     WHERE projects.slug LIKE 'door-{round}-%' AND project_labels.label_id = {}",
                    label.id
                )))
                .await;
            if failures.is_empty() {
                assert_eq!(links, 20, "round {round}: one link per project");
            }
        }
        let deadlocks = (w.lock_errors().await - before).deadlocks;
        eprintln!(
            "[real_server] door_first_attaches: {} failed of 100, deadlocks {deadlocks}",
            failures.len()
        );
        assert!(failures.is_empty(), "{failures:#?}");
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        assert_eq!(deadlocks, 0, "no deadlock");
    });
}
// ---- end Phase 4 task 0 ----

// ---- Phase 4 task 1 ----

/// Task 4.1 (D73): the first label of a hundred label-less issues at once, each request on a different
/// issue, three rounds through the web `PATCH /issues/{identifier}` and three through `issues-update`.
/// `issues::write::save_edit` locks the issue first, then syncs its labels with `Pivot::sync_locked`
/// (the links read plainly under that lock). With `sync`'s `FOR UPDATE` read, an issue with no links
/// locks the gap after the highest labelled issue, which every one of these issues shares, and the
/// inserts deadlock; `transaction_with_attempts(3, ..)` stays as a backstop. No answer may fail; every
/// issue gets its one link. Prints the deadlocks InnoDB counted (whole-server counter).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn first_label_edits_on_many_label_less_issues_never_fail() {
    const ROUNDS: u64 = 3;
    const AT_ONCE: u64 = 100;
    real_test("first_label_edits", 2 * ROUNDS * AT_ONCE, async |w| {
        let label = &w.labels[0];
        let before = w.lock_errors().await;
        let web = w.web_session(&w.ada.user).await;
        let mut histogram = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        for round in 0..2 * ROUNDS {
            let through_tool = round >= ROUNDS;
            let caller = w.new_member().await;
            let issues: Vec<&Issue> = (1..=AT_ONCE).map(|n| w.issue(round * AT_ONCE + n)).collect();
            let calls: Vec<Call<'_>> = issues
                .iter()
                .map(|issue| {
                    if through_tool {
                        call(
                            w,
                            &caller,
                            "issues-update",
                            json!({ "identifier": identifier(issue), "labels": [label.name], "skip_plan": true }),
                        )
                    } else {
                        let web = &web;
                        let path = format!("/issues/{}", identifier(issue));
                        let call: Call<'_> = Box::pin(async move {
                            let (status, body) = w.web_patch(web, &path, json!({ "labels": [label.id] })).await;
                            Outcome::Web(status, body)
                        });
                        call
                    }
                })
                .collect();
            let outcomes = at_once(calls).await;
            tally(&mut histogram, &outcomes);
            failures.extend(
                outcomes
                    .iter()
                    .filter(|outcome| !matches!(outcome, Outcome::Web(302, _) | Outcome::Tool(Answer::Done(_))))
                    .map(|outcome| format!("round {round}: {outcome:?}")),
            );
            let (first, last) = (issues[0].id, issues[issues.len() - 1].id);
            let links = w
                .count(sql(format!(
                    "SELECT COUNT(*) FROM issue_labels WHERE issue_id BETWEEN {first} AND {last} AND label_id = {}",
                    label.id
                )))
                .await;
            if failures.is_empty() {
                assert_eq!(links, AT_ONCE as i64, "round {round}: one link per issue");
            }
        }
        print_histogram("first_label_edits", &histogram);
        let deadlocks = (w.lock_errors().await - before).deadlocks;
        eprintln!(
            "[real_server] first_label_edits: {} failed of {}, deadlocks {deadlocks}",
            failures.len(),
            2 * ROUNDS * AT_ONCE,
        );
        assert!(failures.is_empty(), "{failures:#?}");
        // Whole-server counter: another client of a shared MySQL could disturb it (exact on CI's own).
        // Asserted because the retries would hide a return of the gap lock (review m8).
        assert_eq!(deadlocks, 0, "no deadlock");
    });
}

/// Task 4.1 (D76): two `DELETE /issues/{identifier}/resources/{id}` of one resource at once, twenty
/// rounds. The delete locks the issue first and reads the resource inside that transaction, so one
/// answers `302` and the other `404 Resource not found.`, and one `resource_removed` is recorded.
/// Before, the resource was read before the transaction with no lock: both requests could pass the
/// lookup, and the loser's `force_delete` then met a row already gone.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn two_deletes_of_one_issue_resource_give_one_removal() {
    real_test("issue_resource_deletes", 1, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let issue = w.issue(1);
        let mut histogram = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        for round in 0..20 {
            let (status, body) = w
                .web_post(
                    &web,
                    &format!("/issues/{}/resources", identifier(issue)),
                    json!({ "type": "link", "name": format!("r{round}"), "url": "https://example.test/r" }),
                )
                .await;
            assert_eq!(status, 302, "round {round}: the resource: {body}");
            let id = w
                .numbers(sql(format!(
                    "SELECT MAX(id) AS n FROM issue_resources WHERE issue_id = {}",
                    issue.id
                )))
                .await[0];
            let removed = || {
                sql(format!(
                    "SELECT COUNT(*) FROM issue_activities WHERE issue_id = {} AND kind = 'resource_removed'",
                    issue.id
                ))
            };
            let before = w.count(removed()).await;
            let path = format!("/issues/{}/resources/{id}", identifier(issue));
            let outcomes = at_once(vec![delete(w, &web, path.clone()), delete(w, &web, path)]).await;
            tally(&mut histogram, &outcomes);
            let mut statuses: Vec<String> = outcomes.iter().map(Outcome::label).collect();
            statuses.sort();
            if statuses.first().map(String::as_str) != Some("web 302")
                || !statuses.get(1).is_some_and(|other| other.starts_with("web 404"))
            {
                failures.push(format!("round {round}: {statuses:?}"));
            }
            let added = w.count(removed()).await - before;
            if added != 1 {
                failures.push(format!("round {round}: {added} resource_removed rows"));
            }
        }
        print_histogram("issue_resource_deletes", &histogram);
        assert!(failures.is_empty(), "{failures:#?}");
    });
}
/// One row lock wait InnoDB lists now (`performance_schema.data_lock_waits`) on this test's own
/// database: the blocking lock's table, its `table.index mode` label, and the requesting lock's
/// table, and whether each lock is on a supremum pseudo-record (a gap to the end of an index or of
/// its page). Index and mode only, no row data.
struct LockWait {
    id: String,
    blocking_table: String,
    blocking: String,
    requesting_table: String,
    requesting: String,
    blocking_supremum: bool,
    requesting_supremum: bool,
}

/// The row lock waits InnoDB lists now on the harness database (Task 4.7 fix round 1, m2: another
/// database of the same server, the developer's own `graph_edges` included, is not counted), read on
/// a connection outside any transaction.
async fn current_lock_waits() -> Vec<LockWait> {
    let outside = db::default_connection().expect("a connection").outside_transaction();
    db::query!(
        outside,
        "SELECT w.REQUESTING_ENGINE_LOCK_ID AS id,
                b.OBJECT_NAME AS blocking_table,
                CONCAT(b.OBJECT_NAME, '.', COALESCE(b.INDEX_NAME, '-'), ' ', b.LOCK_MODE) AS blocking,
                r.OBJECT_NAME AS requesting_table,
                CONCAT(r.OBJECT_NAME, '.', COALESCE(r.INDEX_NAME, '-'), ' ', r.LOCK_MODE) AS requesting,
                CAST(COALESCE(b.LOCK_DATA = 'supremum pseudo-record', 0) AS SIGNED) AS blocking_supremum,
                CAST(COALESCE(r.LOCK_DATA = 'supremum pseudo-record', 0) AS SIGNED) AS requesting_supremum
         FROM performance_schema.data_lock_waits w
         JOIN performance_schema.data_locks b ON b.ENGINE_LOCK_ID = w.BLOCKING_ENGINE_LOCK_ID
         JOIN performance_schema.data_locks r ON r.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID
         WHERE r.OBJECT_SCHEMA = DATABASE()"
    )
    .select()
    .await
    .expect("performance_schema.data_lock_waits")
    .into_iter()
    .map(|row| LockWait {
        id: row.try_get("id").expect("id"),
        blocking_table: row.try_get("blocking_table").expect("blocking_table"),
        blocking: row.try_get("blocking").expect("blocking"),
        requesting_table: row.try_get("requesting_table").expect("requesting_table"),
        requesting: row.try_get("requesting").expect("requesting"),
        blocking_supremum: row.try_get::<i64>("blocking_supremum").expect("blocking_supremum") != 0,
        requesting_supremum: row.try_get::<i64>("requesting_supremum").expect("requesting_supremum") != 0,
    })
    .collect()
}

/// Every row lock wait listed while `done` is false, sampled every few milliseconds and counted once
/// per requesting lock, as `blocking <- requesting`, a lock on a supremum marked `(supremum)`.
async fn sample_lock_waits(done: &std::cell::Cell<bool>) -> BTreeMap<String, usize> {
    let mark = |supremum: bool| if supremum { " (supremum)" } else { "" };
    let mut waits: BTreeMap<String, String> = BTreeMap::new();
    while !done.get() {
        for wait in current_lock_waits().await {
            waits.entry(wait.id).or_insert(format!(
                "{}{} <- {}{}",
                wait.blocking,
                mark(wait.blocking_supremum),
                wait.requesting,
                mark(wait.requesting_supremum)
            ));
        }
        laravel::task::sleep(Duration::from_millis(5)).await;
    }
    let mut histogram = BTreeMap::new();
    for label in waits.into_values() {
        *histogram.entry(label).or_default() += 1;
    }
    histogram
}

/// Task 4.1 fix rounds 1 and 2 (reviews I1, N1, N3). The graph owner index (`owner_type`, `owner_id`,
/// `title`) is not scoped by workspace.
///
/// - `delete_graphs` never holds another workspace's graph create: `force_delete_all` reads the
///   matching keys plainly and locks only the rows found, so an owner with no graph locks nothing on
///   that index. Forced: A's two graph deletes of a graph-less project held open in a transaction; B's
///   first graph for the next owner id must not queue on A's locks. Red with the locking range read.
/// - A whole `force_delete_project` does delay that create until it commits (ruled accepted, N1/O1):
///   `force_delete(project)`'s polymorphic graph count is `FOR SHARE` and, finding no row, gap-locks
///   the index. Forced: A's force delete held after its checks (a side transaction keeps one of the
///   project's `project_teams` rows `FOR SHARE`, so A's cascade waits there); B's first graph for the
///   next owner id queues behind A on `graphs`; once the side and then A commit, B's create succeeds.
/// - Concurrently, five rounds of twenty force deletes of graph-less projects in A against twenty first
///   graphs in B with interleaved owner ids: every call succeeds; deadlocks and lock wait timeouts
///   asserted 0 (whole-server counters); the row lock waits are sampled and printed by index and mode.
/// - The plans of `force_delete_all`'s per-chunk lock and delete (the statements the door sends, values
///   inlined) use the primary key (`EXPLAIN`), so they take record locks only. Red with the lock
///   carrying the filter (the owner index) and with it carrying the scope (the workspace index).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn graph_deletes_never_hold_and_force_deletes_only_delay_other_workspaces_graph_creates() {
    use app::modules::graphs::lifecycle::{GraphOwners, delete_graphs_of};
    use app::modules::graphs::models::{Graph, OWNER_PROJECT};
    use app::modules::projects::lifecycle::force_delete_project;
    /// A call of the mixed batch, with what it was.
    type Labelled<'a> = std::pin::Pin<Box<dyn Future<Output = (String, laravel::Result<()>)> + 'a>>;
    real_test("graph_force_deletes", 0, async |w| {
        let ws_a = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        create!(WorkspaceMember::factory() { workspace: &workspace_b, user: &w.ben.user, role: "owner" })
            .await
            .expect("Ben owns B");
        let ws_b = CurrentWorkspace::for_member(workspace_b.clone(), w.ben.user.id)
            .await
            .expect("the door")
            .expect("Ben is a member of B");
        let project_of_b = async |slug: String| {
            create!(Project::factory() {
                workspace: &workspace_b,
                name: slug.clone(),
                slug: slug,
                creator_user_id: w.ben.user.id,
            })
            .await
            .expect("a project of B")
        };
        let first_graph_of = async |owner_id: u64| {
            db::transaction(async |_| {
                ws_b.create(
                    Graph::create()
                        .owner_type(OWNER_PROJECT)
                        .owner_id(owner_id)
                        .title("first")
                        .summary("s")
                        .stage("planned")
                        .repo("acme/app")
                        .ref_("main"),
                )
                .await
            })
            .await
            .map(|_| ())
        };
        let before = w.lock_errors().await;
        let mut failures: Vec<String> = Vec::new();
        let mut sampled: BTreeMap<String, usize> = BTreeMap::new();
        for round in 0..5 {
            let (mut mine, mut theirs) = (Vec::new(), Vec::new());
            for n in 0..20 {
                mine.push(w.project(&format!("gone-{round}-{n}")).await);
                theirs.push(project_of_b(format!("b-{round}-{n}")).await);
            }
            for project in &mine {
                trash_project(&ws_a, project).await.expect("trashed");
            }
            let mut calls: Vec<Labelled<'_>> = Vec::new();
            for (project, owner) in mine.iter().zip(&theirs) {
                let ws_a = &ws_a;
                calls.push(Box::pin(async move {
                    (
                        format!("force delete {}", project.slug),
                        force_delete_project(ws_a, project).await,
                    )
                }));
                let first_graph_of = &first_graph_of;
                calls.push(Box::pin(async move {
                    (format!("graph of {}", owner.slug), first_graph_of(owner.id).await)
                }));
            }
            let count = calls.len();
            let done = std::cell::Cell::new(false);
            let batch = async {
                let outcomes: Vec<(String, laravel::Result<()>)> = stream::iter(calls).buffered(count).collect().await;
                done.set(true);
                outcomes
            };
            let (outcomes, waits) = tokio::join!(batch, sample_lock_waits(&done));
            for (label, n) in waits {
                *sampled.entry(label).or_default() += n;
            }
            failures.extend(
                outcomes
                    .into_iter()
                    .filter_map(|(what, outcome)| outcome.err().map(|error| format!("round {round}: {what}: {error}"))),
            );
        }
        let seen = w.lock_errors().await - before;
        eprintln!(
            "[real_server] graph_force_deletes: {} failed of 200, deadlocks {}, lock wait timeouts {}, row lock waits {}",
            failures.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        eprintln!("[real_server] graph_force_deletes: sampled waits (blocking <- requesting): {sampled:#?}");
        assert!(failures.is_empty(), "{failures:#?}");
        // Whole-server counters: another client of a shared MySQL could disturb them.
        assert_eq!(
            (seen.deadlocks, seen.timeouts),
            (0, 0),
            "no deadlock, no lock wait timeout"
        );

        // The order forced, `delete_graphs` alone: A's two graph deletes of a graph-less project run in a
        // transaction the test holds open; B creates the first graph of the project made right after
        // A's (the next owner id). B must not queue on A's locks.
        let lonely = w.project("lonely").await;
        let next = project_of_b("next".to_owned()).await;
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let held = db::transaction(async |_| {
            let thread = this_thread().await;
            delete_graphs_of(&ws_a, GraphOwners::Project(lonely.id)).await?;
            delete_graphs_of(&ws_a, GraphOwners::MilestonesOfProject(lonely.id)).await?;
            let _ = ready_tx.send(());
            Ok(a_waiter_on(thread, Duration::from_secs(2)).await)
        });
        let create = async {
            ready_rx.await.expect("A's deletes ran");
            first_graph_of(next.id).await
        };
        let (waited, created) = tokio::join!(Box::pin(held), create);
        let waited = waited.expect("A's transaction");
        eprintln!("[real_server] graph_force_deletes: delete_graphs held, B queued on A's locks: {waited}");
        assert!(created.is_ok(), "B's graph: {created:?}");
        assert!(
            !waited,
            "B's first graph waited for A's graph deletes of a graph-less project"
        );

        // The order forced, the whole force delete: A's `force_delete_project` held after its checks
        // (its cascade into `project_teams` waits for the side transaction's `FOR SHARE`), B's first graph
        // of the next owner id queues behind A on `graphs`, the side commits, A commits, B's create
        // succeeds.
        let held_project = w.project("held").await;
        db::query!(
            "INSERT INTO project_teams (project_id, team_id, created_at, updated_at) \
             VALUES ({held_project.id}, {w.team.id}, NOW(), NOW())"
        )
        .update()
        .await
        .expect("the project on the team");
        let neighbour = project_of_b("neighbour".to_owned()).await;
        trash_project(&ws_a, &held_project).await.expect("trashed");
        let (side_tx, side_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            db::query!("SELECT id FROM project_teams WHERE project_id = {held_project.id} FOR SHARE")
                .select()
                .await?;
            let _ = side_tx.send(());
            let _ = release_rx.await;
            Ok(())
        });
        let force_delete = async {
            side_rx.await.expect("the side transaction holds the link");
            force_delete_project(&ws_a, &held_project).await
        };
        let control = async {
            // A queues on the side's `project_teams` lock: its walk and polymorphic checks are done.
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.blocking_table == "project_teams")
            {
                assert!(Instant::now() < deadline, "A never reached its cascade");
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let watch = async {
                let deadline = Instant::now() + Duration::from_secs(3);
                let mut queued: Vec<String> = Vec::new();
                while queued.is_empty() && Instant::now() < deadline {
                    queued = current_lock_waits()
                        .await
                        .into_iter()
                        .filter(|wait| wait.requesting_table == "graphs")
                        .map(|wait| format!("{} <- {}", wait.blocking, wait.requesting))
                        .collect();
                    laravel::task::sleep(Duration::from_millis(10)).await;
                }
                let _ = release_tx.send(());
                queued
            };
            tokio::join!(watch, first_graph_of(neighbour.id))
        };
        let (side, deleted, (queued, created)) = tokio::join!(Box::pin(side), force_delete, control);
        side.expect("the side transaction");
        eprintln!("[real_server] graph_force_deletes: force delete held, B queued on: {queued:?}");
        assert!(deleted.is_ok(), "A's force delete: {deleted:?}");
        assert!(
            !queued.is_empty(),
            "B's first graph beside a held force delete did not queue on A (the accepted wait is gone?)"
        );
        // Task 4.2 (review n1): the wait is the one the notes name, B's insert intention on the graph
        // owner index behind A's shared next-key lock there (the polymorphic graph count), not merely
        // some wait on `graphs`.
        let owner_index = "graphs.graphs_owner_type_owner_id_title_unique";
        assert!(
            queued.iter().all(|wait| {
                wait.starts_with(&format!("{owner_index} S <- {owner_index} ")) && wait.ends_with("INSERT_INTENTION")
            }),
            "B queues with an insert intention on {owner_index} behind A's S lock: {queued:?}"
        );
        assert!(
            created.is_ok(),
            "B's graph waits, then is created once A commits: {created:?}"
        );

        // N3: the plan of the per-chunk lock. Capture the statement the door sends for an owner with two
        // graphs (in a transaction rolled back), inline its values, and EXPLAIN it.
        let pair = w.project("pair").await;
        let mut pair_graphs = Vec::new();
        for title in ["one", "two"] {
            let graph = ws_a
                .create(
                    Graph::create()
                        .owner_type(OWNER_PROJECT)
                        .owner_id(pair.id)
                        .title(title)
                        .summary("s")
                        .stage("planned")
                        .repo("acme/app")
                        .ref_("main"),
                )
                .await
                .expect("a graph of the pair");
            pair_graphs.push(graph.id);
        }
        // The lock and the delete of the chunk, as the door sends them.
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(&'static str, String)>::new()));
        let sink = std::sync::Arc::clone(&captured);
        db::manager().before_executing(move |query| {
            let sql = query.sql.to_lowercase();
            let kind = if sql.starts_with("delete") && sql.contains("from `graphs`") {
                Some("delete")
            } else if sql.contains("from `graphs`") && sql.contains("for update") && sql.contains("`graphs`.`id` = ?") {
                Some("lock")
            } else {
                None
            };
            if let Some(kind) = kind {
                sink.lock().unwrap().push((kind, query.sql.clone()));
            }
            Ok(())
        });
        let rolled_back: laravel::Result<()> = db::transaction(async |_| {
            delete_graphs_of(&ws_a, GraphOwners::Project(pair.id)).await?;
            Err(laravel::Error::msg("roll back"))
        })
        .await;
        assert!(rolled_back.is_err());
        let statements = captured.lock().unwrap().clone();
        // One statement of point locks, then one hinted delete (Task 4.7 fix rounds 1 and 2).
        assert_eq!(
            statements.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(),
            ["lock", "delete"],
            "{statements:#?}"
        );
        for (kind, statement) in statements {
            let mut ids = pair_graphs.iter();
            let plans = explained_plans(&statement, "graphs", |before| {
                if before.ends_with("`workspace_id` = ") {
                    w.workspace.id.to_string()
                } else if before.ends_with("`owner_type` = ") {
                    format!("'{}'", OWNER_PROJECT.replace('\\', "\\\\"))
                } else if before.ends_with("`owner_id` = ") {
                    pair.id.to_string()
                } else {
                    ids.next().expect("one id per key placeholder").to_string()
                }
            })
            .await;
            eprintln!("[real_server] graph_force_deletes: the per-chunk {kind}'s plan uses {plans:?}");
            assert_keyed_plans(&plans, &format!("the per-chunk {kind}"));
        }
    });
}
// ---- end Phase 4 task 1 ----

// ---- Phase 4 task 2 ----

/// Task 4.2 (review M1 of Task 4.1). `force_delete_all` locks and deletes by key alone; the locking
/// statement also selects each row's current `workspace_id` and refuses the whole call when any row
/// is no longer in the door's workspace. Forced: a side transaction moves A's graph to B with raw SQL
/// (`UPDATE graphs SET workspace_id`, no door path does this) and holds the row; A's force delete reads
/// the key plainly (the snapshot still says A), then queues on the row lock; the side commits; A's
/// locking read now sees B's `workspace_id`. A must fail and B's graph must stay. Red with the lock
/// selecting the key alone: A deleted B's row.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_row_moved_to_another_workspace_between_the_read_and_the_lock_is_never_deleted() {
    use app::modules::graphs::models::{Graph, OWNER_PROJECT};
    real_test("moved_graph", 0, async |w| {
        let ws_a = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        let owner = w.project("owner").await;
        let graph = ws_a
            .create(
                Graph::create()
                    .owner_type(OWNER_PROJECT)
                    .owner_id(owner.id)
                    .title("moved")
                    .summary("s")
                    .stage("planned")
                    .repo("acme/app")
                    .ref_("main"),
            )
            .await
            .expect("A's graph");
        let (moved_tx, moved_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            db::query!("UPDATE graphs SET workspace_id = {workspace_b.id} WHERE id = {graph.id}")
                .update()
                .await?;
            let _ = moved_tx.send(());
            let _ = release_rx.await;
            Ok(())
        });
        let delete = async {
            moved_rx.await.expect("the side moved the graph");
            ws_a.force_delete_all::<Graph>(Graph::owner_type.eq(OWNER_PROJECT) & Graph::owner_id.eq(owner.id))
                .await
        };
        let control = async {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.requesting_table == "graphs")
            {
                assert!(Instant::now() < deadline, "A never queued on the moved row");
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = release_tx.send(());
        };
        let (side, deleted, ()) = tokio::join!(Box::pin(side), delete, control);
        side.expect("the side transaction");
        eprintln!("[real_server] moved_graph: A's force delete after the move: {deleted:?}");
        let error = deleted.expect_err("a row now in B is refused, not deleted");
        assert_eq!(
            error.downcast_ref::<app::core::workspace::WorkspaceViolation>(),
            Some(&app::core::workspace::WorkspaceViolation::OutsideWorkspace),
            "{error}"
        );
        let left = db::query!("SELECT workspace_id FROM graphs WHERE id = {graph.id}")
            .select()
            .await
            .expect("the graph's row");
        assert_eq!(left.len(), 1, "B's graph stays");
        assert_eq!(
            left[0].try_get::<u64>("workspace_id").expect("workspace_id"),
            workspace_b.id
        );
    });
}
// ---- end Phase 4 task 2 ----

// ---- Phase 4 task 3 ----
/// Task 4.3, controller item A (Task 4.1 review M3): a graph create whose snapshot predates a project's
/// trash, racing the project's force delete, never leaves an orphan graph. Forced order: the creator
/// opens its snapshot (the project live), the project is trashed, the force delete runs its checks
/// (the polymorphic graph count finds none) and is held in its cascade by a side transaction; the
/// creator inserts the graph (it queues on the force delete's lock), the side and the force delete
/// commit. The creator's plain ownership check still sees the project in its old snapshot; its
/// `FOR SHARE` read of the owner by key is a current read and finds the project gone: the create is
/// refused and nothing is left. Red without that read: the graph committed for a deleted project.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_graph_create_racing_a_project_force_delete_leaves_no_orphan() {
    use app::modules::graphs::models::{Graph, OWNER_PROJECT};
    use app::modules::projects::lifecycle::force_delete_project;
    real_test("graph_orphan", 0, async |w| {
        let ws_a = w.door(&w.ada.user).await;
        let project = w.project("orphan").await;
        db::query!(
            "INSERT INTO project_teams (project_id, team_id, created_at, updated_at) \
             VALUES ({project.id}, {w.team.id}, NOW(), NOW())"
        )
        .update()
        .await
        .expect("the project on the team");
        let (snapshot_tx, snapshot_rx) = tokio::sync::oneshot::channel::<bool>();
        let (go_tx, go_rx) = tokio::sync::oneshot::channel::<()>();
        let creator = db::transaction(async |_| {
            // The creator's snapshot opens here, with the project live.
            let live = ws_a
                .query::<Project>()
                .filter(Project::id.eq(project.id))
                .exists()
                .await?;
            let _ = snapshot_tx.send(live);
            let _ = go_rx.await;
            ws_a.create(
                Graph::create()
                    .owner_type(OWNER_PROJECT)
                    .owner_id(project.id)
                    .title("orphan?")
                    .summary("s")
                    .stage("planned")
                    .repo("acme/app")
                    .ref_("main"),
            )
            .await
            .map(|_| ())
        });
        let (side_tx, side_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            db::query!("SELECT id FROM project_teams WHERE project_id = {project.id} FOR SHARE")
                .select()
                .await?;
            let _ = side_tx.send(());
            let _ = release_rx.await;
            Ok(())
        });
        let deleter = async {
            assert!(
                snapshot_rx.await.expect("the creator's snapshot"),
                "the project was live"
            );
            trash_project(&ws_a, &project).await.expect("trashed");
            side_rx.await.expect("the side transaction holds the link");
            force_delete_project(&ws_a, &project).await
        };
        let control = async {
            // The force delete waits in its cascade: its checks are done.
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.blocking_table == "project_teams")
            {
                assert!(Instant::now() < deadline, "the force delete never reached its cascade");
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = go_tx.send(());
            // Let the creator's insert reach the force delete's locks before releasing.
            let deadline = Instant::now() + Duration::from_secs(3);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.requesting_table == "graphs" || wait.requesting_table == "projects")
                && Instant::now() < deadline
            {
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = release_tx.send(());
        };
        let (created, side, deleted, ()) = tokio::join!(Box::pin(creator), Box::pin(side), deleter, control);
        side.expect("the side transaction");
        eprintln!("[real_server] graph_orphan: force delete {deleted:?}, racing create {created:?}");
        assert!(deleted.is_ok(), "the force delete: {deleted:?}");
        let error = created.expect_err("the create of a graph for a deleted project is refused");
        assert_eq!(
            error.downcast_ref::<app::core::workspace::WorkspaceViolation>(),
            Some(&app::core::workspace::WorkspaceViolation::OutsideWorkspace),
            "{error}"
        );
        let orphans = db::query!(
            "SELECT COUNT(*) AS n FROM graphs WHERE owner_type = {OWNER_PROJECT} AND owner_id = {project.id}"
        )
        .select()
        .await
        .expect("graphs of the project");
        assert_eq!(orphans[0].try_get::<i64>("n").expect("n"), 0, "no orphan graph");
    });
}

/// A graph payload of one reference (file `file`, class `class`) with one function, for the probes.
fn probe_payload(title: &str, file: &str) -> app::modules::graphs::payload::GraphPayload {
    app::modules::graphs::payload::validate(&json!({
        "title": title, "summary": "s", "stage": "planned", "repo": "acme", "ref": "main",
        "references": [{
            "id": "r", "file": file, "context": "backend", "role": "model", "change": "added",
            "namespace": "App", "class": "Shared", "class_type": "class",
            "description": "d", "purpose": "p", "summary": "s",
            "functions": [{ "name": "run", "signature": "run()", "visibility": "public", "summary": "s" }],
        }],
    }))
    .expect("a valid payload")
}

/// Holds this workspace's row `FOR UPDATE` in its own transaction until `release` fires: every insert
/// with a foreign key to `workspaces` (a graph, a node) waits behind it, so the probes can gate
/// writers after their owner locks and their first plain reads.
async fn hold_workspace_row(
    workspace_id: u64,
    held: tokio::sync::oneshot::Sender<()>,
    release: tokio::sync::oneshot::Receiver<()>,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::query!("SELECT id FROM workspaces WHERE id = {workspace_id} FOR UPDATE")
            .select()
            .await?;
        let _ = held.send(());
        let _ = release.await;
        Ok(())
    })
    .await
}

/// Waits until `count` row lock waits on `table` are listed (or 10 s pass).
async fn until_waiting_on(table: &str, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while current_lock_waits()
        .await
        .iter()
        .filter(|wait| wait.blocking_table == table)
        .count()
        < count
    {
        assert!(Instant::now() < deadline, "no {count} waits on {table}");
        laravel::task::sleep(Duration::from_millis(10)).await;
    }
}

/// Task 4.3 fix round 1, review I1 (ruling D83): two attaches to two issues that name the same new
/// node, forced to overlap (both open their read view, then both insert the node). Both succeed and
/// share one node: the loser's duplicate key reruns its whole root with a fresh snapshot. Red on the
/// first version: the loser's re-read could not see the winner's row (REPEATABLE READ) and failed.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn concurrent_first_attaches_of_one_new_node_both_succeed() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::owner::GraphOwner;
    real_test("graph_shared_node", 2, async |w| {
        let ws = w.door(&w.ada.user).await;
        let (held_tx, held_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let side = hold_workspace_row(w.workspace.id, held_tx, release_rx);
        let attach = async |number: u64, title: &str| {
            let owner = GraphOwner::Issue(Box::new(w.issue(number).clone()));
            ingest(&ws, &owner, &probe_payload(title, "src/Shared.php"), w.ada.user.id).await
        };
        let attaches = async {
            held_rx.await.expect("the workspace row is held");
            tokio::join!(attach(1, "one"), attach(2, "two"))
        };
        let control = async {
            // Both wait on the workspace row (their graph inserts), their views already open.
            until_waiting_on("workspaces", 2).await;
            let _ = release_tx.send(());
        };
        let (side, (one, two), ()) = tokio::join!(Box::pin(side), attaches, control);
        side.expect("the side transaction");
        eprintln!(
            "[real_server] graph_shared_node: {:?} / {:?}",
            one.as_ref().map(|g| g.id),
            two.as_ref().map(|g| g.id)
        );
        assert!(one.is_ok() && two.is_ok(), "both attaches succeed: {one:?} {two:?}");
        let nodes = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM graph_nodes WHERE workspace_id = {} AND `key` = 'acme:src/Shared.php'",
                w.workspace.id
            )))
            .await;
        assert_eq!(nodes, 1, "one shared node");
    });
}

/// A milestone of `project` named `name`.
async fn milestone_of(project: &Project, name: &str) -> ProjectMilestone {
    create!(ProjectMilestone::factory() { project_id: project.id, name: name })
        .await
        .expect("a milestone")
}

/// Task 4.3 fix round 1, review I2: an attach to a milestone against a trash of its project. The
/// attach holds its owner locks and waits (gated); the trash starts and waits; then both run. No
/// deadlock, no failure: the attach locks the project first, like every project write. Red on the
/// first version (milestone first, then the project at the graph's owner check): a deadlock.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_milestone_attach_and_its_projects_trash_never_deadlock() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::owner::GraphOwner;
    real_test("graph_milestone_trash", 0, async |w| {
        let ws = w.door(&w.ada.user).await;
        let project = w.project("trashed-while-attaching").await;
        let milestone = milestone_of(&project, "M").await;
        let before = w.lock_errors().await;
        let (held_tx, held_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let (attach_waits_tx, attach_waits_rx) = tokio::sync::oneshot::channel::<()>();
        let side = hold_workspace_row(w.workspace.id, held_tx, release_rx);
        let owner = GraphOwner::Milestone(milestone.clone(), Box::new(project.clone()));
        let attach = async {
            held_rx.await.expect("the workspace row is held");
            ingest(&ws, &owner, &probe_payload("m", "src/M.php"), w.ada.user.id).await
        };
        let trash = async {
            attach_waits_rx.await.expect("the attach holds its owner");
            trash_project(&ws, &project).await
        };
        let control = async {
            until_waiting_on("workspaces", 1).await;
            let _ = attach_waits_tx.send(());
            // The trash waits on the attach's locks (the project now, the milestone before).
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.requesting_table == "projects" || wait.requesting_table == "project_milestones")
            {
                assert!(Instant::now() < deadline, "the trash never waited on the attach");
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = release_tx.send(());
        };
        let (side, attached, trashed, ()) = tokio::join!(Box::pin(side), attach, trash, control);
        side.expect("the side transaction");
        let seen = w.lock_errors().await - before;
        eprintln!(
            "[real_server] graph_milestone_trash: attach {:?}, trash {trashed:?}, deadlocks {}",
            attached.as_ref().map(|g| g.version),
            seen.deadlocks
        );
        assert!(trashed.is_ok(), "the trash: {trashed:?}");
        assert!(attached.is_ok(), "the attach (first in line): {attached:?}");
        assert_eq!(seen.deadlocks, 0, "no deadlock");
    });
}

/// Task 4.3 fix round 1, review I3: two attaches of one title to one milestone, the second started
/// while the first holds its owner locks (gated). The second waits on the project row before any
/// read view opens, then replaces: versions 1 and 2, never a failure. Red on the first version: the
/// second opened its view in the milestone lock, missed the first graph and hit the unique title key.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn two_same_title_attaches_to_one_milestone_give_versions_one_and_two() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::owner::GraphOwner;
    real_test("graph_milestone_title", 0, async |w| {
        let ws = w.door(&w.ada.user).await;
        let project = w.project("one-milestone").await;
        let milestone = milestone_of(&project, "M").await;
        let (held_tx, held_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let (first_waits_tx, first_waits_rx) = tokio::sync::oneshot::channel::<()>();
        let side = hold_workspace_row(w.workspace.id, held_tx, release_rx);
        let owner = GraphOwner::Milestone(milestone.clone(), Box::new(project.clone()));
        let first = async {
            held_rx.await.expect("the workspace row is held");
            ingest(&ws, &owner, &probe_payload("same", "src/A.php"), w.ada.user.id).await
        };
        let second = async {
            first_waits_rx.await.expect("the first holds its owner");
            ingest(&ws, &owner, &probe_payload("same", "src/A.php"), w.ada.user.id).await
        };
        let control = async {
            until_waiting_on("workspaces", 1).await;
            let _ = first_waits_tx.send(());
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.requesting_table == "projects" || wait.requesting_table == "project_milestones")
            {
                assert!(Instant::now() < deadline, "the second never waited on the first");
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = release_tx.send(());
        };
        let (side, first, second, ()) = tokio::join!(Box::pin(side), first, second, control);
        side.expect("the side transaction");
        eprintln!(
            "[real_server] graph_milestone_title: {:?} then {:?}",
            first.as_ref().map(|g| g.version),
            second.as_ref().map(|g| g.version)
        );
        assert_eq!(first.expect("the first attach").version, 1);
        assert_eq!(second.expect("the second attach replaces").version, 2);
    });
}

/// Task 4.3 fix round 2 (review N1, N2): the lock and the write of `touch_all` and of
/// `force_delete_owned_by`, as the door sends them, are served by the primary key (`EXPLAIN`), for a
/// small workspace inside a larger `graph_nodes` (another workspace holds 300 nodes): they take record
/// locks on the rows named only. Red with the old scoped `UPDATE … WHERE workspace_id = ? AND id IN`.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_node_touch_and_the_owned_rows_delete_use_the_primary_key() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::models::{Graph, GraphNode, GraphReference};
    use app::modules::graphs::owner::GraphOwner;
    real_test("graph_touch_plans", 1, async |w| {
        let ws = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        for n in 0..300 {
            let (key, hash) = (format!("b:{n}"), format!("{n:064}"));
            db::query!(
                "INSERT INTO graph_nodes (workspace_id, `key`, key_hash, kind, repo, created_at, updated_at) \
                 VALUES ({workspace_b.id}, {key}, {hash}, 'file', 'b', NOW(), NOW())"
            )
            .update()
            .await
            .expect("a node of B");
        }
        let owner = GraphOwner::Issue(Box::new(w.issue(1).clone()));
        let graph = ingest(&ws, &owner, &probe_payload("plans", "src/P.php"), w.ada.user.id)
            .await
            .expect("A's graph");
        let nodes: Vec<u64> = GraphNode::query()
            .filter(GraphNode::workspace_id.eq(w.workspace.id))
            .order_by(GraphNode::id)
            .pluck(GraphNode::id)
            .await
            .expect("A's nodes");
        let references: Vec<u64> = GraphReference::query()
            .filter(GraphReference::graph_id.eq(graph.id))
            .order_by(GraphReference::id)
            .pluck(GraphReference::id)
            .await
            .expect("A's references");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let sink = std::sync::Arc::clone(&captured);
        db::manager().before_executing(move |query| {
            let sql = query.sql.to_lowercase();
            let kind = if sql.starts_with("update") && sql.contains("`graph_nodes`") {
                Some("touch update")
            } else if sql.contains("from `graph_nodes`") && sql.contains("for update") {
                Some("touch lock")
            } else if sql.starts_with("delete") && sql.contains("from `graph_references`") {
                Some("delete")
            } else if sql.contains("from `graph_references`") && sql.contains("for update") {
                Some("delete lock")
            } else {
                None
            };
            if let Some(kind) = kind {
                sink.lock().unwrap().push((kind.to_owned(), query.sql.clone()));
            }
            Ok(())
        });
        let at: laravel::time::Timestamp = "2026-01-16T10:00:00Z".parse().unwrap();
        let rolled_back: laravel::Result<()> = db::transaction(async |_| {
            ws.touch_all::<GraphNode>(&nodes, GraphNode::last_referenced_at, at)
                .await?;
            let graph = ws.lock(&graph).await?;
            ws.force_delete_owned_by::<GraphReference, Graph>(&graph, GraphReference::graph_id)
                .await?;
            Err(laravel::Error::msg("roll back"))
        })
        .await;
        assert!(rolled_back.is_err());
        let statements = captured.lock().unwrap().clone();
        // Point locks in one statement, then one hinted write (Task 4.7 fix rounds 1 and 2).
        let mut kinds: Vec<&str> = statements.iter().map(|(kind, _)| kind.as_str()).collect();
        kinds.dedup();
        assert_eq!(
            kinds,
            ["touch lock", "touch update", "delete lock", "delete"],
            "{statements:#?}"
        );
        assert_eq!(statements.len(), 4, "one write per chunk: {statements:#?}");
        for (kind, statement) in statements {
            let (table, mut ids) = if kind.starts_with("touch") {
                ("graph_nodes", nodes.clone().into_iter())
            } else {
                ("graph_references", references.clone().into_iter())
            };
            let plans = explained_plans(&statement, table, |before| {
                if before.ends_with("`workspace_id` = ") {
                    w.workspace.id.to_string()
                } else if before.ends_with("` = ") && !before.contains(" where ") {
                    "'2026-01-16 10:00:00'".to_owned()
                } else {
                    ids.next().expect("one id per key placeholder").to_string()
                }
            })
            .await;
            eprintln!("[real_server] graph_touch_plans: the {kind}'s plan uses {plans:?}");
            assert_keyed_plans(&plans, &format!("the {kind}"));
        }
    });
}

/// Task 4.3 fix round 2 (review N2): `force_delete_owned_by` re-reads each row's parent with its lock
/// by key and refuses a row repointed since its plain read. Forced: a side transaction repoints one of
/// graph G's references to graph H with raw SQL and holds the row; the delete of G's references reads
/// the keys plainly (the snapshot still says G), queues on the row lock, the side commits, the locking
/// read sees H: refused, H's reference kept. Red with the delete by key and no re-check (H's row gone).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_reference_repointed_between_the_read_and_the_lock_is_never_deleted() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::models::{Graph, GraphReference};
    use app::modules::graphs::owner::GraphOwner;
    real_test("repointed_reference", 2, async |w| {
        let ws = w.door(&w.ada.user).await;
        let attach = async |number: u64, title: &str, file: &str| {
            let owner = GraphOwner::Issue(Box::new(w.issue(number).clone()));
            ingest(&ws, &owner, &probe_payload(title, file), w.ada.user.id)
                .await
                .expect("a graph")
        };
        let g = attach(1, "g", "src/G.php").await;
        let h = attach(2, "h", "src/H.php").await;
        let moved = GraphReference::query()
            .filter(GraphReference::graph_id.eq(g.id))
            .order_by(GraphReference::id)
            .first()
            .await
            .expect("a read")
            .expect("a reference of G");
        let (moved_tx, moved_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            db::query!("UPDATE graph_references SET graph_id = {h.id} WHERE id = {moved.id}")
                .update()
                .await?;
            let _ = moved_tx.send(());
            let _ = release_rx.await;
            Ok(())
        });
        let delete = async {
            moved_rx.await.expect("the side repointed the reference");
            db::transaction(async |_| {
                let g = ws.lock(&g).await?;
                ws.force_delete_owned_by::<GraphReference, Graph>(&g, GraphReference::graph_id)
                    .await
            })
            .await
        };
        let control = async {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.requesting_table == "graph_references")
            {
                assert!(
                    Instant::now() < deadline,
                    "the delete never queued on the repointed row"
                );
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = release_tx.send(());
        };
        let (side, deleted, ()) = tokio::join!(Box::pin(side), delete, control);
        side.expect("the side transaction");
        eprintln!("[real_server] repointed_reference: the delete after the repoint: {deleted:?}");
        let error = deleted.expect_err("a row now under H is refused, not deleted");
        assert_eq!(
            error.downcast_ref::<app::core::workspace::WorkspaceViolation>(),
            Some(&app::core::workspace::WorkspaceViolation::OutsideWorkspace),
            "{error}"
        );
        let kept = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM graph_references WHERE id = {}",
                moved.id
            )))
            .await;
        assert_eq!(kept, 1, "H's reference stays");
    });
}
// ---- end Phase 4 task 3 ----

// ---- Phase 4 task 5 ----

/// The statement `sql_text` with each `?` replaced by what `value` answers for the text before it,
/// then `EXPLAIN`ed: `(key, access type)` of every plan row on `table`.
async fn explained_plans(
    sql_text: &str,
    table: &str,
    mut value: impl FnMut(&str) -> String,
) -> Vec<(Option<String>, String)> {
    let mut inlined = String::new();
    for (n, part) in sql_text.split('?').enumerate() {
        if n > 0 {
            let before = inlined.to_lowercase();
            inlined.push_str(&value(&before));
        }
        inlined.push_str(part);
    }
    let plan = db::default_connection()
        .expect("a connection")
        .query(sql(format!("EXPLAIN {inlined}")))
        .select()
        .await
        .expect("EXPLAIN");
    plan.iter()
        .filter(|row| row.try_get::<String>("table").ok().as_deref() == Some(table))
        .map(|row| {
            (
                row.try_get::<Option<String>>("key").expect("key"),
                row.try_get::<Option<String>>("type").expect("type").unwrap_or_default(),
            )
        })
        .collect()
}

/// Panics unless `plans` is not empty and every row is served by the primary key with a point or
/// range access (`const`, `eq_ref`, `range`). A full scan of the primary key (`index`) also names
/// `PRIMARY` as its key, and InnoDB locks every row such a scan reads (Task 4.7 fix round 1, I3):
/// the key alone cannot tell them apart.
fn assert_keyed_plans(plans: &[(Option<String>, String)], what: &str) {
    assert!(!plans.is_empty(), "{what}: no plan row");
    for (key, access) in plans {
        assert!(
            key.as_deref() == Some("PRIMARY") && matches!(access.as_str(), "const" | "eq_ref" | "range"),
            "{what}: planned with key {key:?}, access `{access}` ({plans:?})"
        );
    }
}

/// 300 nodes of the workspace `workspace_id` keyed `<prefix>:<n>`, written with raw SQL.
async fn many_nodes(workspace_id: u64, prefix: &str) {
    for n in 0..300 {
        let key = format!("{prefix}:{n}");
        let hash = hex::encode(Sha256::digest(key.as_bytes()));
        db::query!(
            "INSERT INTO graph_nodes (workspace_id, `key`, key_hash, kind, repo, created_at, updated_at) \
             VALUES ({workspace_id}, {key}, {hash}, 'file', 'x', NOW(), NOW())"
        )
        .update()
        .await
        .expect("a node");
    }
}

/// Review 4.4 m1: `graphs-get` reads the nodes its references and edges name with one read per
/// subquery, each served by the primary key of `graph_nodes` (`EXPLAIN` of the statements as sent,
/// for a 3-node graph in a workspace of 300 more nodes beside another workspace's 300). Red with
/// the three subqueries joined by `OR` in one read: the plan walked the workspace's nodes.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_graph_detail_reads_its_nodes_by_primary_key() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::owner::GraphOwner;
    use app::modules::graphs::read::graph_detail;
    real_test("graph_detail_plans", 1, async |w| {
        let ws = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        many_nodes(workspace_b.id, "b").await;
        many_nodes(w.workspace.id, "a").await;
        let owner = GraphOwner::Issue(Box::new(w.issue(1).clone()));
        let graph = ingest(&ws, &owner, &probe_payload("detail", "src/D.php"), w.ada.user.id)
            .await
            .expect("A's graph");
        db::query!("ANALYZE TABLE graph_nodes, graph_references, graph_edges, graphs")
            .select()
            .await
            .expect("statistics");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = std::sync::Arc::clone(&captured);
        db::manager().before_executing(move |query| {
            if query.sql.to_lowercase().starts_with("select") && query.sql.contains("from `graph_nodes`") {
                sink.lock().unwrap().push(query.sql.clone());
            }
            Ok(())
        });
        let detail = graph_detail(&ws, &graph).await.expect("the detail");
        assert_eq!(detail.references.len(), 3, "file, class, function");
        let statements = std::mem::take(&mut *captured.lock().unwrap());
        assert!(!statements.is_empty());
        for statement in statements {
            let plans = explained_plans(&statement, "graph_nodes", |before| {
                if before.ends_with("`workspace_id` = ") {
                    w.workspace.id.to_string()
                } else if before.ends_with("`graph_id` = ") {
                    graph.id.to_string()
                } else {
                    panic!("an unexpected placeholder after {before}")
                }
            })
            .await;
            eprintln!("[real_server] graph_detail_plans: {plans:?} for {statement}");
            assert_keyed_plans(&plans, "the node read");
        }
    });
}

/// Task 4.5 (review 4.4, carried m1): `lock_all`'s per-chunk lock, as the door sends it, is served
/// by the primary key (`EXPLAIN`), for three nodes of a workspace that holds 300 more, beside another
/// workspace's 300: record locks on the rows named only, never a range of the workspace's index.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_node_lock_sweep_uses_the_primary_key() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::models::GraphNode;
    use app::modules::graphs::owner::GraphOwner;
    real_test("graph_lock_plans", 1, async |w| {
        let ws = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        many_nodes(workspace_b.id, "b").await;
        many_nodes(w.workspace.id, "a").await;
        let owner = GraphOwner::Issue(Box::new(w.issue(1).clone()));
        ingest(&ws, &owner, &probe_payload("locks", "src/L.php"), w.ada.user.id)
            .await
            .expect("A's graph");
        let nodes: Vec<u64> = GraphNode::query()
            .filter(GraphNode::workspace_id.eq(w.workspace.id) & GraphNode::repo.eq("acme"))
            .order_by(GraphNode::id)
            .pluck(GraphNode::id)
            .await
            .expect("the graph's nodes");
        assert_eq!(nodes.len(), 3);
        db::query!("ANALYZE TABLE graph_nodes")
            .select()
            .await
            .expect("statistics");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = std::sync::Arc::clone(&captured);
        db::manager().before_executing(move |query| {
            let sql = query.sql.to_lowercase();
            if sql.contains("from `graph_nodes`") && sql.contains("for update") {
                sink.lock().unwrap().push(query.sql.clone());
            }
            Ok(())
        });
        let rolled_back: laravel::Result<()> = db::transaction(async |_| {
            assert_eq!(ws.lock_all::<GraphNode>(&nodes).await?, 3);
            Err(laravel::Error::msg("roll back"))
        })
        .await;
        assert!(rolled_back.is_err());
        let statements = std::mem::take(&mut *captured.lock().unwrap());
        assert_eq!(statements.len(), 1, "{statements:#?}");
        let mut ids = nodes.iter();
        let plans = explained_plans(&statements[0], "graph_nodes", |before| {
            if before.ends_with("`workspace_id` = ") {
                w.workspace.id.to_string()
            } else {
                ids.next().expect("one id per key placeholder").to_string()
            }
        })
        .await;
        eprintln!("[real_server] graph_lock_plans: the sweep's plan uses {plans:?}");
        assert_keyed_plans(&plans, "the sweep");
    });
}

/// Review 4.4 m4: a `graphs-delete` that queues on the graph's row lock while another delete of
/// the same graph commits answers `Graph {id} not found.` and writes nothing. Forced: a side
/// transaction locks the graph and deletes it through the door, and holds; the tool call (through
/// the real server) queues on the graph row; the side commits; the call's locking read finds no row.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_graph_delete_queued_behind_a_committing_delete_answers_not_found() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::lifecycle::delete_graphs;
    use app::modules::graphs::owner::GraphOwner;
    real_test("graph_delete_queued", 1, async |w| {
        let ws = w.door(&w.ada.user).await;
        let owner = GraphOwner::Issue(Box::new(w.issue(1).clone()));
        let graph = ingest(&ws, &owner, &probe_payload("doomed", "src/Doomed.php"), w.ada.user.id)
            .await
            .expect("A's graph");
        let (held_tx, held_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            ws.lock(&graph).await?;
            let deleted = delete_graphs(&ws, &[graph.id]).await?;
            let _ = held_tx.send(());
            let _ = release_rx.await;
            Ok(deleted)
        });
        let second = async {
            held_rx.await.expect("the side deleted and holds");
            w.tool(&w.ada, "graphs-delete", json!({ "id": graph.id, "confirm": true }))
                .await
        };
        let control = async {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !current_lock_waits()
                .await
                .iter()
                .any(|wait| wait.requesting_table == "graphs")
            {
                assert!(Instant::now() < deadline, "the second delete never queued on the graph");
                laravel::task::sleep(Duration::from_millis(10)).await;
            }
            let _ = release_tx.send(());
        };
        let (side, answer, ()) = tokio::join!(Box::pin(side), second, control);
        assert_eq!(side.expect("the side transaction"), 1);
        eprintln!("[real_server] graph_delete_queued: the queued delete answered {answer:?}");
        match answer {
            Answer::Refused(text) => assert_eq!(text, format!("Graph {} not found.", graph.id)),
            other => panic!("expected the not-found text, got {other:?}"),
        }
        let left = w
            .count(sql(format!("SELECT COUNT(*) FROM graphs WHERE id = {}", graph.id)))
            .await;
        assert_eq!(left, 0);
    });
}
// ---- end Phase 4 task 5 ----

// ---- Phase 4 task 7 ----
//
// Graph writes against the real server (brief 4.7). Each probe prints its statuses histogram, the
// whole-server InnoDB deadlock, lock-wait-timeout and row-lock-wait deltas and, where it says so,
// the row lock waits sampled from `performance_schema.data_lock_waits` (`blocking <- requesting`,
// index and mode only). The counters cover the whole MySQL server: exact on CI's own service,
// approximate on a shared one; the probes print them and assert on rows and answers.

impl World {
    /// A same-origin `GET` asking for JSON from `web`'s browser; the status and the body.
    async fn web_get(&self, web: &Web, path: &str) -> (u16, String) {
        let response = self
            .http
            .get(format!("{}{path}", self.base))
            .header("accept", "application/json")
            .header("sec-fetch-site", "same-origin")
            .header("cookie", &web.cookie)
            .timeout(Duration::from_secs(240))
            .send()
            .await;
        match response {
            Ok(response) => (response.status().as_u16(), response.text().into_owned()),
            Err(error) => (0, error.to_string()),
        }
    }
}

fn get<'a>(w: &'a World, web: &'a Web, path: String) -> Call<'a> {
    Box::pin(async move {
        let (status, body) = w.web_get(web, &path).await;
        Outcome::Web(status, body)
    })
}

/// A web answer of `500` or none at all, or a tool's `-32603` (or any transport failure).
fn failed(outcome: &Outcome) -> bool {
    match outcome {
        Outcome::Web(status, _) => *status == 0 || *status >= 500,
        Outcome::Tool(answer) => answer.is_failure(),
    }
}

/// A reference of the probes' payloads: a class with one function when `class` is given, else a
/// bare file.
fn probe_reference(id: &str, file: &str, class: Option<&str>) -> Value {
    let mut reference = json!({
        "id": id, "file": file, "context": "backend", "role": "service", "change": "added",
        "description": "d", "purpose": "p", "summary": "s", "functions": [],
    });
    if let Some(class) = class {
        reference["namespace"] = json!("App");
        reference["class"] = json!(class);
        reference["class_type"] = json!("class");
        reference["functions"] =
            json!([{ "name": "run", "signature": "run()", "visibility": "public", "summary": "s" }]);
    }
    reference
}

/// `graphs-attach` arguments: `owner` of `owner_type`, titled `title`, with these references and edges.
fn attach_arguments(owner_type: &str, owner: &str, title: &str, references: Vec<Value>, edges: Vec<Value>) -> Value {
    json!({
        "owner_type": owner_type, "owner": owner, "title": title, "summary": "s", "stage": "planned",
        "repo": "acme", "ref": "main", "references": references, "edges": edges,
    })
}

/// The `graph_references` and `graph_edges` rows whose `graph_id` names no graph (whole database).
async fn orphan_rows(w: &World) -> (i64, i64) {
    let references = w
        .count(sql(
            "SELECT COUNT(*) FROM graph_references r WHERE NOT EXISTS (SELECT 1 FROM graphs g WHERE g.id = r.graph_id)"
                .to_owned(),
        ))
        .await;
    let edges = w
        .count(sql(
            "SELECT COUNT(*) FROM graph_edges e WHERE NOT EXISTS (SELECT 1 FROM graphs g WHERE g.id = e.graph_id)"
                .to_owned(),
        ))
        .await;
    (references, edges)
}

/// The node keys a graph references, in byte order.
async fn referenced_keys(graph_id: u64) -> Vec<String> {
    let mut keys: Vec<String> = db::query!(
        "SELECT n.`key` AS k FROM graph_references r JOIN graph_nodes n ON n.id = r.graph_node_id
         WHERE r.graph_id = {graph_id}"
    )
    .select()
    .await
    .expect("the referenced keys")
    .into_iter()
    .map(|row| row.try_get::<String>("k").expect("k"))
    .collect();
    keys.sort();
    keys
}

/// `(id, version)` of every graph of an owner titled `title`.
async fn graphs_titled(owner_type: &str, owner_id: u64, title: &str) -> Vec<(u64, u64)> {
    db::query!(
        "SELECT id, version FROM graphs WHERE owner_type = {owner_type} AND owner_id = {owner_id} AND title = {title}"
    )
    .select()
    .await
    .expect("the graphs")
    .into_iter()
    .map(|row| {
        (
            row.try_get::<u64>("id").expect("id"),
            u64::from(row.try_get::<u32>("version").expect("version")),
        )
    })
    .collect()
}

/// `(id, version)` of a successful `graphs-attach`.
fn attached(outcome: &Outcome) -> Option<(u64, u64)> {
    match outcome {
        Outcome::Tool(Answer::Done(value)) => Some((value["id"].as_u64()?, value["version"].as_u64()?)),
        _ => None,
    }
}

/// `call`, counting its answer in `answered` once it arrives.
fn counted<'a>(answered: &'a std::cell::Cell<u64>, call: Call<'a>) -> Call<'a> {
    Box::pin(async move {
        let outcome = call.await;
        answered.set(answered.get() + 1);
        outcome
    })
}

/// Returns once `answered` reaches `count`: a racing write sent after that many attaches answered
/// meets the queue at another point each round.
async fn after_answers(answered: &std::cell::Cell<u64>, count: u64) {
    while answered.get() < count {
        laravel::task::sleep(Duration::from_millis(2)).await;
    }
}

const SHARED_KEYS: usize = 50;
const SHARING_ATTACHES: u64 = 20;
const SHARING_ROUNDS: u64 = 3;

/// The payload of attach `n` of `round`: its own class `Own{n}` (file, class, function) and the same
/// fifty new files `src/r{round}/Shared{k}.php` every attach of the round names, with an edge from
/// its function to each: 53 references and 50 edges.
fn sharing_arguments(issue: &Issue, round: u64, n: u64) -> Value {
    let mut references = vec![probe_reference(
        "own",
        &format!("src/r{round}/Own{n}.php"),
        Some(&format!("Own{n}")),
    )];
    let mut edges = Vec::new();
    for k in 0..SHARED_KEYS {
        references.push(probe_reference(
            &format!("s{k}"),
            &format!("src/r{round}/Shared{k}.php"),
            None,
        ));
        edges.push(json!({ "from": "own#run", "to": format!("s{k}"), "relation": "calls" }));
    }
    attach_arguments(
        "issue",
        &identifier(issue),
        &format!("sharing {round}"),
        references,
        edges,
    )
}

/// Brief items 1 and 5. Twenty `graphs-attach` at once on twenty issues, each naming the same fifty
/// NEW canonical keys plus its own class; three rounds, each with fresh keys. Every call succeeds;
/// each shared key has exactly one `graph_nodes` row; each graph has its 53 references and 50 edges.
/// The first insert of a shared key is raced by all twenty: a loser's duplicate key is an
/// `IngestConflict` and its whole root runs again with a fresh view (D83, `retrying_conflicts`), as
/// after a deadlock. Red with the conflict rerun disabled (scratch run): duplicate-key `-32603`s.
/// Alongside every round (item 5) a reader loop sends, five at a time until the round ends,
/// `GET /graphs/map`, `GET /graphs/{id}`, `graphs-map` `neighbors` (a shared key of this round) and
/// `hotspots`, and `graphs-impact` (a graph of the previous round): never a `500` or `-32603`.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn attaches_sharing_fifty_new_nodes_never_fail_and_reads_alongside_never_fail() {
    real_test("graph_sharing", SHARING_ROUNDS * SHARING_ATTACHES + 1, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let seed_issue = w.issue(SHARING_ROUNDS * SHARING_ATTACHES + 1);
        let seed = w
            .tool(
                &w.ada,
                "graphs-attach",
                attach_arguments(
                    "issue",
                    &identifier(seed_issue),
                    "seed",
                    vec![probe_reference("seed", "src/seed/Seed.php", Some("Seed"))],
                    vec![],
                ),
            )
            .await;
        let mut read_graph = seed.done()["id"].as_u64().expect("the seed graph");
        let before = w.lock_errors().await;
        let duplicates_before = errors_raised(DUPLICATE_ENTRY).await;
        let mut histogram = BTreeMap::new();
        let mut reads_histogram = BTreeMap::new();
        let mut sampled: BTreeMap<String, usize> = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        let mut round_times = Vec::new();
        for round in 0..SHARING_ROUNDS {
            let reader = w.new_member().await;
            let issues: Vec<&Issue> = (1..=SHARING_ATTACHES)
                .map(|n| w.issue(round * SHARING_ATTACHES + n))
                .collect();
            let calls: Vec<Call<'_>> = issues
                .iter()
                .zip(0..)
                .map(|(issue, n)| call(w, &w.ada, "graphs-attach", sharing_arguments(issue, round, n)))
                .collect();
            let neighbour = format!("acme:src/r{round}/Shared0.php");
            let done = std::cell::Cell::new(false);
            let started = Instant::now();
            let batch = async {
                let outcomes = at_once(calls).await;
                done.set(true);
                outcomes
            };
            let reads = async {
                let mut outcomes = Vec::new();
                while !done.get() {
                    outcomes.extend(
                        at_once(vec![
                            get(w, &web, "/graphs/map".to_owned()),
                            get(w, &web, format!("/graphs/{read_graph}")),
                            call(
                                w,
                                &reader,
                                "graphs-map",
                                json!({ "mode": "neighbors", "key": neighbour, "depth": 2 }),
                            ),
                            call(w, &reader, "graphs-map", json!({ "mode": "hotspots" })),
                            call(
                                w,
                                &reader,
                                "graphs-impact",
                                json!({ "graph_id": read_graph, "depth": 3 }),
                            ),
                        ])
                        .await,
                    );
                }
                outcomes
            };
            let (outcomes, reads, waits) = tokio::join!(batch, reads, sample_lock_waits(&done));
            round_times.push(started.elapsed().as_secs_f64());
            tally(&mut histogram, &outcomes);
            tally(&mut reads_histogram, &reads);
            for (label, n) in waits {
                *sampled.entry(label).or_default() += n;
            }
            failures.extend(
                reads
                    .iter()
                    .filter(|outcome| failed(outcome))
                    .map(|outcome| format!("round {round}, a read: {outcome:?}")),
            );
            let mut graphs = Vec::new();
            for (outcome, issue) in outcomes.iter().zip(&issues) {
                match attached(outcome) {
                    Some((id, 1)) => graphs.push(id),
                    _ => failures.push(format!("round {round}, {}: {outcome:?}", identifier(issue))),
                }
            }
            let pattern = format!("acme:src/r{round}/Shared%");
            let shared = db::query!(
                "SELECT COUNT(*) AS n, COUNT(DISTINCT `key`) AS d FROM graph_nodes
                 WHERE workspace_id = {w.workspace.id} AND `key` LIKE {pattern}"
            )
            .select_one()
            .await
            .expect("the shared nodes")
            .expect("a row");
            let (rows, distinct) = (
                shared.try_get::<i64>("n").expect("n"),
                shared.try_get::<i64>("d").expect("d"),
            );
            if (rows, distinct) != (SHARED_KEYS as i64, SHARED_KEYS as i64) {
                failures.push(format!(
                    "round {round}: {rows} shared node rows, {distinct} distinct keys"
                ));
            }
            for id in &graphs {
                let references = w
                    .count(sql(format!(
                        "SELECT COUNT(*) FROM graph_references WHERE graph_id = {id}"
                    )))
                    .await;
                let edges = w
                    .count(sql(format!("SELECT COUNT(*) FROM graph_edges WHERE graph_id = {id}")))
                    .await;
                if (references, edges) != (SHARED_KEYS as i64 + 3, SHARED_KEYS as i64) {
                    failures.push(format!(
                        "round {round}, graph {id}: {references} references, {edges} edges"
                    ));
                }
            }
            if let Some(first) = graphs.first() {
                read_graph = *first;
            }
        }
        let seen = w.lock_errors().await - before;
        let duplicates = errors_raised(DUPLICATE_ENTRY).await - duplicates_before;
        print_histogram("graph_sharing (attaches)", &histogram);
        print_histogram("graph_sharing (reads)", &reads_histogram);
        eprintln!(
            "[real_server] graph_sharing: {} failed; rounds {round_times:.2?} s; whole-server: deadlocks {}, \
             lock wait timeouts {}, row lock waits {}, duplicate-key errors raised {duplicates}",
            failures.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        eprintln!("[real_server] graph_sharing: sampled waits (blocking <- requesting): {sampled:#?}");
        assert!(failures.is_empty(), "{failures:#?}");
    });
}

const SAME_TITLE_ATTACHES: u64 = 10;

/// Brief item 2. Ten `graphs-attach` at once of one title to one owner, each payload naming its own
/// file (`src/t{round}/T{k}.php`: three references); one round per owner type (an issue, a project, a
/// milestone). One `graphs` row with `version` 10; the ten answers carry versions 1..=10; the graph's
/// references are exactly those of the payload whose answer is version 10 (the last committed); no
/// failure. The owner row, locked first in the ingest root, queues the ten. Red with that lock
/// removed (scratch run).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn same_title_attaches_to_one_owner_keep_one_graph_at_version_ten() {
    use app::modules::graphs::models::{OWNER_ISSUE, OWNER_MILESTONE, OWNER_PROJECT};
    real_test("graph_same_title", 1, async |w| {
        let project = w.project("same-title").await;
        let milestone = milestone_of(&project, "M").await;
        let owners = [
            ("issue", identifier(w.issue(1)), None, OWNER_ISSUE, w.issue(1).id),
            ("project", project.slug.clone(), None, OWNER_PROJECT, project.id),
            (
                "milestone",
                milestone.id.to_string(),
                Some(project.slug.clone()),
                OWNER_MILESTONE,
                milestone.id,
            ),
        ];
        let before = w.lock_errors().await;
        let duplicates_before = errors_raised(DUPLICATE_ENTRY).await;
        let mut histogram = BTreeMap::new();
        let mut sampled: BTreeMap<String, usize> = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        for (round, (kind, owner, slug, owner_type, owner_id)) in owners.iter().enumerate() {
            let title = format!("same {round}");
            let calls: Vec<Call<'_>> = (0..SAME_TITLE_ATTACHES)
                .map(|k| {
                    let mut arguments = attach_arguments(
                        kind,
                        owner,
                        &title,
                        vec![probe_reference(
                            "t",
                            &format!("src/t{round}/T{k}.php"),
                            Some(&format!("T{k}")),
                        )],
                        vec![],
                    );
                    if let Some(slug) = slug {
                        arguments["project_slug"] = json!(slug);
                    }
                    call(w, &w.ada, "graphs-attach", arguments)
                })
                .collect();
            let done = std::cell::Cell::new(false);
            let batch = async {
                let outcomes = at_once(calls).await;
                done.set(true);
                outcomes
            };
            let (outcomes, waits) = tokio::join!(batch, sample_lock_waits(&done));
            tally(&mut histogram, &outcomes);
            for (label, n) in waits {
                *sampled.entry(label).or_default() += n;
            }
            let answers: Vec<Option<(u64, u64)>> = outcomes.iter().map(attached).collect();
            if answers.iter().any(Option::is_none) {
                failures.push(format!("{kind}: {outcomes:?}"));
                continue;
            }
            let mut versions: Vec<u64> = answers.iter().flatten().map(|(_, version)| *version).collect();
            versions.sort_unstable();
            if versions != (1..=SAME_TITLE_ATTACHES).collect::<Vec<_>>() {
                failures.push(format!("{kind}: versions answered {versions:?}"));
            }
            let rows = graphs_titled(owner_type, *owner_id, &title).await;
            let last = answers
                .iter()
                .position(|answer| answer.is_some_and(|(_, version)| version == SAME_TITLE_ATTACHES));
            match (rows.as_slice(), last) {
                ([(id, version)], Some(k)) if *version == SAME_TITLE_ATTACHES => {
                    let keys = referenced_keys(*id).await;
                    let expected = vec![
                        format!("acme:src/t{round}/T{k}.php"),
                        format!("acme:src/t{round}/T{k}.php#T{k}"),
                        format!("acme:src/t{round}/T{k}.php#T{k}::run"),
                    ];
                    if keys != expected {
                        failures.push(format!(
                            "{kind}: the graph references {keys:?}, the last payload was {k}"
                        ));
                    }
                }
                _ => failures.push(format!("{kind}: graphs {rows:?}, version 10 answered by {last:?}")),
            }
        }
        let seen = w.lock_errors().await - before;
        let duplicates = errors_raised(DUPLICATE_ENTRY).await - duplicates_before;
        print_histogram("graph_same_title", &histogram);
        eprintln!(
            "[real_server] graph_same_title: {} failed; whole-server: deadlocks {}, lock wait timeouts {}, \
             row lock waits {}, duplicate-key errors raised {duplicates}",
            failures.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        eprintln!("[real_server] graph_same_title: sampled waits (blocking <- requesting): {sampled:#?}");
        assert!(failures.is_empty(), "{failures:#?}");
    });
}

const CONTESTED_ROUNDS: u64 = 5;

/// Brief item 3. `graphs-delete` (`confirm: true`) racing ten re-attaches of the same graph (one
/// issue, one title; each payload its own class plus a shared `src/Common.php`, joined by an edge),
/// five rounds, the delete sent once `round` attaches have answered (so it meets the queue at a
/// different point each round, behind an attach holding the graph included). Never a `-32603`: the
/// delete answers (or finds the graph gone) and every attach answers. At the end there is no graph or one, consistent with the answers: the attaches that
/// answered the old id carry versions 2..=k+1, those that answered a new id 1..=n, the survivor is
/// that new graph at version n with the references and the edge of the payload answered n; and no
/// `graph_references` or `graph_edges` row of the whole database points at a missing graph. Red with
/// a graph deleted between the attach's plain read and its lock answered as an error instead of
/// created again (scratch run: `-32603`).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_graph_delete_racing_re_attaches_leaves_a_consistent_graph_or_none() {
    use app::modules::graphs::models::OWNER_ISSUE;
    real_test("graph_delete_race", 1, async |w| {
        let issue = w.issue(1);
        let payload = |title: &str, k: u64| {
            attach_arguments(
                "issue",
                &identifier(issue),
                title,
                vec![
                    probe_reference("own", &format!("src/c/C{k}.php"), Some(&format!("C{k}"))),
                    probe_reference("common", "src/Common.php", None),
                ],
                vec![json!({ "from": "own#run", "to": "common", "relation": "calls" })],
            )
        };
        let before = w.lock_errors().await;
        let mut histogram = BTreeMap::new();
        let mut sampled: BTreeMap<String, usize> = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        let mut ends: BTreeMap<String, usize> = BTreeMap::new();
        for round in 0..CONTESTED_ROUNDS {
            let title = format!("contested {round}");
            let first = attached(&Outcome::Tool(
                w.tool(&w.ada, "graphs-attach", payload(&title, 99)).await,
            ))
            .expect("the first attach")
            .0;
            // Round r sends the delete once r attaches have answered (round 0: with them), so the
            // delete meets the queue at different points: before every attach, and behind one that
            // holds the graph.
            let answered = std::cell::Cell::new(0_u64);
            let answered = &answered;
            let mut calls: Vec<Call<'_>> = (0..10)
                .map(|k| counted(answered, call(w, &w.ada, "graphs-attach", payload(&title, k))))
                .collect();
            calls.insert(
                5,
                Box::pin(async move {
                    after_answers(answered, round).await;
                    Outcome::Tool(
                        w.tool(&w.ada, "graphs-delete", json!({ "id": first, "confirm": true }))
                            .await,
                    )
                }),
            );
            let done = std::cell::Cell::new(false);
            let batch = async {
                let outcomes = at_once(calls).await;
                done.set(true);
                outcomes
            };
            let (mut outcomes, waits) = tokio::join!(batch, sample_lock_waits(&done));
            tally(&mut histogram, &outcomes);
            for (label, n) in waits {
                *sampled.entry(label).or_default() += n;
            }
            let delete = outcomes.remove(5);
            let deleted = matches!(delete, Outcome::Tool(Answer::Done(_)));
            match &delete {
                Outcome::Tool(Answer::Done(_)) => {}
                Outcome::Tool(Answer::Refused(text)) if *text == format!("Graph {first} not found.") => {}
                other => failures.push(format!("round {round}, the delete: {other:?}")),
            }
            let answers: Vec<Option<(u64, u64)>> = outcomes.iter().map(attached).collect();
            if answers.iter().any(Option::is_none) {
                failures.push(format!("round {round}: {outcomes:?}"));
                continue;
            }
            // Graph id → (version, payload) of every attach that answered it.
            let mut by_id: BTreeMap<u64, Vec<(u64, u64)>> = BTreeMap::new();
            for ((id, version), k) in answers.iter().flatten().zip(0..) {
                by_id.entry(*id).or_default().push((*version, k));
            }
            let sorted_versions = |answered: &[(u64, u64)]| {
                let mut versions: Vec<u64> = answered.iter().map(|(version, _)| *version).collect();
                versions.sort_unstable();
                versions
            };
            let old = by_id
                .get(&first)
                .map_or_else(Vec::new, |answered| sorted_versions(answered));
            let old_count = old.len() as u64;
            if old != (2..=old_count + 1).collect::<Vec<_>>() {
                failures.push(format!("round {round}: the old graph's versions {old:?}"));
            }
            let new: Vec<(&u64, &Vec<(u64, u64)>)> = by_id.iter().filter(|(id, _)| **id != first).collect();
            let rows = graphs_titled(OWNER_ISSUE, issue.id, &title).await;
            match (new.as_slice(), rows.as_slice()) {
                ([], []) if deleted => {
                    *ends
                        .entry("no graph: the delete committed last".to_owned())
                        .or_default() += 1;
                }
                ([(new_id, answered)], [(id, version)]) if *new_id == id && deleted => {
                    let versions = sorted_versions(answered);
                    let n = versions.len() as u64;
                    let k = answered.iter().find(|(version, _)| *version == n).map(|(_, k)| *k);
                    match k {
                        Some(k) if versions == (1..=n).collect::<Vec<_>>() && *version == n => {
                            let keys = referenced_keys(*id).await;
                            let expected = vec![
                                "acme:src/Common.php".to_owned(),
                                format!("acme:src/c/C{k}.php"),
                                format!("acme:src/c/C{k}.php#C{k}"),
                                format!("acme:src/c/C{k}.php#C{k}::run"),
                            ];
                            let edges = w
                                .count(sql(format!("SELECT COUNT(*) FROM graph_edges WHERE graph_id = {id}")))
                                .await;
                            if keys != expected || edges != 1 {
                                failures.push(format!(
                                    "round {round}: references {keys:?}, edges {edges}, last payload {k}"
                                ));
                            }
                            *ends
                                .entry(format!("recreated: {old_count} before the delete, {n} after"))
                                .or_default() += 1;
                        }
                        _ => failures.push(format!(
                            "round {round}: the new graph at {version}, answers {versions:?}"
                        )),
                    }
                }
                other => failures.push(format!("round {round}: answers {by_id:?}, graphs {other:?}")),
            }
            let orphans = orphan_rows(w).await;
            if orphans != (0, 0) {
                failures.push(format!("round {round}: orphan references and edges {orphans:?}"));
            }
        }
        let seen = w.lock_errors().await - before;
        print_histogram("graph_delete_race", &histogram);
        eprintln!(
            "[real_server] graph_delete_race: {} failed; ends {ends:?}; whole-server: deadlocks {}, \
             lock wait timeouts {}, row lock waits {}",
            failures.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        eprintln!("[real_server] graph_delete_race: sampled waits (blocking <- requesting): {sampled:#?}");
        assert!(failures.is_empty(), "{failures:#?}");
    });
}

/// Graphs whose milestone or project owner row no longer exists (whole database).
async fn graphs_without_their_owner() -> i64 {
    use app::modules::graphs::models::{OWNER_MILESTONE, OWNER_PROJECT};
    db::query!(
        "SELECT COUNT(*) FROM graphs g WHERE
             (g.owner_type = {OWNER_MILESTONE} AND NOT EXISTS (SELECT 1 FROM project_milestones m WHERE m.id = g.owner_id))
          OR (g.owner_type = {OWNER_PROJECT} AND NOT EXISTS (SELECT 1 FROM projects p WHERE p.id = g.owner_id))"
    )
    .scalar::<i64>()
    .await
    .expect("the owner check")
    .unwrap_or(0)
}

const OWNER_END_ROUNDS: u64 = 3;

/// Attaches queued before and after the owner's trash. Four, not the five the review named: the
/// queued requests each hold one of the server's pooled connections (ten by default), and four, the
/// trash and four more leave one for the requests' other statements.
const QUEUED: u64 = 4;

/// Waits (10 s at most) until `count` transactions wait for a lock the connection with thread id
/// `thread` holds.
async fn until_waiters_on(thread: u64, count: i64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let outside = db::default_connection().expect("a connection").outside_transaction();
        let waiting = db::query!(
            outside,
            "SELECT COUNT(DISTINCT REQUESTING_ENGINE_TRANSACTION_ID) FROM performance_schema.data_lock_waits
             WHERE BLOCKING_THREAD_ID = {thread}"
        )
        .scalar::<i64>()
        .await
        .expect("performance_schema.data_lock_waits")
        .unwrap_or(0);
        if waiting >= count {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{waiting} of {count} waiters on thread {thread} after 10 s"
        );
        laravel::task::sleep(Duration::from_millis(10)).await;
    }
}

/// Brief item 4's forced interleave (fix round 1, I1). A side transaction holds the owner row
/// (`hold`, a `SELECT … FOR UPDATE` by key); `early` is sent and every call queues on that row;
/// then `end` (the owner's trash), which queues behind them; then `late`, which resolved the owner
/// while it was live and queues behind the trash; then the side commits. Since MySQL 8.0.20 InnoDB
/// grants a lock by the waiters' schedule weight (CATS), ties in arrival order; every waiter here is
/// blocked by the side alone, so the weights tie and the grants follow arrival order: the early
/// calls commit first, then the trash, then the late ones meet a trashed owner. A change that gives
/// one waiter more weight (a late attach holding a lock someone else waits on) would make the probe
/// fail red, never pass vacuously. `after_end` runs as soon as `end` answers, before the late calls are let go any further
/// than their queue (it reads what the trash left). Returns the answers of the three groups.
async fn owner_end_interleave<'a, T>(
    hold: AssertSqlSafe<String>,
    early: Vec<Call<'a>>,
    end: Call<'a>,
    after_end: impl AsyncFnOnce() -> T,
    late: Vec<Call<'a>>,
) -> (Vec<Outcome>, (Outcome, T), Vec<Outcome>) {
    let (early_count, late_count) = (early.len() as i64, late.len() as i64);
    let stage = std::cell::Cell::new(0_u8);
    let (thread_tx, thread_rx) = tokio::sync::oneshot::channel::<u64>();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let side = db::transaction(async |_| {
        let thread = this_thread().await;
        db::default_connection()?.query(hold).select().await?;
        let _ = thread_tx.send(thread);
        let _ = release_rx.await;
        Ok(())
    });
    let at = |wanted: u8| {
        let stage = &stage;
        async move {
            while stage.get() < wanted {
                laravel::task::sleep(Duration::from_millis(2)).await;
            }
        }
    };
    let control = async {
        let thread = thread_rx.await.expect("the side holds the owner");
        stage.set(1);
        until_waiters_on(thread, early_count).await;
        stage.set(2);
        until_waiters_on(thread, early_count + 1).await;
        stage.set(3);
        until_waiters_on(thread, early_count + 1 + late_count).await;
        let _ = release_tx.send(());
    };
    let early = async {
        at(1).await;
        at_once(early).await
    };
    let end = async {
        at(2).await;
        let outcome = end.await;
        (outcome, after_end().await)
    };
    let late = async {
        at(3).await;
        at_once(late).await
    };
    let (side, (), early, end, late) = tokio::join!(Box::pin(side), control, early, end, late);
    side.expect("the side transaction");
    (early, end, late)
}

/// Brief item 4, first half (D68; fix round 1, I1 and I2). Per round a project with a milestone; the
/// project's row held by a side transaction; four (`QUEUED`) `graphs-attach` of one title to the milestone queue
/// on it, then the web trash of the project (`DELETE /projects/{slug}`), then four more attaches that
/// resolved the milestone while it was live; the side commits. The early attaches answer
/// versions 1..=4; the trash answers `302`, and the graph's version read right after it is 4; the
/// late attaches answer `Milestone {id} not found.` (never a `done` above that version: a late
/// write). Then the force delete (`DELETE /projects/{slug}/force`) answers `302` and takes the
/// milestone's graph: none is left, and no graph of the database has its milestone or project gone.
/// Red (Task 4.7 fix round 1, Red 1, scratch run): with `GraphOwner::lock` accepting a gone owner
/// instead of answering `OwnerGone`, every late attach wrote (versions 5..8 above 4). With the owner
/// lock removed from the ingest root instead (Red 2) the probe fails at the queue wait, a weaker red.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn milestone_attaches_queued_around_a_project_trash_then_force_delete_leave_no_orphan() {
    use app::modules::graphs::models::OWNER_MILESTONE;
    real_test("graph_force_delete_race", 0, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let before = w.lock_errors().await;
        let mut histogram = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        for round in 0..OWNER_END_ROUNDS {
            let project = w.project(&format!("ending-{round}")).await;
            let milestone = milestone_of(&project, "M").await;
            let attach = |k: u64| {
                call(
                    w,
                    &w.ada,
                    "graphs-attach",
                    attach_arguments(
                        "milestone",
                        &milestone.id.to_string(),
                        "ending",
                        vec![probe_reference("m", &format!("src/m{round}/M{k}.php"), Some("M"))],
                        vec![],
                    ),
                )
            };
            let slug = project.slug.clone();
            let (early, (trashed, version_at_trash), late) = owner_end_interleave(
                sql(format!("SELECT id FROM projects WHERE id = {} FOR UPDATE", project.id)),
                (0..QUEUED).map(attach).collect(),
                delete(w, &web, format!("/projects/{slug}")),
                async || {
                    graphs_titled(OWNER_MILESTONE, milestone.id, "ending")
                        .await
                        .first()
                        .map_or(0, |(_, version)| *version)
                },
                (QUEUED..2 * QUEUED).map(attach).collect(),
            )
            .await;
            tally(&mut histogram, &early);
            tally(&mut histogram, std::slice::from_ref(&trashed));
            tally(&mut histogram, &late);
            let mut versions: Vec<u64> = early.iter().filter_map(attached).map(|(_, version)| version).collect();
            versions.sort_unstable();
            if versions != (1..=QUEUED).collect::<Vec<_>>() {
                failures.push(format!("round {round}: the early attaches answered {early:?}"));
            }
            if !matches!(trashed, Outcome::Web(302, _)) || version_at_trash != QUEUED {
                failures.push(format!(
                    "round {round}: the trash {trashed:?}, version then {version_at_trash}"
                ));
            }
            let gone = format!("Milestone {} not found.", milestone.id);
            for outcome in &late {
                match (outcome, attached(outcome)) {
                    (Outcome::Tool(Answer::Refused(text)), None) if *text == gone => {}
                    (_, Some((_, version))) => failures.push(format!(
                        "round {round}: a late write after the trash, version {version} > {version_at_trash}"
                    )),
                    (other, None) => failures.push(format!("round {round}, a late attach: {other:?}")),
                }
            }
            let (forced, body) = w.web_delete(&web, &format!("/projects/{slug}/force")).await;
            tally(&mut histogram, &[Outcome::Web(forced, body.clone())]);
            if forced != 302 {
                failures.push(format!("round {round}, the force delete: {forced} {body}"));
            }
            let left = graphs_titled(OWNER_MILESTONE, milestone.id, "ending").await;
            if !left.is_empty() {
                failures.push(format!("round {round}: graphs of the deleted milestone {left:?}"));
            }
            let orphans = graphs_without_their_owner().await;
            if orphans != 0 {
                failures.push(format!("round {round}: {orphans} graphs whose owner is gone"));
            }
        }
        let seen = w.lock_errors().await - before;
        print_histogram("graph_force_delete_race", &histogram);
        eprintln!(
            "[real_server] graph_force_delete_race: {} failed; whole-server: deadlocks {}, lock wait timeouts {}, \
             row lock waits {}",
            failures.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        assert!(failures.is_empty(), "{failures:#?}");
    });
}

/// Brief item 4, second half (fix round 1, I1 and I2). Per round an issue whose row a side
/// transaction holds; four `graphs-attach` of one title queue on it, then the web trash of the issue
/// (`DELETE /issues/{identifier}`), then four more attaches that resolved the issue while it was
/// live; the side commits. The early ones answer versions 1..=4; the trash answers `302` and the
/// graph's version read right after it is 4; the late ones answer `ENG-n not found.`: a `done` among
/// them, or a final version above 4, is a write after the trash (an ordering check, not a clock one:
/// the timestamps hold whole seconds). The graph of the trashed issue stays (D65). Red as the
/// milestone probe's (Red 1: `GraphOwner::lock` accepting a gone owner, every late attach wrote).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn issue_attaches_queued_around_its_trash_commit_first_or_answer_not_found() {
    use app::modules::graphs::models::OWNER_ISSUE;
    real_test("graph_issue_trash_race", OWNER_END_ROUNDS, async |w| {
        let web = w.web_session(&w.ada.user).await;
        let before = w.lock_errors().await;
        let mut histogram = BTreeMap::new();
        let mut failures: Vec<String> = Vec::new();
        for round in 1..=OWNER_END_ROUNDS {
            let issue = w.issue(round);
            let attach = |k: u64| {
                call(
                    w,
                    &w.ada,
                    "graphs-attach",
                    attach_arguments(
                        "issue",
                        &identifier(issue),
                        "trashed",
                        vec![probe_reference("i", &format!("src/i{round}/I{k}.php"), Some("I"))],
                        vec![],
                    ),
                )
            };
            let (early, (trashed, version_at_trash), late) = owner_end_interleave(
                sql(format!("SELECT id FROM issues WHERE id = {} FOR UPDATE", issue.id)),
                (0..QUEUED).map(attach).collect(),
                delete(w, &web, format!("/issues/{}", identifier(issue))),
                async || {
                    graphs_titled(OWNER_ISSUE, issue.id, "trashed")
                        .await
                        .first()
                        .map_or(0, |(_, version)| *version)
                },
                (QUEUED..2 * QUEUED).map(attach).collect(),
            )
            .await;
            tally(&mut histogram, &early);
            tally(&mut histogram, std::slice::from_ref(&trashed));
            tally(&mut histogram, &late);
            let mut versions: Vec<u64> = early.iter().filter_map(attached).map(|(_, version)| version).collect();
            versions.sort_unstable();
            if versions != (1..=QUEUED).collect::<Vec<_>>() {
                failures.push(format!("round {round}: the early attaches answered {early:?}"));
            }
            if !matches!(trashed, Outcome::Web(302, _)) || version_at_trash != QUEUED {
                failures.push(format!(
                    "round {round}: the trash {trashed:?}, version then {version_at_trash}"
                ));
            }
            let gone = format!("{} not found.", identifier(issue));
            for outcome in &late {
                match (outcome, attached(outcome)) {
                    (Outcome::Tool(Answer::Refused(text)), None) if *text == gone => {}
                    (_, Some((_, version))) => failures.push(format!(
                        "round {round}: a late write after the trash, version {version} > {version_at_trash}"
                    )),
                    (other, None) => failures.push(format!("round {round}, a late attach: {other:?}")),
                }
            }
            let rows = graphs_titled(OWNER_ISSUE, issue.id, "trashed").await;
            if rows.iter().any(|(_, version)| *version > version_at_trash) || rows.len() != 1 {
                failures.push(format!(
                    "round {round}: graphs at the end {rows:?}, {version_at_trash} at the trash"
                ));
            }
        }
        let seen = w.lock_errors().await - before;
        print_histogram("graph_issue_trash_race", &histogram);
        eprintln!(
            "[real_server] graph_issue_trash_race: {} failed; whole-server: deadlocks {}, lock wait timeouts {}, \
             row lock waits {}",
            failures.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        assert!(failures.is_empty(), "{failures:#?}");
    });
}

/// One lock a connection holds or waits for (`performance_schema.data_locks`). `data` is InnoDB's
/// `LOCK_DATA` (the index entry's key values): read by the probe to tell whose row it is, never
/// printed.
struct HeldLock {
    table: String,
    index: Option<String>,
    kind: String,
    mode: String,
    status: String,
    data: Option<String>,
}

/// Every lock the connection with thread id `thread` holds or waits for.
async fn locks_of_thread(thread: u64) -> Vec<HeldLock> {
    let outside = db::default_connection().expect("a connection").outside_transaction();
    db::query!(
        outside,
        "SELECT OBJECT_NAME AS t, INDEX_NAME AS i, LOCK_TYPE AS k, LOCK_MODE AS m, LOCK_STATUS AS s, LOCK_DATA AS d
         FROM performance_schema.data_locks WHERE THREAD_ID = {thread}"
    )
    .select()
    .await
    .expect("performance_schema.data_locks")
    .into_iter()
    .map(|row| HeldLock {
        table: row.try_get("t").expect("t"),
        index: row.try_get("i").expect("i"),
        kind: row.try_get("k").expect("k"),
        mode: row.try_get("m").expect("m"),
        status: row.try_get("s").expect("s"),
        data: row.try_get("d").expect("d"),
    })
    .collect()
}

/// The id at the end of a `LOCK_DATA` (the primary key: alone for `PRIMARY`, last for a secondary
/// index entry); `None` for the supremum pseudo-record.
fn locked_id(data: &str) -> Option<u64> {
    data.rsplit(',').next()?.trim().parse().ok()
}

/// Brief item 6. While one attach in workspace A holds its transaction (paused at its last statement,
/// the edges insert, by a side transaction that holds the supremum of `graph_edges`), no lock it holds
/// on `graphs` or `graph_nodes` is a row of another workspace or a gap (every record lock there is
/// `REC_NOT_GAP` on a row of A), and B's first attach for the issue whose id follows A's issue (B's
/// payload has no edges, so the side does not stop it) completes without waiting: no
/// `data_lock_waits` entry on this test's database other than A's own wait is seen during B's call
/// (the whole-server row lock wait counter is printed beside it, not asserted). Red with the ingest's
/// graph read made a locking read (scratch run: A gap-locks the owner index, B waits 5 s and fails).
/// The one lock allowed beyond A's rows is an `S` on a `PRIMARY` page's supremum taken by InnoDB's
/// foreign-key check (printed): the gap between two pages of an auto-increment key.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn a_held_attach_locks_nothing_of_another_workspace() {
    use app::modules::graphs::ingest::ingest;
    use app::modules::graphs::owner::GraphOwner;
    use app::modules::graphs::payload::validate;
    real_test("graph_lock_footprint", 0, async |w| {
        let ws_a = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        create!(WorkspaceMember::factory() { workspace: &workspace_b, user: &w.ben.user, role: "owner" })
            .await
            .expect("Ben owns B");
        let team_b = create!(Team::factory() { workspace: &workspace_b, key: "BBB", name: "B team" })
            .await
            .expect("B's team");
        let state_b =
            create!(WorkflowState::factory() { team: &team_b, name: "Backlog", kind: "backlog", position: 0_u16 })
                .await
                .expect("B's state");
        // A's issue, then B's at the next id: their first graphs neighbour on the owner index.
        let issue_a = Issue::factory()
            .in_team(&w.team, &w.states[1], &w.ada.user)
            .create()
            .number(1)
            .title("A")
            .await
            .expect("A's issue");
        let issue_b = Issue::factory()
            .in_team(&team_b, &state_b, &w.ben.user)
            .create()
            .number(1)
            .title("B")
            .await
            .expect("B's issue");
        assert_eq!(issue_b.id, issue_a.id + 1, "adjacent owner ids");
        // A also has existing nodes on both sides of B's keys in `(workspace_id, key_hash)`.
        many_nodes(w.workspace.id, "a").await;
        let mut references = vec![probe_reference("own", "src/Held.php", Some("Held"))];
        let mut edges = Vec::new();
        for k in 0..20 {
            references.push(probe_reference(&format!("n{k}"), &format!("src/held/N{k}.php"), None));
            edges.push(json!({ "from": "own#run", "to": format!("n{k}"), "relation": "calls" }));
        }
        // Ten of A's existing nodes as edge endpoints: the attach locks them in its sweep.
        for k in 0..10 {
            edges.push(json!({ "from": "own#run", "to": format!("a:{k}"), "relation": "uses" }));
        }
        let payload_a = validate(&attach_arguments("issue", "ENG-1", "held", references, edges)).expect("A's payload");

        let (held_tx, held_rx) = tokio::sync::oneshot::channel::<u64>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let side = db::transaction(async |_| {
            let thread = this_thread().await;
            db::query!("SELECT id FROM graph_edges WHERE id > 0 FOR UPDATE")
                .select()
                .await?;
            let _ = held_tx.send(thread);
            let _ = release_rx.await;
            Ok(())
        });
        let owner = GraphOwner::Issue(Box::new(issue_a.clone()));
        let attach_a = async {
            let side_thread = held_rx.await.expect("the side holds graph_edges");
            (side_thread, ingest(&ws_a, &owner, &payload_a, w.ada.user.id).await)
        };
        let control = async {
            // A waits on the side: everything before its edges insert is done and held.
            let deadline = Instant::now() + Duration::from_secs(10);
            let a_thread = loop {
                let waits = db::query!(
                    db::default_connection().expect("a connection").outside_transaction(),
                    "SELECT w.REQUESTING_THREAD_ID AS r FROM performance_schema.data_lock_waits w
                     JOIN performance_schema.data_locks l ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID
                     WHERE l.OBJECT_SCHEMA = DATABASE() AND l.OBJECT_NAME = 'graph_edges'"
                )
                .select()
                .await
                .expect("data_lock_waits");
                if let Some(row) = waits.first() {
                    break row.try_get::<u64>("r").expect("r");
                }
                assert!(Instant::now() < deadline, "A never reached its edges insert");
                laravel::task::sleep(Duration::from_millis(10)).await;
            };
            let held = locks_of_thread(a_thread).await;
            let mut footprint: BTreeMap<String, usize> = BTreeMap::new();
            let mut foreign: Vec<String> = Vec::new();
            let mut own_inserts = 0;
            let mut page_gaps: Vec<String> = Vec::new();
            for lock in &held {
                *footprint
                    .entry(format!(
                        "{}.{} {} {} {}",
                        lock.table,
                        lock.index.as_deref().unwrap_or("-"),
                        lock.kind,
                        lock.mode,
                        lock.status
                    ))
                    .or_default() += 1;
                if lock.kind != "RECORD" || !matches!(lock.table.as_str(), "graphs" | "graph_nodes") {
                    continue;
                }
                let label = format!("{}.{} {}", lock.table, lock.index.as_deref().unwrap_or("-"), lock.mode);
                if lock.data.as_deref() == Some("supremum pseudo-record") && lock.index.as_deref() == Some("PRIMARY") {
                    // InnoDB's foreign-key check of a parent that is the first row of a leaf page
                    // lands on the previous page's supremum first and S-locks it: the gap between
                    // two pages of the auto-increment key, where no insert can land (new ids go to
                    // the end). Printed, not refused; B's inserts below are the check that it holds
                    // nothing back.
                    page_gaps.push(label);
                    continue;
                }
                if lock.data.as_deref() == Some("supremum pseudo-record") {
                    foreign.push(format!(
                        "{label}: the supremum of a secondary index (a gap other workspaces share)"
                    ));
                    continue;
                }
                if !lock.mode.contains("REC_NOT_GAP") {
                    foreign.push(format!("{label}: a next-key or gap lock (the gap before a row)"));
                    continue;
                }
                let Some(id) = lock.data.as_deref().and_then(locked_id) else {
                    foreign.push(format!("{label}: not a row"));
                    continue;
                };
                // A row this snapshot cannot see is an insert A has not committed (A is the only open
                // writer of these tables while it is held): its own.
                let owner_workspace = w
                    .numbers(sql(format!(
                        "SELECT workspace_id AS n FROM {} WHERE id = {id}",
                        lock.table
                    )))
                    .await;
                match owner_workspace.as_slice() {
                    [] => own_inserts += 1,
                    [workspace] if *workspace == w.workspace.id => {}
                    other => foreign.push(format!("{label}: a row of workspace {other:?}")),
                }
            }
            eprintln!(
                "[real_server] graph_lock_footprint: A's locks while held ({own_inserts} on rows A inserted; \
                 page-boundary supremum locks {page_gaps:?}): {footprint:#?}"
            );
            // B's first attach, through the server, while A holds everything.
            let waits_before = global_status("Innodb_row_lock_waits").await;
            let b_done = std::cell::Cell::new(false);
            let b_call = async {
                let answer = w
                    .tool(&w.ben, "graphs-attach", {
                        let mut arguments = attach_arguments(
                            "issue",
                            "BBB-1",
                            "first",
                            vec![probe_reference("own", "src/Held.php", Some("Held"))],
                            vec![],
                        );
                        arguments["workspace_slug"] = json!(workspace_b.slug);
                        arguments
                    })
                    .await;
                b_done.set(true);
                answer
            };
            let b_watch = async {
                let mut others: BTreeMap<String, usize> = BTreeMap::new();
                while !b_done.get() {
                    for wait in current_lock_waits().await {
                        if wait.requesting_table != "graph_edges" {
                            *others
                                .entry(format!("{} <- {}", wait.blocking, wait.requesting))
                                .or_default() += 1;
                        }
                    }
                    laravel::task::sleep(Duration::from_millis(5)).await;
                }
                others
            };
            let started = Instant::now();
            let (b_answer, b_waits) = tokio::join!(b_call, b_watch);
            let b_time = started.elapsed().as_secs_f64();
            let counted = global_status("Innodb_row_lock_waits").await - waits_before;
            let _ = release_tx.send(());
            (foreign, b_answer, b_waits, counted, b_time)
        };
        let (side, (_, attached_a), (foreign, b_answer, b_waits, counted, b_time)) =
            tokio::join!(Box::pin(side), attach_a, control);
        side.expect("the side transaction");
        eprintln!(
            "[real_server] graph_lock_footprint: B's first attach answered in {b_time:.2} s: {:?}; \
             waits seen during it {b_waits:?}; row lock waits counted (whole-server) {counted}",
            attached(&Outcome::Tool(b_answer.clone()))
        );
        assert!(attached_a.is_ok(), "A's attach, once released: {attached_a:?}");
        assert!(
            attached(&Outcome::Tool(b_answer.clone())).is_some(),
            "B's first attach: {b_answer:?}"
        );
        assert!(foreign.is_empty(), "A holds locks beyond its own rows: {foreign:#?}");
        // The waits sampled on this test's own database are the assertion (fix round 1, m2, m5);
        // `counted` (InnoDB's whole-server counter) is printed only: another database of a shared
        // server can move it.
        assert!(b_waits.is_empty(), "B waited while A was held: {b_waits:#?}");
    });
}

/// Drops the database its `DATABASE_URL` names (a harness database, checked) when it goes out of
/// scope, through [`drop_database`] on a thread of its own, as [`Guard`] does.
struct SiblingDatabase {
    env: Vec<(&'static str, String)>,
}

impl Drop for SiblingDatabase {
    fn drop(&mut self) {
        let env = self.env.clone();
        let dropped = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            runtime.block_on(drop_database(&env))
        })
        .join();
        if !matches!(dropped, Ok(Ok(()))) {
            eprintln!("could not drop the sibling database: {dropped:?}");
        }
    }
}

/// Brief item 7 (review 3.12 r3). The drop guard's application has a pool of ONE connection, so the
/// `CONNECTION_ID()` it excludes and the `KILL`s it sends are the same session: two statements
/// started at once on it run on one connection (red with the default pool: two connections). Then
/// the guard's whole drop, against a sibling database that another connection holds open inside a
/// transaction (as a test that panicked mid-transaction would): the holder is ended and the database
/// is gone.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_drop_guard_kills_from_the_one_connection_it_reads_with() {
    real_test("drop_guard", 0, async |w| {
        let url = w
            .guard
            .env
            .iter()
            .find(|(key, _)| *key == "DATABASE_URL")
            .map(|(_, value)| value.clone())
            .expect("DATABASE_URL");
        let sibling_url = format!("{url}_drop");
        let sibling = database_in(&sibling_url).expect("a name").to_owned();
        assert_harness_database(&sibling);
        let mut sibling_env = w.guard.env.clone();
        for (key, value) in &mut sibling_env {
            if *key == "DATABASE_URL" {
                value.clone_from(&sibling_url);
            }
        }
        // The pool of the guard's application (on the harness database, so a failure here leaves
        // nothing behind): one connection for every statement.
        let ids = std::thread::spawn({
            let env = w.guard.env.clone();
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a runtime");
                runtime.block_on(async {
                    drop_application(&env)
                        .scope(async || {
                            let id = async || {
                                db::query!("SELECT CONNECTION_ID() AS id, SLEEP(0.2) AS s")
                                    .select_one()
                                    .await
                                    .expect("the connection id")
                                    .expect("a row")
                                    .try_get::<u64>("id")
                                    .expect("id")
                            };
                            let (one, two) = tokio::join!(id(), id());
                            (one, two)
                        })
                        .await
                })
            }
        })
        .join()
        .expect("the pool probe");
        eprintln!("[real_server] drop_guard: two statements at once ran on connections {ids:?}");
        assert_eq!(ids.0, ids.1, "the guard's pool has one connection");
        // Dropped by `_sibling` on every way out from here, a failed assertion included (fix round 1,
        // m4); `DROP … IF EXISTS` first, should an earlier run have left it.
        let _sibling = SiblingDatabase {
            env: sibling_env.clone(),
        };
        db::default_connection()
            .expect("a connection")
            .query(sql(format!(
                "DROP DATABASE IF EXISTS `{sibling}`; CREATE DATABASE `{sibling}`"
            )))
            .unprepared()
            .await
            .expect("the sibling database");

        // A holder: a transaction on the sibling database with a table lock the drop would wait for.
        let holder_app = test_application(&sibling_env);
        let (held_tx, held_rx) = tokio::sync::oneshot::channel::<()>();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        let holder = holder_app.scope(async || -> laravel::Result<bool> {
            db::default_connection()?
                .query(sql("CREATE TABLE held (id INT PRIMARY KEY)".to_owned()))
                .unprepared()
                .await?;
            let result = db::transaction(async |_| {
                db::query!("SELECT COUNT(*) FROM held FOR UPDATE").select().await?;
                let _ = held_tx.send(());
                let _ = done_rx.await;
                Ok(())
            })
            .await;
            Ok(result.is_err())
        });
        let dropper = async {
            held_rx.await.expect("the holder holds the sibling");
            let env = sibling_env.clone();
            let dropped = tokio::task::spawn_blocking(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a runtime");
                runtime.block_on(drop_database(&env))
            })
            .await
            .expect("the drop thread");
            let _ = done_tx.send(());
            dropped
        };
        let (held, dropped) = tokio::join!(Box::pin(holder), dropper);
        eprintln!("[real_server] drop_guard: drop {dropped:?}, the holder's transaction failed: {held:?}");
        assert!(dropped.is_ok(), "the drop: {dropped:?}");
        let left = w
            .count(sql(format!(
                "SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME = '{sibling}'"
            )))
            .await;
        assert_eq!(left, 0, "the sibling database is gone");
    });
}
/// The door's key-alone statements (`lock_all`, `touch_all`, `force_delete_all`,
/// `force_delete_owned_by`) on tables of `a_rows` rows of workspace A interleaved with `b_rows` of
/// workspace B (ids A, B, A, B, …), `named` of A's rows named:
/// - `lock_all` and `touch_all` on `graph_nodes` (A's first `named` nodes),
/// - `force_delete_all` on `graphs` (A's `named` graphs of one project; A's others belong to another),
/// - `force_delete_owned_by` on `graph_references` (graph G's `named` references; A's others belong
///   to another graph of A).
///
/// Each runs in a transaction rolled back afterwards. Its statements on that table, captured as the
/// door sends them, are `EXPLAIN`ed: the primary key with a point or range access, never a scan
/// (`index`, `ALL`), which locks every row it reads; the writes (`UPDATE`, `DELETE`) are one
/// statement per chunk of 500 keys (Task 4.7 fix round 2). Its locks are read from
/// `performance_schema.data_locks` before the rollback: on that table only record locks
/// (`X,REC_NOT_GAP`) on rows it named, one on every row it named, no other row of either workspace
/// and no supremum. Returns the report and the failures.
async fn key_alone_footprint(
    w: &World,
    a_rows: usize,
    b_rows: usize,
    named: usize,
) -> (BTreeMap<String, String>, Vec<String>) {
    use app::modules::graphs::models::{Graph, GraphNode, GraphReference, OWNER_PROJECT};
    let ws = w.door(&w.ada.user).await;
    let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
        .await
        .expect("workspace B");
    let (a, b) = (w.workspace.id, workspace_b.id);
    let owner = w.project("named").await;
    let other = w.project("unnamed").await;
    let rows = a_rows.max(b_rows);
    let (mut nodes_a, mut nodes_b) = (Vec::new(), Vec::new());
    for n in 0..rows {
        for (workspace, prefix, count) in [(a, "a", a_rows), (b, "b", b_rows)] {
            if n >= count {
                continue;
            }
            let key = format!("{prefix}:{n}");
            let hash = hex::encode(Sha256::digest(key.as_bytes()));
            db::query!(
                "INSERT INTO graph_nodes (workspace_id, `key`, key_hash, kind, repo, created_at, updated_at) \
                 VALUES ({workspace}, {key}, {hash}, 'file', 'x', NOW(), NOW())"
            )
            .update()
            .await
            .expect("a node");
            let id = w
                .numbers(sql(format!(
                    "SELECT MAX(id) AS n FROM graph_nodes WHERE workspace_id = {workspace}"
                )))
                .await[0];
            if workspace == a {
                nodes_a.push(id)
            } else {
                nodes_b.push(id)
            }
        }
    }
    // Graphs: A's first `named` of project `named`, the rest of `unnamed`; B's, interleaved.
    let (mut graphs_a, mut graphs_b) = (Vec::new(), Vec::new());
    for n in 0..rows {
        let title = format!("t{n}");
        for (workspace, count) in [(a, a_rows), (b, b_rows)] {
            if n >= count {
                continue;
            }
            let owner_id = if workspace == b {
                999_999
            } else if n < named {
                owner.id
            } else {
                other.id
            };
            db::query!(
                "INSERT INTO graphs (workspace_id, owner_type, owner_id, title, summary, stage, repo, `ref`, version, created_at, updated_at) \
                 VALUES ({workspace}, {OWNER_PROJECT}, {owner_id}, {title}, 's', 'planned', 'x', 'main', 1, NOW(), NOW())"
            )
            .update()
            .await
            .expect("a graph");
            let id = w
                .numbers(sql(format!(
                    "SELECT MAX(id) AS n FROM graphs WHERE workspace_id = {workspace}"
                )))
                .await[0];
            if workspace == a {
                graphs_a.push(id)
            } else {
                graphs_b.push(id)
            }
        }
    }
    // References: graph G (A's first) gets `named`, A's last graph the rest of A's, B's first B's.
    let holder = graphs_a[0];
    let mut references_g = Vec::new();
    for n in 0..rows {
        let mut inserts = Vec::new();
        if n < a_rows {
            inserts.push((
                if n < named { holder } else { graphs_a[a_rows - 1] },
                nodes_a[n],
                n < named,
            ));
        }
        if n < b_rows {
            inserts.push((graphs_b[0], nodes_b[n], false));
        }
        for (graph, node, mine) in inserts {
            db::query!(
                "INSERT INTO graph_references (graph_id, graph_node_id, `change`, created_at, updated_at) \
                 VALUES ({graph}, {node}, 'added', NOW(), NOW())"
            )
            .update()
            .await
            .expect("a reference");
            if mine {
                references_g.push(
                    w.numbers(sql("SELECT MAX(id) AS n FROM graph_references".to_owned()))
                        .await[0],
                );
            }
        }
    }
    db::query!("ANALYZE TABLE graph_nodes, graphs, graph_references")
        .select()
        .await
        .expect("statistics");
    let holder_graph = ws
        .query::<Graph>()
        .filter(Graph::id.eq(holder))
        .first()
        .await
        .expect("a read")
        .expect("graph G");
    let named_nodes: Vec<u64> = nodes_a[..named].to_vec();
    let named_graphs: Vec<u64> = graphs_a[..named].to_vec();

    let mut failures: Vec<String> = Vec::new();
    let mut report: BTreeMap<String, String> = BTreeMap::new();
    for operation in ["lock_all", "touch_all", "force_delete_all", "force_delete_owned_by"] {
        let (table, keys): (&str, Vec<u64>) = match operation {
            "lock_all" | "touch_all" => ("graph_nodes", named_nodes.clone()),
            "force_delete_all" => ("graphs", named_graphs.clone()),
            _ => ("graph_references", references_g.clone()),
        };
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = std::sync::Arc::clone(&captured);
        let from = format!("`{table}`");
        db::manager().before_executing(move |query| {
            let text = query.sql.to_lowercase();
            let write = (text.starts_with("delete") || text.starts_with("update")) && text.contains(&from);
            let lock = text.contains(&format!("from {from}")) && text.contains("for update");
            if write || lock {
                sink.lock().unwrap().push(query.sql.clone());
            }
            Ok(())
        });
        let (tx, rx) = tokio::sync::oneshot::channel::<Vec<HeldLock>>();
        let at: laravel::time::Timestamp = "2026-01-16T10:00:00Z".parse().unwrap();
        let ran: laravel::Result<()> = db::transaction(async |_| {
            match operation {
                "lock_all" => {
                    ws.lock_all::<GraphNode>(&keys).await?;
                }
                "touch_all" => {
                    ws.touch_all::<GraphNode>(&keys, GraphNode::last_referenced_at, at)
                        .await?;
                }
                "force_delete_all" => {
                    ws.force_delete_all::<Graph>(Graph::owner_type.eq(OWNER_PROJECT) & Graph::owner_id.eq(owner.id))
                        .await?;
                }
                _ => {
                    let graph = ws.lock(&holder_graph).await?;
                    ws.force_delete_owned_by::<GraphReference, Graph>(&graph, GraphReference::graph_id)
                        .await?;
                }
            }
            let _ = tx.send(locks_of_thread(this_thread().await).await);
            Err(laravel::Error::msg("roll back"))
        })
        .await;
        let locks = rx.await.unwrap_or_else(|_| panic!("{operation} ran: {ran:?}"));
        // Plans, and one write per chunk.
        let statements = std::mem::take(&mut *captured.lock().unwrap());
        let writes = statements
            .iter()
            .filter(|statement| {
                let text = statement.to_lowercase();
                text.starts_with("update") || text.starts_with("delete")
            })
            .count();
        if operation != "lock_all" && writes != 1 {
            failures.push(format!("{operation}: {writes} write statements for one chunk"));
        }
        let mut accesses: Vec<String> = Vec::new();
        for statement in &statements {
            let mut ids = keys.iter();
            let plans = explained_plans(statement, table, |before| {
                if before.ends_with("`workspace_id` = ") {
                    a.to_string()
                } else if before.ends_with("` = ") && !before.contains(" where ") {
                    "'2026-01-16 10:00:00'".to_owned()
                } else {
                    ids.next().expect("one id per key placeholder").to_string()
                }
            })
            .await;
            for (key, access) in &plans {
                accesses.push(format!("{access}/{}", key.as_deref().unwrap_or("-")));
                if key.as_deref() != Some("PRIMARY") || !matches!(access.as_str(), "const" | "eq_ref" | "range") {
                    failures.push(format!("{operation}: a statement planned {access} on {key:?}"));
                }
            }
        }
        accesses.sort();
        accesses.dedup();
        // Locks on the table: exactly `X,REC_NOT_GAP`, only on named rows, and on every named row (a
        // statement that takes no lock at all must fail too; review 4.7 m1).
        let mut modes: BTreeMap<String, usize> = BTreeMap::new();
        let mut held: std::collections::BTreeSet<u64> = std::collections::BTreeSet::new();
        for lock in locks.iter().filter(|lock| lock.table == table && lock.kind == "RECORD") {
            let id = lock.data.as_deref().and_then(locked_id);
            let whose = match id {
                Some(id) if keys.contains(&id) => "a named row",
                Some(_) => "a row not named",
                None => "the supremum",
            };
            *modes.entry(format!("{} on {whose}", lock.mode)).or_default() += 1;
            if whose != "a named row" || lock.mode != "X,REC_NOT_GAP" {
                failures.push(format!("{operation}: {} on {whose}", lock.mode));
            } else if let Some(id) = id {
                held.insert(id);
            }
        }
        let named: std::collections::BTreeSet<u64> = keys.iter().copied().collect();
        if held != named {
            failures.push(format!(
                "{operation}: {} of the {} named rows locked X,REC_NOT_GAP",
                held.len(),
                named.len()
            ));
        }
        report.insert(
            operation.to_owned(),
            format!(
                "{} statements ({writes} writes), plans {accesses:?}; locks on {table}: {modes:?}",
                statements.len()
            ),
        );
    }
    (report, failures)
}

/// Prints the report and asserts no failure, the failures grouped.
fn assert_key_alone_footprint(name: &str, report: &BTreeMap<String, String>, failures: &[String]) {
    eprintln!("[real_server] {name}: {report:#?}");
    let mut grouped: BTreeMap<&String, usize> = BTreeMap::new();
    for failure in failures {
        *grouped.entry(failure).or_default() += 1;
    }
    assert!(
        failures.is_empty(),
        "locks, plans or writes beyond the rows named: {grouped:#?}"
    );
}

/// Task 4.7 fix rounds 1 (I3) and 2: the door's key-alone statements with 25 keys among 60 rows of
/// two workspaces (see [`key_alone_footprint`]). Red before fix round 1's point locks: the 25-key
/// statements planned `index` (the `DELETE`s `ALL`) and X-locked all 60 rows and the supremum. Red in
/// fix round 2 with the writes' index hint removed: the one-per-chunk writes scan again.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_doors_key_alone_statements_lock_only_the_rows_they_name() {
    real_test("door_key_alone_locks", 0, async |w| {
        let (report, failures) = key_alone_footprint(w, 30, 30, 25).await;
        assert_key_alone_footprint("door_key_alone_locks", &report, &failures);
    });
}

/// Fix round 2: the same on tables of three rows, all of them named (no other workspace's row).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_doors_key_alone_statements_on_a_three_row_table() {
    real_test("door_key_alone_tiny", 0, async |w| {
        let (report, failures) = key_alone_footprint(w, 3, 0, 3).await;
        assert_key_alone_footprint("door_key_alone_tiny", &report, &failures);
    });
}

/// Fix round 2: the same with every row of the caller's named while another workspace's 30 rows sit
/// between them.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn the_doors_key_alone_statements_naming_all_the_callers_rows() {
    real_test("door_key_alone_whole", 0, async |w| {
        let (report, failures) = key_alone_footprint(w, 30, 30, 30).await;
        assert_key_alone_footprint("door_key_alone_whole", &report, &failures);
    });
}
// ---- end Phase 4 task 7 ----

// ---- Phase 5 task 0 ----

/// A link row written with raw SQL (the probes' links are of either workspace, whatever the door).
async fn raw_link(source_type: &str, source_id: u64, linkable_type: &str, linkable_id: u64) {
    db::query!(
        "INSERT INTO github_links (source_type, source_id, linkable_type, linkable_id, auto, created_at, updated_at) \
         VALUES ({source_type}, {source_id}, {linkable_type}, {linkable_id}, 1, NOW(), NOW())"
    )
    .update()
    .await
    .expect("a link");
}

/// An installation with one repository of `workspace_id`, written with raw SQL: `(installation, repo)`.
async fn raw_repo(w: &World, workspace_id: u64, tag: &str) -> (u64, u64) {
    db::query!(
        "INSERT INTO github_installations (workspace_id, installation_id, account_login, created_at, updated_at) \
         VALUES ({workspace_id}, {tag}, {tag}, NOW(), NOW())"
    )
    .update()
    .await
    .expect("an installation");
    let installation = w
        .numbers(sql(format!(
            "SELECT id AS n FROM github_installations WHERE installation_id = '{tag}'"
        )))
        .await[0];
    let github_id = installation + 1_000_000;
    db::query!(
        "INSERT INTO github_repos (installation_id, github_id, full_name, created_at, updated_at) \
         VALUES ({installation}, {github_id}, {tag}, NOW(), NOW())"
    )
    .update()
    .await
    .expect("a repository");
    let repo = w
        .numbers(sql(format!(
            "SELECT id AS n FROM github_repos WHERE installation_id = {installation}"
        )))
        .await[0];
    (installation, repo)
}

/// `count` branches of `repo` named `<prefix>-<n>` in one statement: their ids, ascending.
async fn raw_branches(w: &World, repo: u64, prefix: &str, count: usize) -> Vec<u64> {
    let values = (0..count)
        .map(|n| format!("({repo}, '{prefix}-{n}', NOW(), NOW())"))
        .collect::<Vec<_>>()
        .join(", ");
    db::default_connection()
        .expect("a connection")
        .query(sql(format!(
            "INSERT INTO github_branches (repo_id, name, created_at, updated_at) VALUES {values}"
        )))
        .update()
        .await
        .expect("branches");
    w.numbers(sql(format!(
        "SELECT id AS n FROM github_branches WHERE repo_id = {repo} AND name LIKE '{prefix}-%' ORDER BY id"
    )))
    .await
}

/// A statement as sent and its `EXPLAIN` rows on one table, `(key, access)` each.
type ExplainedStatement = (String, Vec<(Option<String>, String)>);

/// What one force delete sends to `github_links` and locks there (the force delete runs in a
/// transaction rolled back afterwards): the polymorphic counts' statements as sent, each `EXPLAIN`ed
/// (`(key, access)` per plan row) with `values` inlined, and every record lock the transaction holds on
/// `github_links` (`(index, mode, LOCK_DATA)`), read before the rollback.
async fn link_count_footprint(
    delete: impl AsyncFnOnce() -> laravel::Result<()>,
    mut values: impl FnMut(&str) -> String,
) -> (Vec<ExplainedStatement>, Vec<(String, String, String)>) {
    let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = std::sync::Arc::clone(&captured);
    db::manager().before_executing(move |query| {
        let text = query.sql.to_lowercase();
        if text.contains("from `github_links`") && text.contains("share") {
            sink.lock().unwrap().push(query.sql.clone());
        }
        Ok(())
    });
    let (tx, rx) = tokio::sync::oneshot::channel::<Vec<HeldLock>>();
    let ran: laravel::Result<()> = db::transaction(async |_| {
        let outcome = delete().await;
        let _ = tx.send(locks_of_thread(this_thread().await).await);
        outcome?;
        Err(laravel::Error::msg("roll back"))
    })
    .await;
    let locks = rx.await.unwrap_or_else(|_| panic!("the force delete ran: {ran:?}"));
    let statements = std::mem::take(&mut *captured.lock().unwrap());
    let mut plans = Vec::new();
    for statement in statements {
        let explained = explained_plans(&statement, "github_links", &mut values).await;
        plans.push((statement, explained));
    }
    let locks = locks
        .into_iter()
        .filter(|lock| lock.table == "github_links" && lock.kind == "RECORD")
        .map(|lock| (lock.index.unwrap_or_default(), lock.mode, lock.data.unwrap_or_default()))
        .collect();
    (plans, locks)
}

/// The `(type, id)` a `github_links` secondary index entry starts with (`LOCK_DATA` `'branch', 7,
/// 12`: type, id, then the link's key); `None` for the supremum or a `PRIMARY` entry.
fn link_entry(index: &str, data: &str) -> Option<(String, u64)> {
    if index == "PRIMARY" || data == "supremum pseudo-record" {
        return None;
    }
    let mut fields = data.split(", ");
    let kind = fields.next()?.trim_matches('\'').replace("\\\\", "\\");
    let id = fields.next()?.trim().parse().ok()?;
    Some((kind, id))
}

/// Failures of a footprint: a plan that is not a point or range access on a `github_links` index of
/// `(type, id)`, and a lock that is not a gap or an entry of a named key: a `PRIMARY` lock (the counts
/// are covering reads), or a next-key or record lock on another key's entry (a scan).
fn link_count_failures(
    what: &str,
    plans: &[ExplainedStatement],
    locks: &[(String, String, String)],
    named: &BTreeSet<(String, u64)>,
    statements: usize,
) -> Vec<String> {
    let mut failures = Vec::new();
    // One statement for the whole chunk (Task 5.0 re-review f1): a count per key would pass the
    // checks below one by one.
    if plans.len() != statements {
        failures.push(format!(
            "{what}: {} locking counts on github_links, expected {statements}",
            plans.len()
        ));
    }
    // And it must hold something: with no link naming the keys, the gaps where one would go. An
    // empty list would pass every check below while protecting nothing.
    if locks.is_empty() {
        failures.push(format!("{what}: the count holds no lock on github_links"));
    }
    for (statement, rows) in plans {
        if rows.is_empty() {
            failures.push(format!("{what}: no plan row for {statement}"));
        }
        for (key, access) in rows {
            let indexed = matches!(
                key.as_deref(),
                Some("github_links_linkable_idx" | "github_links_source_idx" | "github_links_source_linkable_unique")
            );
            if !indexed || !matches!(access.as_str(), "ref" | "range" | "eq_ref" | "const") {
                failures.push(format!("{what}: planned `{access}` on {key:?}"));
            }
        }
    }
    for (index, mode, data) in locks {
        let gap_only = mode.contains("GAP") && !mode.contains("REC_NOT_GAP");
        match link_entry(index, data) {
            _ if index == "PRIMARY" => failures.push(format!("{what}: {mode} on a link row ({index})")),
            Some(entry) if !gap_only && !named.contains(&entry) => {
                failures.push(format!("{what}: {mode} on {index} entry of a key not named"))
            }
            _ => {}
        }
    }
    failures
}

/// Review of Task 5.0, I1. `force_delete` counts the `github_links` naming each row it deletes (an
/// issue, a project, a branch, a pull request), `FOR SHARE`, over indexes not scoped by workspace:
/// - (a) the statements as sent, `EXPLAIN`ed on a table of links of two workspaces, for a single key
///   (a project) and for a full chunk of 500 keys (an installation whose 500 branches the walk reaches
///   in one chunk, with workspace B's linked branches numbered between them): an index of `(type, id)`
///   with a point or range access, never a scan;
/// - (b) the locks held after them: no `PRIMARY` row, no next-key or record lock on another key's
///   entry, only the gaps of the named keys;
/// - (c) a forced interleaving: A's project force delete held open after its count; B links its own
///   project whose id follows A's (its index entry lands in the gap A holds): B waits (the accepted
///   delay, as for graphs), then succeeds once A commits; and a concurrent batch of A's force deletes
///   against B's link creates: every call succeeds, no deadlock and no lock wait timeout.
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn link_counts_of_a_force_delete_lock_only_the_keys_they_name() {
    use app::modules::github::models::{GithubLink, LINKABLE_PROJECT, SOURCE_BRANCH};
    type Labelled<'a> = std::pin::Pin<Box<dyn Future<Output = (String, laravel::Result<()>)> + 'a>>;
    real_test("link_counts", 0, async |w| {
        let ws_a = w.door(&w.ada.user).await;
        let workspace_b = create!(Workspace::factory() { owner: &w.ben.user })
            .await
            .expect("workspace B");
        create!(WorkspaceMember::factory() { workspace: &workspace_b, user: &w.ben.user, role: "owner" })
            .await
            .expect("Ben owns B");
        let ws_b = CurrentWorkspace::for_member(workspace_b.clone(), w.ben.user.id)
            .await
            .expect("the door")
            .expect("Ben is a member of B");
        let project_of_b = async |slug: String| {
            create!(Project::factory() {
                workspace: &workspace_b,
                name: slug.clone(),
                slug: slug,
                creator_user_id: w.ben.user.id,
            })
            .await
            .expect("a project of B")
        };
        let escaped = |text: &str| format!("'{}'", text.replace('\\', "\\\\"));

        // B: one repository whose branches are linked to a project of B; A: 500 unlinked branches in
        // blocks of 20, each block followed by one of B's linked branches (ids interleaved).
        let (_, repo_b) = raw_repo(w, workspace_b.id, "b-install").await;
        let (installation_a, repo_a) = raw_repo(w, w.workspace.id, "a-install").await;
        let b_project = project_of_b("b-linked".to_owned()).await;
        let mut branches_a: Vec<u64> = Vec::new();
        for block in 0..25 {
            branches_a.extend(raw_branches(w, repo_a, &format!("a{block}"), 20).await);
            let b_branch = raw_branches(w, repo_b, &format!("b{block}"), 1).await[0];
            raw_link(SOURCE_BRANCH, b_branch, LINKABLE_PROJECT, b_project.id).await;
        }
        assert_eq!(branches_a.len(), 500);
        // Projects: A's and B's interleaved, B's linked to B's branches.
        let mut projects_a = Vec::new();
        let first_b_branch = raw_branches(w, repo_b, "c", 1).await[0];
        for n in 0..30 {
            projects_a.push(w.project(&format!("a-{n}")).await);
            let theirs = project_of_b(format!("b-{n}")).await;
            raw_link(SOURCE_BRANCH, first_b_branch, LINKABLE_PROJECT, theirs.id).await;
        }
        db::query!("ANALYZE TABLE github_links, github_branches")
            .select()
            .await
            .expect("statistics");

        let mut failures: Vec<String> = Vec::new();
        let mut report: BTreeMap<String, String> = BTreeMap::new();
        // (a) and (b), a single key: A's project.
        let single = &projects_a[10];
        let installation = ws_a
            .query::<app::modules::github::models::GithubInstallation>()
            .filter(app::modules::github::models::GithubInstallation::id.eq(installation_a))
            .first()
            .await
            .expect("a read")
            .expect("A's installation");
        let project_type = escaped(LINKABLE_PROJECT);
        let (plans, locks) = link_count_footprint(
            async || ws_a.force_delete(single).await,
            |before: &str| {
                if before.ends_with("_type` = ") {
                    project_type.clone()
                } else {
                    single.id.to_string()
                }
            },
        )
        .await;
        let named = BTreeSet::from([(LINKABLE_PROJECT.to_owned(), single.id)]);
        failures.extend(link_count_failures("one project", &plans, &locks, &named, 1));
        report.insert(
            "one project".to_owned(),
            format!(
                "{} statements, plans {:?}, locks {:?}",
                plans.len(),
                plans.iter().map(|(_, rows)| rows.clone()).collect::<Vec<_>>(),
                locks
                    .iter()
                    .map(|(index, mode, _)| format!("{mode} on {index}"))
                    .collect::<Vec<_>>()
            ),
        );

        // (a) and (b), a full chunk: A's installation, whose cascade reaches its 500 branches.
        let branch_type = escaped(SOURCE_BRANCH);
        let mut next_key = branches_a.iter().cycle();
        let (plans, locks) = link_count_footprint(
            async || ws_a.force_delete(&installation).await,
            |before: &str| {
                if before.ends_with("_type` = ") {
                    branch_type.clone()
                } else {
                    // The order the walk binds the keys in is not observable; the plan depends on the
                    // set, which is every branch of A.
                    next_key.next().expect("a key").to_string()
                }
            },
        )
        .await;
        let named = branches_a
            .iter()
            .map(|id| (SOURCE_BRANCH.to_owned(), *id))
            .collect::<BTreeSet<_>>();
        failures.extend(link_count_failures("500 branches", &plans, &locks, &named, 1));
        let mut modes: BTreeMap<String, usize> = BTreeMap::new();
        for (index, mode, _) in &locks {
            *modes.entry(format!("{mode} on {index}")).or_default() += 1;
        }
        report.insert(
            "500 branches".to_owned(),
            format!(
                "{} statements, plans {:?}, locks {modes:?}",
                plans.len(),
                plans
                    .iter()
                    .map(|(_, rows)| {
                        let mut rows = rows.clone();
                        rows.sort();
                        rows.dedup();
                        rows
                    })
                    .collect::<Vec<_>>()
            ),
        );
        eprintln!("[real_server] link_counts: {report:#?}");
        assert!(failures.is_empty(), "{failures:#?}");

        // (c) The order forced: A's force delete of its project held open after its count; B links
        // the project created right after it (its entry lands in A's gap); B waits, then succeeds.
        let link_of_b = async |project_id: u64| {
            ws_b.create(
                GithubLink::create()
                    .source_type(SOURCE_BRANCH)
                    .source_id(first_b_branch)
                    .linkable_type(LINKABLE_PROJECT)
                    .linkable_id(project_id)
                    .auto(false),
            )
            .await
            .map(|_| ())
        };
        let held = w.project("held").await;
        let neighbour = project_of_b("neighbour".to_owned()).await;
        let before = w.lock_errors().await;
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let deleting = db::transaction(async |_| {
            let thread = this_thread().await;
            ws_a.force_delete(&held).await?;
            let _ = ready_tx.send(());
            Ok(a_waiter_on(thread, Duration::from_secs(3)).await)
        });
        let linking = async {
            ready_rx.await.expect("A's force delete ran");
            let queued = async {
                let deadline = Instant::now() + Duration::from_secs(3);
                let mut queued: Vec<String> = Vec::new();
                while queued.is_empty() && Instant::now() < deadline {
                    queued = current_lock_waits()
                        .await
                        .into_iter()
                        .filter(|wait| wait.requesting_table == "github_links")
                        .map(|wait| format!("{} <- {}", wait.blocking, wait.requesting))
                        .collect();
                    laravel::task::sleep(Duration::from_millis(10)).await;
                }
                queued
            };
            tokio::join!(queued, link_of_b(neighbour.id))
        };
        let (waited, (queued, linked)) = tokio::join!(Box::pin(deleting), linking);
        let waited = waited.expect("A's force delete");
        eprintln!("[real_server] link_counts: held force delete, B waited {waited}, queued on {queued:?}");
        assert!(linked.is_ok(), "B's link once A commits: {linked:?}");
        assert!(
            waited && !queued.is_empty(),
            "B's link beside a held force delete did not queue on A"
        );
        assert!(
            queued
                .iter()
                .all(|wait| wait.starts_with("github_links.github_links_linkable_idx S")),
            "B queues only behind A's shared lock on the linkable index: {queued:?}"
        );

        // Concurrently: five rounds of ten force deletes of A's projects against ten links of B's
        // projects with interleaved ids.
        let mut errors: Vec<String> = Vec::new();
        for round in 0..5 {
            let (mut mine, mut theirs) = (Vec::new(), Vec::new());
            for n in 0..10 {
                mine.push(w.project(&format!("gone-{round}-{n}")).await);
                theirs.push(project_of_b(format!("linked-{round}-{n}")).await);
            }
            let mut calls: Vec<Labelled<'_>> = Vec::new();
            for (project, owner) in mine.iter().zip(&theirs) {
                let ws_a = &ws_a;
                calls.push(Box::pin(async move {
                    (
                        format!("force delete {}", project.slug),
                        ws_a.force_delete(project).await,
                    )
                }));
                let link_of_b = &link_of_b;
                calls.push(Box::pin(async move {
                    (format!("link of {}", owner.slug), link_of_b(owner.id).await)
                }));
            }
            let count = calls.len();
            let outcomes: Vec<(String, laravel::Result<()>)> = stream::iter(calls).buffered(count).collect().await;
            errors.extend(
                outcomes
                    .into_iter()
                    .filter_map(|(what, outcome)| outcome.err().map(|error| format!("round {round}: {what}: {error}"))),
            );
        }
        let seen = w.lock_errors().await - before;
        eprintln!(
            "[real_server] link_counts: concurrent {} failed of 100, deadlocks {}, lock wait timeouts {}, row lock waits {}",
            errors.len(),
            seen.deadlocks,
            seen.timeouts,
            seen.waits
        );
        assert!(errors.is_empty(), "{errors:#?}");
        assert_eq!(
            (seen.deadlocks, seen.timeouts),
            (0, 0),
            "no deadlock, no lock wait timeout"
        );
    });
}
// ---- end Phase 5 task 0 ----

// ---------------------------------------------------------------------------------------------
// The Telegram feed's batch (Phase 5, Task 5.11)
// ---------------------------------------------------------------------------------------------

/// The feed's batch under real contention. `enqueue` and the flush are called directly on the real
/// database (the served binary has no bot token, and nothing here reaches Telegram: the messages a
/// flush would send are pushed to a fake queue and read there).
/// - Ten events at once on a workspace with no batch: the workspace lock decides who creates it,
///   so there is one batch with ten events and no call fails (the unique key on `workspace_id` is
///   never met).
/// - A due flush and then six more events, all queued for the batch row the test holds: the flush
///   gets it first, sends the ten and deletes the batch; each of the six finds the batch it looked
///   at gone (`flushed_since`), runs again and they start the next batch together, one batch with
///   six events. Every event is in the message or pending, exactly once.
///
/// Three rounds. Seen red with the conflict retry removed (the six fail with the door's refusal).
#[test]
#[ignore = "real-server suite: cargo test --test real_server -- --ignored --test-threads=1"]
fn concurrent_feed_events_and_a_flush_lose_no_event() {
    use app::core::workspace::EventScope;
    use app::modules::telegram::notify::{FlushTelegramBatch, SendTelegramMessage, enqueue};
    use laravel::testing::RunsJobs as _;

    real_test("telegram_batch", 1, async |w| {
        let mut env = w.guard.env.clone();
        env.push(("TELEGRAM_BOT_TOKEN", "123456:fake-telegram-token-value".to_owned()));
        let with_token = test_application(&env);
        let issue = &w.issues[0];
        with_token
            .scope(async || {
                let event = async |name: String| -> laravel::Result<()> {
                    let scope = EventScope::for_row(issue).await?.expect("the issue's workspace");
                    enqueue(scope, "-100", &name, None).await
                };
                for round in 0..3 {
                    let queue = laravel::queue::fake();
                    let first: Vec<String> = (0..10).map(|n| format!("r{round}-a{n};")).collect();
                    let calls: Vec<_> = first.iter().map(|name| Box::pin(event(name.clone()))).collect();
                    for answer in stream::iter(calls).buffered(10).collect::<Vec<_>>().await {
                        answer.unwrap_or_else(|error| panic!("round {round}, first events: {error:#}"));
                    }
                    assert_eq!(w.count(sql("SELECT COUNT(*) FROM telegram_batches".to_owned())).await, 1);
                    assert_eq!(
                        w.count(sql("SELECT COUNT(*) FROM telegram_pending_events".to_owned())).await,
                        10,
                        "round {round}"
                    );

                    // Long past its maximum wait, so an event that gets the lock before the flush
                    // cannot move `flush_at` into the future.
                    db::query!(
                        "UPDATE telegram_batches SET flush_at = '2020-01-01 00:00:00', first_event_at = '2020-01-01 00:00:00'"
                    )
                        .update()
                        .await
                        .expect("a due batch");
                    let batch_id = w.count(sql("SELECT id FROM telegram_batches".to_owned())).await;
                    let batch_id = u64::try_from(batch_id).expect("an id");
                    // The order forced: the batch row is held while the flush, and then six events,
                    // queue for it. InnoDB grants a record lock in the order it was asked for, so the
                    // flush deletes the batch first and every event finds the row it looked at gone.
                    let later: Vec<String> = (0..6).map(|n| format!("r{round}-b{n};")).collect();
                    let (held_tx, held_rx) = tokio::sync::oneshot::channel();
                    let side = db::transaction(async |_| {
                        db::query!("SELECT id FROM telegram_batches WHERE id = {batch_id} FOR UPDATE")
                            .select()
                            .await?;
                        let _ = held_tx.send(());
                        laravel::task::sleep(Duration::from_millis(1200)).await;
                        Ok(())
                    });
                    let calls: Vec<_> = later.iter().map(|name| Box::pin(event(name.clone()))).collect();
                    let contenders = async {
                        held_rx.await.expect("the side transaction holds the batch");
                        tokio::join!(
                            Box::pin(async { with_token.job(FlushTelegramBatch { batch_id }).await }),
                            Box::pin(async {
                                laravel::task::sleep(Duration::from_millis(400)).await;
                                stream::iter(calls).buffered(6).collect::<Vec<_>>().await
                            }),
                        )
                    };
                    let (held, (flushed, answers)) = tokio::join!(Box::pin(side), contenders);
                    held.expect("the side transaction");
                    flushed.assert_succeeded();
                    for answer in answers {
                        answer.unwrap_or_else(|error| panic!("round {round}, later events: {error:#}"));
                    }

                    let sent = std::sync::Mutex::new(Vec::<String>::new());
                    queue.assert_pushed_where::<SendTelegramMessage>(|job| {
                        sent.lock().unwrap().push(job.html.clone());
                        true
                    });
                    let sent = sent.into_inner().unwrap().join("\n");
                    let pending: Vec<(String,)> = db::query!("SELECT html FROM telegram_pending_events")
                        .select_as()
                        .await
                        .expect("the pending events");
                    for name in first.iter().chain(&later) {
                        let in_message = sent.matches(name.as_str()).count();
                        let in_batch = pending.iter().filter(|(html,)| html == name).count();
                        assert_eq!(
                            in_message + in_batch,
                            1,
                            "round {round}: {name} is in {in_message} messages and {in_batch} batches"
                        );
                    }
                    for name in &first {
                        assert_eq!(sent.matches(name.as_str()).count(), 1, "round {round}: {name} was due");
                    }
                    assert_eq!(pending.len(), 6, "round {round}: the later events start the next batch");
                    assert_eq!(w.count(sql("SELECT COUNT(*) FROM telegram_batches".to_owned())).await, 1);
                    eprintln!(
                        "[real_server] telegram_batch round {round}: {} later events joined the flushed batch, {} started the next one",
                        later.iter().filter(|name| sent.contains(name.as_str())).count(),
                        pending.len(),
                    );
                    db::query!("DELETE FROM telegram_batches").delete().await.expect("a clean round");
                }
            })
            .await;
    });
}
