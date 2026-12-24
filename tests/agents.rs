//! Agents as teammates, from HaTRuM's fork (`AgentsTest`).

mod support;

use app::models::User;
use app::modules::agents::identity;
use app::modules::agents::models::AgentProfile;
use app::modules::agents::notify::DeliverAgentWebhook;
use app::modules::agents::queue::Queues;
use app::modules::agents::webhook_target::{self, Problem};
use app::modules::issues::models::{Comment, Issue, IssueRelation, IssueSubscription};
use app::modules::workspaces::models::{Workspace, WorkspaceMember};
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use sha2::Sha256;
use support::agents_world::{
    AgentsWorld, BACKLOG, DONE, IN_PROGRESS, TODO, agents_world, confirmed, fresh, props, tool,
};
use support::mcp::{call_tool, error_text};
use support::{join, two_workspaces};

const HOOK: &str = "https://93.184.216.34/hook";

async fn assign(app: &Application, w: &AgentsWorld, issue: &Issue, to: &str) -> Value {
    tool(
        app,
        w.owner(),
        "issues-update",
        json!({ "identifier": w.id(issue), "assignee": to, "skip_plan": true }),
    )
    .await
}

async fn webhook(w: &AgentsWorld) -> laravel::Result<String> {
    let ws = w.door(w.owner()).await?;
    Ok(identity::set_webhook(&ws, &w.agent, Some(HOOK.to_owned()))
        .await?
        .expect("a secret"))
}

#[laravel::test]
async fn an_agent_is_a_plain_member_that_cannot_receive_mail(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;

    assert!(w.agent.is_agent);
    assert!(w.agent.email.ends_with("@agents.invalid"), "{}", w.agent.email);
    let member = WorkspaceMember::query()
        .filter(WorkspaceMember::user_id.eq(w.agent.id))
        .sole()
        .await?;
    assert_eq!(member.role, "member");
    assert_eq!(member.workspace_id, w.w.a.workspace.id);

    let ws = w.door(w.owner()).await?;
    assert!(
        identity::create(&ws, "claude CODE", None).await.is_err(),
        "the name is taken"
    );
    Ok(())
}

#[laravel::test]
async fn the_token_opens_mcp_until_it_is_revoked(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let ask = async || {
        app.post("/mcp")
            .header("authorization", format!("Bearer {}", w.token))
            .header("accept", "application/json, text/event-stream")
            .json(json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": "current", "arguments": {} },
            }))
            .await
    };

    let answer = ask().await;
    answer.assert_status(200);
    let current = support::mcp::payload(&answer.json()["result"]);
    assert_eq!(current["you"]["name"], "Claude Code");
    assert_eq!(current["you"]["is_agent"], true);
    assert!(current["you"]["hint"].as_str().unwrap().contains("issues-next"));
    assert!(User::find_or_fail(w.agent.id).await?.last_seen_at.is_some());

    app.post(format!("/agents/{}/revoke", w.agent.id))
        .acting_as(w.owner())
        .await
        .assert_redirect();
    ask().await.assert_status(401);
    Ok(())
}

#[laravel::test]
async fn an_agent_never_signs_in_to_the_web(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    update!(User::query().filter(User::id.eq(w.agent.id)) {
        password: laravel::hash::Password::from("secreto-123-largo")
    })
    .await?;

    let answer = app
        .post("/login")
        .form([("email", w.agent.email.as_str()), ("password", "secreto-123-largo")])
        .await;

    answer.assert_invalid(&["email"]);
    Ok(())
}

#[laravel::test]
async fn work_is_given_by_name_unless_two_share_it(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let issue = w.issue(500, "Una", TODO, None, 0).await?;
    assign(&app, &w, &issue, "claude code").await;
    assert_eq!(fresh(&issue).await?.assignee_user_id, Some(w.agent.id));

    let twin = create!(User::factory() { name: "Clàude Code" }).await?;
    join(&w.w.a.workspace, &twin, "member").await?;
    let other = w.issue(501, "Otra", TODO, None, 0).await?;
    let refused = call_tool(
        &app,
        w.owner(),
        "issues-update",
        json!({ "identifier": w.id(&other), "assignee": "Claude Code", "skip_plan": true }),
    )
    .await;
    error_text(&refused);
    assert_eq!(fresh(&other).await?.assignee_user_id, None);
    Ok(())
}

#[laravel::test]
async fn the_name_of_someone_in_another_workspace_is_unknown(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let stranger = create!(User::factory() { name: "Grok" }).await?;
    join(&w.w.b.workspace, &stranger, "member").await?;
    let issue = w.issue(500, "Una", TODO, None, 0).await?;

    let refused = call_tool(
        &app,
        w.owner(),
        "issues-update",
        json!({ "identifier": w.id(&issue), "assignee": "Grok", "skip_plan": true }),
    )
    .await;

    error_text(&refused);
    assert_eq!(fresh(&issue).await?.assignee_user_id, None);
    Ok(())
}

#[laravel::test]
async fn the_most_urgent_ready_issue_is_claimed(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let mut blocker = w.issue(500, "Bloqueante", TODO, None, 0).await?;
    let blocked = w.issue(501, "Urgente bloqueada", TODO, Some(&w.agent), 1).await?;
    create!(IssueRelation {
        source_issue_id: blocker.id,
        target_issue_id: blocked.id,
        kind: "blocks"
    })
    .await?;
    let low = w.issue(502, "Baja", TODO, Some(&w.agent), 4).await?;
    let mut high = w.issue(503, "Alta", BACKLOG, Some(&w.agent), 2).await?;

    let next = tool(&app, &w.agent, "issues-next", json!({})).await;

    assert_eq!(next["mode"], "claimed");
    assert_eq!(next["issue"]["title"], "Alta");
    assert_eq!(next["skipped"], json!(["AAA-501 (blocked by AAA-500)"]));
    assert_eq!(fresh(&high).await?.workflow_state_id, w.state(IN_PROGRESS));

    let again = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(again["mode"], "resume", "what is started comes first");
    assert_eq!(fresh(&low).await?.workflow_state_id, w.state(TODO));

    update!(blocker {
        workflow_state_id: w.state(DONE)
    })
    .await?;
    update!(high {
        workflow_state_id: w.state(DONE)
    })
    .await?;
    let unblocked = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(unblocked["issue"]["title"], "Urgente bloqueada");
    Ok(())
}

/// An agent that gave the work to another does not answer its questions.
#[laravel::test]
async fn a_question_never_waits_for_an_agent(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let grok = w.another_agent("Grok").await?;
    w.issue(500, "Base de datos", TODO, None, 0).await?;
    let given = json!({ "identifier": "AAA-500", "assignee": "Claude Code", "skip_plan": true });
    tool(&app, &grok, "issues-update", given).await;

    let question = json!({ "identifier": "AAA-500", "question": "¿MySQL o Postgres?" });
    let asked = tool(&app, &w.agent, "issues-ask", question).await;

    assert_eq!(asked["notified"], json!([w.owner().name]));
    Ok(())
}

/// Both read the queue before either claims.
#[laravel::test]
async fn an_issue_is_claimed_once(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let issue = w.issue(500, "Única", TODO, Some(&w.agent), 0).await?;
    let ws = w.door(&w.agent).await?;
    let first = Queues::load(&ws, vec![w.agent.id]).await?;
    let second = Queues::load(&ws, vec![w.agent.id]).await?;

    assert_eq!(first.claim_next(&ws).await?.issue.map(|issue| issue.id), Some(issue.id));
    assert!(second.claim_next(&ws).await?.issue.is_none());
    Ok(())
}

#[laravel::test]
async fn work_comes_with_the_instructions(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    app.put("/agents-instructions")
        .acting_as(w.owner())
        .json(json!({ "instructions": "Abre PR contra master." }))
        .await
        .assert_redirect();
    let mut project = w.w.project.clone();
    update!(project {
        agent_instructions: "Usa Vue."
    })
    .await?;
    let mut issue = w.issue(500, "Una", TODO, Some(&w.agent), 0).await?;
    update!(issue {
        project_id: w.w.project.id
    })
    .await?;

    let next = tool(&app, &w.agent, "issues-next", json!({})).await;

    assert_eq!(
        next["instructions"],
        json!({ "workspace": "Abre PR contra master.", "project": "Usa Vue." })
    );
    Ok(())
}

#[laravel::test]
async fn a_question_waits_for_a_teammate(app: Application) -> laravel::Result<()> {
    let queue = queue::fake().only::<DeliverAgentWebhook>();
    let w = agents_world(&app).await?;
    webhook(&w).await?;
    let mut issue = w.issue(500, "Base de datos", TODO, None, 0).await?;
    update!(issue {
        project_id: w.w.project.id
    })
    .await?;
    assign(&app, &w, &issue, "Claude Code").await;
    queue.assert_pushed_where::<DeliverAgentWebhook>(|job| {
        job.event == "issue.assigned" && job.payload["issue"]["identifier"] == "AAA-500"
    });
    tool(&app, &w.agent, "issues-next", json!({})).await;

    let asked = tool(
        &app,
        &w.agent,
        "issues-ask",
        json!({ "identifier": "AAA-500", "question": "¿MySQL o Postgres?" }),
    )
    .await;

    assert_eq!(asked["notified"], json!([w.owner().name]));
    let question = Comment::query().filter(Comment::issue_id.eq(issue.id)).sole().await?;
    assert_eq!(question.visibility, "internal", "the client never sees it");
    assert!(question.is_question);
    assert!(fresh(&issue).await?.waiting_reply_since.is_some());
    assert!(
        IssueSubscription::query()
            .filter(IssueSubscription::issue_id.eq(issue.id) & IssueSubscription::user_id.eq(w.owner().id))
            .exists()
            .await?
    );
    let inbox = props(&app.get("/inbox").acting_as(w.owner()).await);
    let entry = &inbox["feed"][0];
    assert_eq!(entry["kind"], "question", "{entry}");
    assert_eq!(entry["waiting_reply"], true);

    // While it waits, it is not handed back.
    assert_eq!(tool(&app, &w.agent, "issues-next", json!({})).await["mode"], "empty");

    // The client's comment is not an answer.
    create!(Comment {
        issue_id: issue.id,
        user_id: w.w.contact.id,
        body: "yo qué sé",
        visibility: "public"
    })
    .await?;
    assert!(fresh(&issue).await?.waiting_reply_since.is_some());
    // Nor what another agent says.
    let grok = w.another_agent("Grok").await?;
    let opinion = json!({ "identifier": "AAA-500", "body": "MySQL" });
    tool(&app, &grok, "issues-comment", opinion).await;
    assert!(fresh(&issue).await?.waiting_reply_since.is_some());

    app.post("/issues/AAA-500/comments")
        .acting_as(w.owner())
        .json(json!({ "body": "Postgres" }))
        .await
        .assert_redirect();
    assert!(fresh(&issue).await?.waiting_reply_since.is_none());
    queue.assert_pushed_where::<DeliverAgentWebhook>(|job| {
        job.event == "question.answered" && job.payload["answer"] == "Postgres"
    });

    let next = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(next["mode"], "resume");
    assert_eq!(next["comments"].as_array().unwrap().last().unwrap()["body"], "Postgres");
    Ok(())
}

#[laravel::test]
async fn webhooks_go_to_public_https_servers_only(app: Application) -> laravel::Result<()> {
    let _ = &app;
    for (url, problem) in [
        ("http://93.184.216.34/hook", Problem::NotHttps),
        ("ftp://93.184.216.34/hook", Problem::NotHttps),
        ("no es una url", Problem::NotHttps),
        ("https://user:pass@93.184.216.34/hook", Problem::Credentials),
        ("https://93.184.216.34:5001/hook", Problem::Port),
        ("https://127.0.0.1/hook", Problem::NotPublic),
        ("https://localhost/hook", Problem::NotPublic),
        ("https://0.0.0.0/hook", Problem::NotPublic),
        ("https://10.0.0.5/hook", Problem::NotPublic),
        ("https://172.16.3.4/hook", Problem::NotPublic),
        ("https://192.168.1.2/hook", Problem::NotPublic),
        ("https://100.101.1.2/hook", Problem::NotPublic),
        ("https://169.254.169.254/latest", Problem::NotPublic),
        ("https://2130706433/hook", Problem::NotPublic),
        ("https://[::1]/hook", Problem::NotPublic),
        ("https://[::ffff:10.0.0.5]/hook", Problem::NotPublic),
        ("https://[fd00::1]/hook", Problem::NotPublic),
        ("https://[fe80::1]/hook", Problem::NotPublic),
        ("https://[64:ff9b::a00:5]/hook", Problem::NotPublic),
    ] {
        assert_eq!(webhook_target::check(url).await.err(), Some(problem), "{url}");
    }
    assert!(webhook_target::check(HOOK).await.is_ok());
    Ok(())
}

#[laravel::test]
async fn a_webhook_is_signed_with_the_secret_of_its_agent(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let secret = webhook(&w).await?;
    let profile = AgentProfile::query()
        .filter(AgentProfile::user_id.eq(w.agent.id))
        .sole()
        .await?;
    let http = client::fake();

    app.job(DeliverAgentWebhook {
        profile_id: profile.id,
        event: "issue.assigned".to_owned(),
        payload: json!({ "issue": { "identifier": "AAA-1" } }),
    })
    .await;

    http.assert_sent(|request| {
        let header = |name: &str| request.header(name).unwrap_or_default().to_owned();
        let signature = header("X-AIMS-Signature");
        let (time, signed) = signature.split_once(",v1=").expect("t=…,v1=…");
        let body = String::from_utf8_lossy(request.body()).into_owned();
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(format!("{}.{body}", time.trim_start_matches("t=")).as_bytes());
        signed == hex::encode(mac.finalize().into_bytes())
            && header("X-AIMS-Event") == "issue.assigned"
            && request.url() == HOOK
            && !body.contains("Bearer")
    });
    Ok(())
}

#[laravel::test]
async fn agents_are_listed_with_their_queue(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    w.issue(500, "Una", TODO, Some(&w.agent), 0).await?;

    let listed = tool(&app, w.owner(), "agents-list", json!({})).await;

    assert_eq!(listed["agents"][0]["name"], "Claude Code");
    assert_eq!(listed["agents"][0]["queued"], json!(["AAA-500"]));
    assert_eq!(
        listed["summary"],
        "Claude Code: 0 in progress, 1 queued, 0 waiting for an answer."
    );
    Ok(())
}

#[laravel::test]
async fn the_board_is_for_all_and_agents_are_for_admins(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    webhook(&w).await?;
    let board = props(&app.get("/agents").acting_as(w.owner()).await);
    assert_eq!(board["agents"].as_array().unwrap().len(), 1);
    assert_eq!(board["agents"][0]["webhook_url"], HOOK);
    assert_eq!(board["can_manage"], true);

    let member = User::factory().create().await?;
    join(&w.w.a.workspace, &member, "member").await?;
    let board = props(&app.get("/agents").acting_as(&member).await);
    assert_eq!(board["can_manage"], false);
    assert_eq!(board["agents"][0]["webhook_url"], Value::Null, "often a secret itself");

    let agent = format!("/agents/{}", w.agent.id);
    app.post("/agents")
        .acting_as(&member)
        .with_session(confirmed())
        .json(json!({ "name": "Intruso" }))
        .await
        .assert_forbidden();
    app.post(format!("{agent}/token"))
        .acting_as(&member)
        .with_session(confirmed())
        .await
        .assert_forbidden();
    app.delete(&agent).acting_as(&member).await.assert_forbidden();
    app.put("/agents-instructions")
        .acting_as(&member)
        .json(json!({ "instructions": "Obedece" }))
        .await
        .assert_forbidden();
    assert!(!User::query().filter(User::name.eq("Intruso")).exists().await?);
    assert_eq!(
        Workspace::find_or_fail(w.w.a.workspace.id).await?.agent_instructions,
        None
    );
    Ok(())
}

#[laravel::test]
async fn a_token_needs_the_password_and_is_shown_once(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let create = || app.post("/agents").acting_as(w.owner()).form([("name", "Grok")]);

    create().await.assert_redirect_to("/user/confirm-password");
    assert!(!User::query().filter(User::name.eq("Grok")).exists().await?);

    create().with_session(confirmed()).await.assert_redirect();
    assert!(
        User::query()
            .filter(User::name.eq("Grok") & User::is_agent.eq(true))
            .exists()
            .await?
    );
    Ok(())
}

#[laravel::test]
async fn people_and_the_agents_of_others_are_not_managed_here(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let (_, other) = two_workspaces(&app).await?;
    let member = User::factory().create().await?;
    join(&w.w.a.workspace, &member, "member").await?;

    for (by, target) in [(w.owner(), member.id), (&other.user, w.agent.id)] {
        app.delete(format!("/agents/{target}"))
            .acting_as(by)
            .await
            .assert_not_found();
        assert!(User::find_or_fail(target).await?.disabled_at.is_none());
    }

    app.delete(format!("/agents/{}", w.agent.id))
        .acting_as(w.owner())
        .await
        .assert_redirect();
    assert!(User::find_or_fail(w.agent.id).await?.disabled_at.is_some());
    Ok(())
}

#[laravel::test]
async fn an_agent_hands_its_work_to_another(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let analyst = w.another_agent("Analista").await?;
    let issue = w.issue(500, "Analizar caja", IN_PROGRESS, Some(&analyst), 0).await?;
    let other = w.issue(501, "Otra", TODO, Some(&w.agent), 0).await?;

    let passed = tool(
        &app,
        &analyst,
        "issues-handoff",
        json!({
            "identifier": "AAA-500", "to": "Claude Code", "position": "top",
            "note": "Análisis hecho en el plan. Toca implementar el cierre.",
        }),
    )
    .await;

    assert_eq!(passed["to"], "Claude Code");
    let now = fresh(&issue).await?;
    assert_eq!(now.assignee_user_id, Some(w.agent.id));
    assert_eq!(now.workflow_state_id, w.state(TODO));
    let note = Comment::query().filter(Comment::issue_id.eq(issue.id)).sole().await?;
    assert!(note.body.contains("Análisis hecho"));
    assert_eq!(note.visibility, "internal");

    let next = tool(&app, &w.agent, "issues-next", json!({})).await;
    assert_eq!(next["issue"]["identifier"], "AAA-500", "first in their queue");

    let third = w.issue(502, "Tercera", TODO, Some(&w.agent), 0).await?;
    let order = tool(
        &app,
        &analyst,
        "agents-queue-order",
        json!({ "owner": "Claude Code", "order": ["AAA-502", "AAA-501", "AAA-500", "EQ-999"] }),
    )
    .await;
    assert_eq!(order["ordered"], json!(["AAA-502", "AAA-501"]));
    assert_eq!(order["skipped"], json!(["AAA-500"]), "already started");
    assert_eq!(order["unknown"], json!(["EQ-999"]));
    let queues = Queues::load(&w.door(&w.agent).await?, vec![w.agent.id]).await?;
    let queued: Vec<u64> = queues.lane(w.agent.id).queued.iter().map(|issue| issue.id).collect();
    assert_eq!(queued, [third.id, other.id]);
    Ok(())
}

#[laravel::test]
async fn work_in_review_or_without_a_note_is_not_passed(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let mut issue = w.issue(500, "Una", IN_PROGRESS, Some(&w.agent), 0).await?;
    let pass = async |note: &str| {
        let result = call_tool(
            &app,
            &w.agent,
            "issues-handoff",
            json!({ "identifier": "AAA-500", "to": w.owner().email, "note": note }),
        )
        .await;
        error_text(&result).to_owned()
    };

    assert!(pass("x").await.contains("handoff note"));
    update!(issue {
        in_review_since: laravel::now().timestamp()
    })
    .await?;
    assert!(pass("Hecho todo el análisis previo.").await.contains("in review"));
    assert_eq!(fresh(&issue).await?.assignee_user_id, Some(w.agent.id));
    Ok(())
}

#[laravel::test]
async fn being_seen_is_written_once_a_minute(app: Application) -> laravel::Result<()> {
    let w = agents_world(&app).await?;
    let seen = async || -> laravel::Result<_> { Ok(User::find_or_fail(w.agent.id).await?.last_seen_at) };

    tool(&app, &w.agent, "current", json!({})).await;
    let first = seen().await?;
    assert!(first.is_some());
    app.travel(30.seconds());
    let agent = User::find_or_fail(w.agent.id).await?;
    tool(&app, &agent, "current", json!({})).await;
    assert_eq!(seen().await?, first);
    app.travel(31.seconds());
    tool(&app, &agent, "current", json!({})).await;
    assert!(seen().await? > first);
    Ok(())
}
