//! The tools the fork added to run sprints, initiatives and projects by voice (HaTRuM's
//! `CyclesMcpToolsTest`, `InitiativesMcpToolsTest`, `ProjectsMcpToolsTest`).

mod support;

use app::models::User;
use app::modules::cycles::models::{Cycle, CycleResource};
use app::modules::initiatives::models::{Initiative, InitiativeProject};
use app::modules::issues::models::Issue;
use app::modules::projects::models::{
    Project, ProjectActivity, ProjectLabel, ProjectMember, ProjectMilestone, ProjectResource, ProjectTeam,
};
use app::modules::teams::models::{Label, Team};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::mcp::{call_tool, error_text, payload};
use support::{WsFixture, join, two_workspaces};

const TODO: usize = 2;
const DONE: usize = 4;

/// 09:00 of the last day of the sprint most tests use (2 to 15 March).
const LAST_DAY: &str = "2026-03-15T09:00:00Z";

async fn done(app: &Application, user: &User, tool: &str, arguments: Value) -> Value {
    payload(&call_tool(app, user, tool, arguments).await)
}

async fn refused(app: &Application, user: &User, tool: &str, arguments: Value) -> String {
    error_text(&call_tool(app, user, tool, arguments).await).to_owned()
}

async fn member(ws: &WsFixture, role: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    join(&ws.workspace, &user, role).await?;
    Ok(user)
}

fn day(text: &str) -> Timestamp {
    format!("{text}T00:00:00Z").parse().unwrap()
}

async fn sprint(ws: &WsFixture, number: u32, from: &str, to: &str) -> laravel::Result<Cycle> {
    create!(Cycle::factory() {
        team: &ws.team,
        number: number,
        name: format!("Sprint {number}"),
        starts_at: day(from),
        ends_at: day(to),
    })
    .await
}

async fn project(ws: &WsFixture, name: &str, slug: &str) -> laravel::Result<Project> {
    create!(Project::factory() { workspace: &ws.workspace, name: name, slug: slug }).await
}

#[laravel::test]
async fn a_sprint_is_closed_in_two_steps_and_reopened(app: Application) -> laravel::Result<()> {
    app.travel_to(LAST_DAY.parse::<Timestamp>().unwrap());
    let (a, _b) = two_workspaces(&app).await?;
    let cycle = sprint(&a, 1, "2026-03-02", "2026-03-15").await?;
    for (issue, state) in a.issues.iter().zip([TODO, DONE, TODO]) {
        let mut issue = issue.clone();
        update!(issue {
            cycle_id: cycle.id,
            workflow_state_id: a.states[state].id
        })
        .await?;
    }

    // Its last day belongs to it, and one team needs no key.
    assert_eq!(done(&app, &a.user, "cycles-get", json!({})).await["number"], 1);
    let listed = done(
        &app,
        &a.user,
        "cycles-list",
        json!({ "team_key": "AAA", "view": "current" }),
    )
    .await;
    assert_eq!(
        (&listed["count"], &listed["cycles"][0]["is_current"]),
        (&json!(1), &json!(true))
    );

    let text = refused(&app, &a.user, "cycles-close", json!({ "carry_to": "next" })).await;
    assert!(
        text.starts_with("Nothing has been closed. It would close “Sprint 1”"),
        "{text}"
    );
    assert!(
        text.contains("Unfinished issues: 2. They would move to a new sprint"),
        "{text}"
    );
    assert!(cycle.fresh().await?.unwrap().completed_at.is_none());
    assert_eq!(Cycle::query().filter(Cycle::team_id.eq(a.team.id)).count().await?, 1);

    let confirmed = json!({ "team_key": "aaa", "cycle": "actual", "carry_to": "next", "confirm": true });
    let closed = done(&app, &a.user, "cycles-close", confirmed.clone()).await;
    assert_eq!((&closed["moved"], &closed["to_backlog"]), (&json!(2), &json!(0)));
    assert_eq!(closed["next"]["number"], 2);
    assert!(!closed["cycle"]["completed_at"].is_null());
    let text = refused(
        &app,
        &a.user,
        "cycles-close",
        json!({ "cycle": "1", "carry_to": "next", "confirm": true }),
    )
    .await;
    assert!(text.contains("already closed"), "{text}");

    let reopened = done(&app, &a.user, "cycles-update", json!({ "cycle": 1, "reopen": true })).await;
    assert!(reopened["cycle"]["completed_at"].is_null());
    let text = refused(&app, &a.user, "cycles-update", json!({ "cycle": 1, "reopen": true })).await;
    assert!(text.contains("is not closed"), "{text}");
    Ok(())
}

#[laravel::test]
async fn a_sprint_is_named_and_edited(app: Application) -> laravel::Result<()> {
    app.travel_to(LAST_DAY.parse::<Timestamp>().unwrap());
    let (a, b) = two_workspaces(&app).await?;
    let cycle = sprint(&a, 1, "2026-02-02", "2026-02-15").await?;
    sprint(&b, 7, "2026-03-02", "2026-03-15").await?;

    let text = refused(&app, &a.user, "cycles-get", json!({})).await;
    assert_eq!(text, "AAA has no sprint under way. Its sprints: 1 (Sprint 1).");
    for (named, expected) in [
        ("7", "AAA has no sprint 7."),
        ("0", "is not a sprint number"),
        ("next", "is not a sprint number"),
    ] {
        let text = refused(&app, &a.user, "cycles-update", json!({ "cycle": named, "name": "X" })).await;
        assert!(text.contains(expected), "{named}: {text}");
    }

    let changes = json!({ "cycle": "1", "name": "Cobros", "description": "", "ends_at": "2026-02-20" });
    let edited = done(&app, &a.user, "cycles-update", changes).await;
    assert_eq!(edited["cycle"]["name"], "Cobros");
    assert_eq!(edited["cycle"]["ends_at"], "2026-02-20");
    for (changes, expected) in [
        (json!({ "cycle": 1 }), "There is nothing to change"),
        (
            json!({ "cycle": 1, "ends_at": "2026-01-01" }),
            "is before the start date",
        ),
        (json!({ "cycle": 1, "ends_at": "2999-01-01" }), "must be a valid date"),
    ] {
        let text = refused(&app, &a.user, "cycles-update", changes).await;
        assert!(text.contains(expected), "{text}");
    }
    assert_eq!(cycle.fresh().await?.unwrap().ends_at, day("2026-02-20"));

    create!(Team::factory() { workspace: &a.workspace, key: "OPS" }).await?;
    let text = refused(&app, &a.user, "cycles-get", json!({ "number": 1 })).await;
    assert_eq!(text, "Pass team_key. Teams of this workspace: AAA, OPS.");
    Ok(())
}

#[laravel::test]
async fn the_links_of_a_sprint_and_a_project(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let cycle = sprint(&a, 1, "2026-02-02", "2026-02-15").await?;
    let web = project(&a, "Web", "web").await?;
    create!(CycleResource::factory() { cycle_id: cycle.id, kind: "file", name: "acta.pdf" }).await?;

    for (tool, target) in [
        ("cycles-resources", json!({ "cycle": 1 })),
        ("projects-resources", json!({ "project": "web" })),
    ] {
        let with = |mut more: Value| {
            more.as_object_mut()
                .unwrap()
                .extend(target.as_object().unwrap().clone());
            more
        };
        let add = |url: &str| with(json!({ "action": "add", "name": "Panel", "url": url }));
        let reply = done(&app, &a.user, tool, add("https://example.test/panel")).await;
        assert!(
            reply["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|link| link["name"] == "Panel"),
            "{reply}"
        );
        refused(&app, &a.user, tool, add("javascript:alert(1)")).await;
        let text = refused(
            &app,
            &a.user,
            tool,
            with(json!({ "action": "remove", "resource": "Otro" })),
        )
        .await;
        assert!(text.contains("Panel"), "{text}");
        let listed = done(&app, &a.user, tool, with(json!({ "action": "list" }))).await;
        assert_eq!(listed["resources"], reply["resources"]);
    }

    let file = json!({ "action": "remove", "cycle": 1, "resource": "acta.pdf" });
    let text = refused(&app, &a.user, "cycles-resources", file).await;
    assert!(text.contains("is a file"), "{text}");
    done(
        &app,
        &a.user,
        "cycles-resources",
        json!({ "action": "remove", "cycle": 1, "resource": "panel" }),
    )
    .await;
    let left = CycleResource::query().filter(CycleResource::cycle_id.eq(cycle.id));
    assert_eq!(left.pluck(CycleResource::name).await?, ["acta.pdf"]);

    let mut remove = json!({ "action": "remove", "project": "web", "resource": "https://example.test/panel" });
    let text = refused(&app, &a.user, "projects-resources", remove.clone()).await;
    assert!(text.starts_with("Nothing has been removed."), "{text}");
    let links = ProjectResource::query().filter(ProjectResource::project_id.eq(web.id));
    assert_eq!(links.clone().count().await?, 1);
    remove["confirm"] = json!(true);
    assert_eq!(
        done(&app, &a.user, "projects-resources", remove).await["resources"],
        json!([])
    );
    assert_eq!(links.count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn an_initiative_is_edited_and_nested(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let initiative = async |ws: &WsFixture, name: &'static str, slug: &'static str| {
        create!(Initiative::factory() { workspace_id: ws.workspace.id, name: name, slug: slug }).await
    };
    let growth = initiative(&a, "Crecimiento", "crecimiento").await?;
    let sales = initiative(&a, "Ventas en línea", "ventas").await?;
    initiative(&b, "Ajena", "ajena").await?;

    let edited = done(
        &app,
        &a.user,
        "initiatives-update",
        json!({ "initiative": "ventas linea", "state": "completed", "owner": "me", "parent": "crecimiento", "target_date": "2026-06-30" }),
    )
    .await;
    let now = &edited["initiative"];
    assert_eq!(
        (&now["state"], &now["parent"]),
        (&json!("completed"), &json!("crecimiento"))
    );
    assert_eq!(now["owner"], a.user.email.as_str());
    assert!(!now["completed_at"].is_null());

    for (changes, expected) in [
        (
            json!({ "initiative": "crecimiento", "parent": "ventas" }),
            "hangs from it",
        ),
        (
            json!({ "initiative": "crecimiento", "parent": "crecimiento" }),
            "hangs from it",
        ),
        (
            json!({ "initiative": "crecimiento", "parent": "ajena" }),
            "No initiative matches",
        ),
        (
            json!({ "initiative": "crecimiento", "owner": b.user.email }),
            "is not a member",
        ),
        (json!({ "initiative": "crecimiento" }), "There is nothing to change"),
        (json!({ "initiative": "ajena", "name": "Mía" }), "No initiative matches"),
    ] {
        let text = refused(&app, &a.user, "initiatives-update", changes).await;
        assert!(text.contains(expected), "{text}");
    }
    assert_eq!(growth.fresh().await?.unwrap().parent_initiative_id, None);

    let cleared = json!({ "initiative": "ventas", "parent": "", "owner": "", "target_date": "", "state": "active" });
    done(&app, &a.user, "initiatives-update", cleared).await;
    let stored = sales.fresh().await?.unwrap();
    assert_eq!(
        (
            stored.parent_initiative_id,
            stored.owner_user_id,
            stored.target_date,
            stored.completed_at
        ),
        (None, None, None, None)
    );
    Ok(())
}

#[laravel::test]
async fn projects_join_an_initiative_all_or_none(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let initiative = create!(Initiative::factory() { workspace_id: a.workspace.id, name: "Q1", slug: "q1" }).await?;
    project(&a, "Web pública", "web-publica").await?;
    project(&a, "Cobros", "cobros").await?;
    project(&b, "Ajeno", "ajeno").await?;
    let linked = InitiativeProject::query().filter(InitiativeProject::initiative_id.eq(initiative.id));
    let change = |action: &str, projects: Value| json!({ "initiative": "Q1", "action": action, "projects": projects });

    let text = refused(
        &app,
        &a.user,
        "initiatives-projects",
        change("add", json!(["cobros", "ajeno"])),
    )
    .await;
    assert!(text.contains("No project matches “ajeno”"), "{text}");
    assert_eq!(linked.clone().count().await?, 0);

    done(&app, &a.user, "initiatives-projects", change("add", json!(["cobros"]))).await;
    let reply = done(
        &app,
        &a.user,
        "initiatives-projects",
        change("add", json!(["web", "Cobros", "cobros"])),
    )
    .await;
    assert_eq!(reply["summary"], "Linked to “Q1”: Web pública. Already linked: Cobros.");
    let slugs: Vec<&str> = reply["initiative"]["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|project| project["slug"].as_str().unwrap())
        .collect();
    assert_eq!(slugs, ["cobros", "web-publica"]);

    let reply = done(
        &app,
        &a.user,
        "initiatives-projects",
        change("remove", json!(["cobros"])),
    )
    .await;
    assert_eq!(reply["summary"], "Unlinked from “Q1”: Cobros.");
    assert_eq!(linked.count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn a_milestone_is_edited_with_its_trail(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let web = project(&a, "Web", "web").await?;
    let beta = create!(ProjectMilestone::factory() { project: &web, name: "Beta privada" }).await?;
    create!(ProjectMilestone::factory() { project: &web, name: "Beta pública" }).await?;
    let edit = |milestone: &str, mut more: Value| {
        more["project"] = json!("web");
        more["milestone"] = json!(milestone);
        more
    };

    let text = refused(
        &app,
        &a.user,
        "milestones-update",
        edit("beta", json!({ "completed": true })),
    )
    .await;
    assert!(text.contains("Beta privada") && text.contains("Beta pública"), "{text}");
    let changes = json!({ "name": "Beta", "target_date": "2026-05-01", "completed": true });
    let reply = done(&app, &a.user, "milestones-update", edit("privada", changes)).await;
    assert_eq!(reply["milestone"]["target_date"], "2026-05-01");
    assert!(!reply["milestone"]["completed_at"].is_null());
    let by_id = edit(&beta.id.to_string(), json!({ "target_date": "", "completed": false }));
    done(&app, &a.user, "milestones-update", by_id).await;
    let stored = beta.fresh().await?.unwrap();
    assert_eq!(
        (stored.name.as_str(), stored.target_date, stored.completed_at),
        ("Beta", None, None)
    );
    assert!(
        ProjectActivity::query()
            .filter(ProjectActivity::project_id.eq(web.id))
            .exists()
            .await?
    );
    Ok(())
}

#[laravel::test]
async fn a_project_goes_to_the_trash_comes_back_and_is_deleted(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let web = project(&a, "Web pública", "web").await?;
    let mut issue = a.issues[0].clone();
    update!(issue { project_id: web.id }).await?;
    let trashed = async || -> laravel::Result<bool> {
        Ok(web.fresh().await?.is_some_and(|project| project.deleted_at.is_some()))
    };
    let guest = member(&a, "guest").await?;
    let editor = member(&a, "member").await?;

    let sure = json!({ "project": "web", "confirm": true });
    refused(&app, &guest, "projects-trash", sure.clone()).await;
    for arguments in [
        json!({ "project": "web" }),
        json!({ "project": "publica", "confirm": true }),
    ] {
        let text = refused(&app, &editor, "projects-trash", arguments).await;
        assert!(
            text.starts_with("Nothing has been moved.") && text.contains("issues: 1"),
            "{text}"
        );
    }
    assert!(!trashed().await?);
    let text = refused(&app, &a.user, "projects-delete", sure.clone()).await;
    assert!(text.contains("is not in the trash"), "{text}");

    assert_eq!(
        done(&app, &editor, "projects-trash", sure.clone()).await["trashed_issues"],
        1
    );
    assert!(trashed().await?);
    refused(&app, &guest, "projects-restore", json!({ "project": "web" })).await;
    done(&app, &editor, "projects-restore", json!({ "project": "web pública" })).await;
    assert!(!trashed().await?);
    assert!(issue.fresh().await?.unwrap().deleted_at.is_none());

    done(&app, &editor, "projects-trash", sure.clone()).await;
    refused(&app, &editor, "projects-delete", sure.clone()).await;
    let text = refused(&app, &a.user, "projects-delete", json!({ "project": "web" })).await;
    assert!(
        text.starts_with("Nothing has been deleted.") && text.contains("FOREVER"),
        "{text}"
    );
    assert!(trashed().await?);
    assert_eq!(done(&app, &a.user, "projects-delete", sure).await["orphaned_issues"], 1);
    assert!(web.fresh().await?.is_none());
    Ok(())
}

#[laravel::test]
async fn labels_and_members_of_a_project(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    let web = project(&a, "Web", "web").await?;
    let ops = create!(Team::factory() { workspace: &a.workspace, key: "OPS" }).await?;
    for team in [&a.team, &ops] {
        a.door()
            .await?
            .pivot(ProjectTeam::project_id, web.id, ProjectTeam::team_id)
            .attach(&[team.id])
            .await?;
        create!(Label::factory() { team: team, name: "Diseño" }).await?;
    }
    let label = |action: &str, more: Value| {
        let mut arguments = json!({ "project": "web", "action": action, "label": "diseno" });
        arguments
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        arguments
    };
    let text = refused(&app, &a.user, "projects-labels", label("add", json!({}))).await;
    assert!(text.contains("Diseño (AAA)") && text.contains("Diseño (OPS)"), "{text}");
    let reply = done(
        &app,
        &a.user,
        "projects-labels",
        label("add", json!({ "team_key": "ops" })),
    )
    .await;
    assert_eq!(reply["labels"][0]["team_key"], "OPS");
    done(&app, &a.user, "projects-labels", label("remove", json!({}))).await;
    assert!(
        !ProjectLabel::query()
            .filter(ProjectLabel::project_id.eq(web.id))
            .exists()
            .await?
    );

    let person = member(&a, "member").await?;
    let who = |action: &str, user: &str| json!({ "project": "web", "action": action, "user": user });
    let reply = done(&app, &a.user, "projects-members", who("add", &person.email)).await;
    assert_eq!(reply["members"][0]["role"], "contributor");
    let again = done(&app, &a.user, "projects-members", who("add", &person.email)).await;
    assert!(again["summary"].as_str().unwrap().contains("already"), "{again}");
    let text = refused(&app, &a.user, "projects-members", who("add", &b.user.email)).await;
    assert!(text.contains("is not a member"), "{text}");
    done(&app, &a.user, "projects-members", who("remove", &person.email)).await;
    assert!(
        !ProjectMember::query()
            .filter(ProjectMember::project_id.eq(web.id))
            .exists()
            .await?
    );
    Ok(())
}

#[laravel::test]
async fn the_backlog_is_reordered(app: Application) -> laravel::Result<()> {
    let (a, _b) = two_workspaces(&app).await?;
    let web = project(&a, "Web", "web").await?;
    for (issue, place) in a.issues.iter().zip(1_u64..) {
        let mut issue = issue.clone();
        update!(issue {
            project_id: web.id,
            sort_order: place
        })
        .await?;
    }
    let order = |order: Value, at: &str| json!({ "project": "web", "order": order, "at": at });
    let stored = async || {
        Issue::query()
            .filter(Issue::project_id.eq(web.id))
            .order_by(Issue::sort_order)
            .pluck(Issue::number)
            .await
    };

    let reply = done(&app, &a.user, "backlog-reorder", order(json!(["aaa 3"]), "top")).await;
    assert_eq!(reply["backlog"][0]["identifier"], "AAA-3");
    assert_eq!(stored().await?, [3, 1, 2]);
    done(
        &app,
        &a.user,
        "backlog-reorder",
        order(json!(["AAA-3", "AAA-1"]), "bottom"),
    )
    .await;
    assert_eq!(stored().await?, [2, 3, 1]);
    for (wrong, expected) in [
        (json!(["AAA-1", "AAA-99"]), "“AAA-99” is not an open issue"),
        (json!(["BBB-1"]), "is not an open issue"),
        (json!(["AAA-1", "aaa1"]), "appears twice"),
    ] {
        let text = refused(&app, &a.user, "backlog-reorder", order(wrong, "top")).await;
        assert!(text.contains(expected), "{text}");
    }
    assert_eq!(stored().await?, [2, 3, 1]);
    Ok(())
}

/// Every tool that names something of a workspace, naming the other one's.
#[laravel::test]
async fn nothing_of_another_workspace_can_be_named(app: Application) -> laravel::Result<()> {
    let (a, b) = two_workspaces(&app).await?;
    project(&a, "Web", "web").await?;
    let secret = project(&b, "Secreto", "secreto").await?;
    let mut gone = project(&b, "Perdido", "perdido").await?;
    update!(gone {
        deleted_at: laravel::now()
    })
    .await?;
    let cycle = sprint(&b, 1, "2026-03-02", "2026-03-15").await?;
    let sure = |arguments: Value| {
        let mut arguments = arguments;
        arguments["confirm"] = json!(true);
        arguments
    };

    let project = "secreto";
    let team_key = "BBB";
    for (tool, arguments) in [
        ("projects-trash", sure(json!({ "project": project }))),
        ("projects-delete", sure(json!({ "project": "perdido" }))),
        ("projects-restore", json!({ "project": "perdido" })),
        (
            "projects-labels",
            json!({ "project": project, "action": "add", "label": "x" }),
        ),
        (
            "projects-members",
            json!({ "project": project, "action": "add", "user": "me" }),
        ),
        ("projects-resources", json!({ "project": project, "action": "list" })),
        (
            "milestones-update",
            json!({ "project": project, "milestone": "x", "name": "y" }),
        ),
        ("backlog-reorder", json!({ "project": project, "order": ["BBB-1"] })),
        ("cycles-get", json!({ "team_key": team_key })),
        (
            "cycles-update",
            json!({ "team_key": team_key, "cycle": 1, "name": "x" }),
        ),
        (
            "cycles-close",
            sure(json!({ "team_key": team_key, "cycle": 1, "carry_to": "backlog" })),
        ),
        (
            "cycles-resources",
            json!({ "team_key": team_key, "cycle": 1, "action": "list" }),
        ),
        ("teams-members", json!({ "team_key": team_key, "action": "list" })),
        ("views-save", json!({ "name": "x", "filters": { "project": project } })),
        (
            "views-save",
            json!({ "name": "x", "scope": "team", "team_key": team_key }),
        ),
    ] {
        let text = refused(&app, &a.user, tool, arguments).await;
        assert!(!text.contains("Secreto") && !text.contains("Perdido"), "{tool}: {text}");
    }
    assert!(secret.fresh().await?.unwrap().deleted_at.is_none());
    assert!(gone.fresh().await?.unwrap().deleted_at.is_some());
    assert_eq!(cycle.fresh().await?.unwrap().completed_at, None);
    Ok(())
}
