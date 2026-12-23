//! `APP_LOCALE=es`: what the server says is in Spanish, and nothing in the code is left without a
//! translation. The rest of the suite runs in English, the language of the PHP answers it replays.

mod support;

use std::collections::BTreeSet;
use std::path::Path;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::teams::models::{Team, WorkflowState};
use app::modules::teams::provisioner::{NewTeam, create_team};
use laravel::model::update;
use laravel::testing::prelude::*;
use regex::Regex;
use serde_json::{Value, json};
use support::mcp::{call_tool, payload};
use support::{join, two_workspaces};

#[path = "../database/migrations/2026_12_23_180100_teams_rename_default_workflow_states_to_spanish.rs"]
mod rename_states;
#[path = "../database/migrations/2026_12_23_180000_apply_warm_palette_to_default_colors.rs"]
mod warm_palette;

fn in_spanish() -> Application {
    app::testing::configure().with_env("APP_LOCALE", "es").create()
}

fn translations() -> serde_json::Map<String, Value> {
    let json = include_str!("../lang/es.json");
    serde_json::from_str(json).unwrap()
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let placeholder = Regex::new(r":[a-z_]+").unwrap();
    placeholder.find_iter(text).map(|m| m.as_str().to_owned()).collect()
}

fn sources(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "rs" || extension == "html")
        {
            found.push(std::fs::read_to_string(path).unwrap());
        }
    }
}

/// Every text handed to the translator, or to the validator as a message, has its Spanish version.
#[test]
fn every_text_in_the_code_is_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    sources(&root.join("resources/views"), &mut files);
    let text = Regex::new(
        r#"(?s)(?:lang::get!\(|\.message\(|\.reject\(|invalid = |require_admin\(|require_editor\(|__\()\s*"((?:[^"\\]|\\.)*)""#,
    )
    .unwrap();

    let known = translations();
    let mut texts = 0;
    let mut missing = BTreeSet::new();
    for source in &files {
        for found in text.captures_iter(source) {
            let english = found[1].replace("\\\"", "\"").replace("\\n", "\n");
            texts += 1;
            let already_spanish = english.starts_with("Los ") || english.starts_with("Solo ");
            if !already_spanish && !known.contains_key(&english) {
                missing.insert(english);
            }
        }
    }

    for (_, summary) in app::modules::issues::inbox_feed::SUMMARIES {
        if !known.contains_key(summary) {
            missing.insert(summary.to_owned());
        }
    }

    assert!(texts > 100, "the pattern found only {texts} texts");
    assert_eq!(missing, BTreeSet::new());
}

#[test]
fn translations_are_complete_and_keep_their_placeholders() {
    for (english, spanish) in translations() {
        let forms: Vec<&str> = match &spanish {
            Value::Object(forms) => forms.values().filter_map(Value::as_str).collect(),
            other => vec![other.as_str().unwrap()],
        };
        for form in forms {
            assert!(!form.is_empty(), "{english}");
            assert_eq!(placeholders(form), placeholders(&english), "{english}");
        }
    }
}

#[laravel::test(app = in_spanish)]
async fn validation_and_its_field_names_are_in_spanish(app: Application) {
    app.get("/login").await.assert_see_html(r#"<html lang="es""#);
    app.post("/login")
        .json(json!({ "password": "x" }))
        .await
        .assert_json_path("errors.email.0", "El campo correo electrónico es obligatorio.");
    app.post("/login")
        .json(json!({ "email": "nobody@example.test", "password": "x" }))
        .await
        .assert_json_path(
            "errors.email.0",
            "Estas credenciales no coinciden con nuestros registros.",
        );
}

async fn new_team(ws: &CurrentWorkspace) -> laravel::Result<Team> {
    create_team(
        ws,
        NewTeam {
            name: "Diseño".to_owned(),
            key: Some("DIS".to_owned()),
            color: None,
            icon: None,
        },
    )
    .await
}

async fn states(ws: &CurrentWorkspace, team: &Team) -> laravel::Result<Vec<String>> {
    ws.query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .pluck(WorkflowState::name)
        .await
}

const SPANISH_STATES: [&str; 6] = ["Por revisar", "Backlog", "Pendiente", "En curso", "Hecho", "Cancelada"];

#[laravel::test(app = in_spanish)]
async fn a_new_team_has_spanish_states_that_mcp_also_finds_in_english(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let user = User::factory().create().await?;
    join(&a.workspace, &user, "member").await?;
    let ws = a.door().await?;
    let team = new_team(&ws).await?;
    assert_eq!(states(&ws, &team).await?, SPANISH_STATES);
    assert_eq!(team.color, app::palette::ENTITY);
    let colors = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id))
        .order_by(WorkflowState::position)
        .pluck(WorkflowState::color)
        .await?;
    assert_eq!(
        colors,
        ["#e09a1a", "#a8a29e", "#8a837d", "#d97706", "#3f8f5f", "#b0a59c"]
    );

    let slug = &a.workspace.slug;
    let created = call_tool(
        &app,
        &user,
        "issues-create",
        json!({ "workspace_slug": slug, "team_key": "DIS", "title": "Logo", "state": "Todo", "skip_plan": true, "skip_scrum": true }),
    )
    .await;
    let identifier = payload(&created)["identifier"].as_str().unwrap().to_owned();
    for (said, state) in [
        ("In Progress", "En curso"),
        ("done", "Hecho"),
        ("pendiente", "Pendiente"),
        (" Terminada ", "Hecho"),
        ("Triage", "Por revisar"),
    ] {
        let moved = call_tool(
            &app,
            &user,
            "issues-transition",
            json!({ "workspace_slug": slug, "identifier": identifier, "to": said }),
        )
        .await;
        assert_eq!(payload(&moved)["state"], state, "{said}");
    }
    let updated = call_tool(
        &app,
        &user,
        "issues-update",
        json!({ "workspace_slug": slug, "identifier": identifier, "state": "Done", "skip_plan": true }),
    )
    .await;
    assert_eq!(updated["isError"], false, "{updated}");
    let read = call_tool(
        &app,
        &user,
        "issues-get",
        json!({ "workspace_slug": slug, "identifier": identifier }),
    )
    .await;
    assert_eq!(payload(&read)["state"], "Hecho");
    assert_eq!(payload(&read)["priority"], "Sin prioridad");

    // The team's own name wins over what the word usually means...
    let mut backlog = ws
        .query::<WorkflowState>()
        .filter(WorkflowState::team_id.eq(team.id) & WorkflowState::kind.eq("backlog"))
        .first_or_fail()
        .await?;
    update!(backlog { name: "Done" }).await?;
    let moved = call_tool(
        &app,
        &user,
        "issues-transition",
        json!({ "workspace_slug": slug, "identifier": identifier, "to": "Done" }),
    )
    .await;
    assert_eq!(payload(&moved)["state_type"], "backlog");
    Ok(())
}

#[laravel::test]
async fn the_migrations_change_defaults_and_leave_what_somebody_chose(app: Application) -> laravel::Result<()> {
    let (a, _) = two_workspaces(&app).await?;
    let ws = a.door().await?;
    let team = new_team(&ws).await?;
    let of_kind = async |kind: &str| {
        ws.query::<WorkflowState>()
            .filter(WorkflowState::team_id.eq(team.id) & WorkflowState::kind.eq(kind))
            .first_or_fail()
            .await
    };
    let mut unstarted = of_kind("unstarted").await?;
    update!(unstarted { color: "#475569" }).await?;
    let mut started = of_kind("started").await?;
    update!(started {
        name: "Doing",
        color: "#123456"
    })
    .await?;
    // The default name of another type is somebody's choice...
    let mut canceled = of_kind("canceled").await?;
    update!(canceled {
        name: "Done",
        color: "#EF4444"
    })
    .await?;

    laravel::db::transaction(async |tx| {
        warm_palette::migrate(tx).await?;
        rename_states::migrate(tx).await
    })
    .await?;

    assert_eq!(
        states(&ws, &team).await?,
        ["Por revisar", "Backlog", "Pendiente", "Doing", "Hecho", "Done"]
    );
    assert_eq!(of_kind("unstarted").await?.color, "#8a837d");
    assert_eq!(of_kind("started").await?.color, "#123456");
    assert_eq!(of_kind("canceled").await?.color, "#b0a59c");
    Ok(())
}
