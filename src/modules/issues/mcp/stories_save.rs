use async_trait::async_trait;
use serde_json::{Value, json};

use std::collections::{BTreeMap, HashMap};

use laravel::db;
use laravel::model::Fill;
use laravel::validation::Sometimes;

use super::labels_ensure::ensure_label;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::names::listed;
use crate::mcp::validation::{Rules, Validated, php_string, php_trim, text_of, text_or_null, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::activity;
use crate::modules::issues::family::{ParentRefusal, parent_refusal};
use crate::modules::issues::models::Issue;
use crate::modules::issues::refs::find_issue_by_identifier;
use crate::modules::issues::tree::STORY_LABEL;
use crate::modules::issues::write::{IssueEdit, save_update};
use crate::modules::projects::mcp::named::{live_projects, project_among};
use crate::modules::projects::models::ProjectTeam;
use crate::modules::teams::models::{IssueLabel, Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::require_editor;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::palette;

const DESCRIPTION: &str = "Create or update a user story (historia de usuario) and put many tasks under it in ONE call. Clients see stories, not tasks: in their portal and offers each story shows its title, `client_summary` and progress from its tasks, which stay folded. Use it to organise a project with many loose tasks: one story per thing the client gets, 3 to 12 tasks each. `epic` is optional and groups stories by area. Tasks move from wherever they were; the response says from where.";

const RULES: Rules = &[
    ("story", "nullable|string|max:32"),
    ("project_slug", "nullable|string|max:200|required_without:story"),
    ("team_key", "nullable|string|max:16"),
    ("title", "nullable|string|max:255|required_without:story"),
    ("client_summary", "nullable|string|max:20000|required_without:story"),
    ("epic", "nullable|string|max:32"),
    ("tasks", "nullable|array|max:200"),
    ("tasks.*", "string|max:32"),
];

pub struct StoriesSave;

#[async_trait]
impl Tool for StoriesSave {
    fn name(&self) -> &'static str {
        "stories-save"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "story": {"description": "Identifier of an existing story or épica (ENG-12) to update. Omit to create one.", "type": "string"},
                "project_slug": {"description": "Required to create.", "type": "string"},
                "title": {"description": "What the client gets, in their words: «Pedir cita desde el móvil». No codes or jargon. Required to create.", "type": "string"},
                "client_summary": {"description": "2 or 3 sentences THE CLIENT reads: what they will be able to do and why it helps. Required to create.", "type": "string"},
                "epic": {"description": "Identifier of the épica (area) that groups this story. Optional.", "type": "string"},
                "tasks": {"description": "Identifiers of the tasks that go under it: [\"ENG-14\", \"ENG-15\"]. Added to the ones it has.", "items": {"type": "string"}, "type": "array"},
                "team_key": {"description": "Only to create without tasks in a project with several teams.", "type": "string"},
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(stories_save(ctx, &arguments)).await)
    }
}

#[derive(Clone, Fill)]
#[fills(Issue)]
struct NewStory {
    team_id: u64,
    number: u64,
    title: String,
    client_summary: Option<String>,
    workflow_state_id: u64,
    priority: u8,
    creator_user_id: u64,
    project_id: Option<u64>,
    parent_issue_id: Option<u64>,
}

/// Where the story is written: one that exists, or a new one of this team and project.
enum Target {
    Known(Box<Issue>),
    New { team: Box<Team>, state: u64 },
}

async fn stories_save(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_editor(&ws)?;
    let args = validate(&StoriesSave, arguments)?;
    let teams = ws.query::<Team>().order_by(Team::key).get().await?;
    let identifier = |issue: &Issue| {
        let key = teams.iter().find(|team| team.id == issue.team_id);
        format!("{}-{}", key.map_or("", |team| team.key.as_str()), issue.number)
    };

    // Everything is resolved before anything is written.
    let story = match args.filled("story") {
        Some(reference) => Some(issue_named(&ws, &php_string(reference)).await?),
        None => None,
    };
    let project_id = match &story {
        Some(story) => story.project_id.ok_or_else(|| {
            ToolError::message(laravel::lang::get!(
                "That story is in no project. Give it one with issues-update."
            ))
        })?,
        None => {
            let live = live_projects(&ws).await?;
            project_among(&live, &text_of(&args, "project_slug"))?.project.id
        }
    };
    let tasks = tasks_named(&ws, &args, project_id, &identifier).await?;
    if let Some(story) = &story {
        for task in &tasks {
            if parent_refusal(&ws, task, story.id).await?.is_some() {
                return Err(above_the_story(&identifier(task)));
            }
        }
    }
    let epic = match args.filled("epic") {
        Some(reference) => {
            let epic = issue_named(&ws, &php_string(reference)).await?;
            if epic.project_id != Some(project_id) {
                return Err(of_another_project(&identifier(&epic)));
            }
            for issue in story.iter().chain(&tasks) {
                match parent_refusal(&ws, issue, epic.id).await? {
                    None | Some(ParentRefusal::Missing) => {}
                    Some(_) => return Err(above_the_story(&identifier(issue))),
                }
            }
            Some(epic)
        }
        None => None,
    };
    let title = args.get("title").and_then(text_or_null);
    let client_summary = args.get("client_summary").and_then(text_or_null);
    let created = story.is_none();
    let target = match story {
        Some(story) => Target::Known(Box::new(story)),
        None => {
            let team = team_of(&ws, &args, &teams, project_id, tasks.first()).await?;
            let mut states = ws
                .query::<WorkflowState>()
                .filter(WorkflowState::team_id.eq(team.id))
                .order_by(WorkflowState::position)
                .get()
                .await?;
            states.sort_by_key(|state| match state.kind.as_str() {
                "backlog" => 0,
                "unstarted" => 1,
                _ => 2,
            });
            let state = states
                .first()
                .ok_or_else(|| ToolError::failed(format!("team {} has no workflow state", team.key)))?;
            Target::New {
                state: state.id,
                team: Box::new(team),
            }
        }
    };

    let parents: Vec<u64> = tasks.iter().filter_map(|task| task.parent_issue_id).collect();
    let parents: HashMap<u64, Issue> = ws
        .query::<Issue>()
        .filter(Issue::id.is_in(parents))
        .get()
        .await?
        .into_iter()
        .map(|parent| (parent.id, parent))
        .collect();

    // Safe to run again after a deadlock: it reaches nothing outside the database.
    let story = db::transaction_with_attempts(3, async |_| {
        let epic = epic.as_ref().map(|epic| epic.id);
        let (story, team) = match &target {
            Target::Known(story) => {
                let edit = IssueEdit {
                    title: title.clone().map_or(Sometimes::Missing, Sometimes::Present),
                    client_summary: client_summary
                        .clone()
                        .map_or(Sometimes::Missing, |text| Sometimes::Present(Some(text))),
                    parent_issue_id: epic.map_or(Sometimes::Missing, |id| Sometimes::Present(Some(id))),
                    ..IssueEdit::default()
                };
                save_update(&ws, story, edit, None, None).await?;
                let team = teams.iter().find(|team| team.id == story.team_id);
                let team = team.ok_or_else(|| laravel::Error::msg("the story's team is gone"))?;
                ((**story).clone(), team)
            }
            Target::New { team, state } => {
                let number = ws.increment(&**team, Team::issue_counter).await?;
                let story = ws
                    .create(NewStory {
                        team_id: team.id,
                        number,
                        title: title.clone().unwrap_or_default(),
                        client_summary: client_summary.clone(),
                        workflow_state_id: *state,
                        priority: 0,
                        creator_user_id: ws.user_id(),
                        project_id: Some(project_id),
                        parent_issue_id: epic,
                    })
                    .await?;
                activity::created(&ws, &story, Some(ws.user_id())).await?;
                (story, &**team)
            }
        };
        let label = ensure_label(&ws, team, STORY_LABEL, palette::STORY).await?;
        ws.pivot(IssueLabel::issue_id, story.id, IssueLabel::label_id)
            .attach(&[label.id])
            .await?;
        for task in tasks.iter().filter(|task| task.parent_issue_id != Some(story.id)) {
            let edit = IssueEdit {
                parent_issue_id: Sometimes::Present(Some(story.id)),
                ..IssueEdit::default()
            };
            save_update(&ws, task, edit, None, None).await?;
        }
        Ok(story)
    })
    .await
    .map_err(ToolError::refusal)?;

    let story = ws
        .query::<Issue>()
        .filter(Issue::id.eq(story.id))
        .first_or_fail()
        .await?;
    let total = ws
        .query::<Issue>()
        .filter(Issue::parent_issue_id.eq(story.id) & Issue::variant_label.is_null())
        .count()
        .await?;
    let mut moved: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for task in &tasks {
        let old = task.parent_issue_id.and_then(|id| parents.get(&id));
        if let Some(old) = old.filter(|old| old.id != story.id && Some(old.id) != story.parent_issue_id) {
            moved.entry(identifier(old)).or_default().push(identifier(task));
        }
    }
    let name = identifier(&story);
    let count = laravel::lang::choice!(total, ":count task", ":count tasks");
    let summary = if created {
        laravel::lang::get!(
            "Story created: :identifier “:title”, with :count.",
            identifier = name,
            title = story.title,
            count = count
        )
    } else {
        laravel::lang::get!(
            "Story updated: :identifier “:title”, with :count.",
            identifier = name,
            title = story.title,
            count = count
        )
    };
    let warning = story
        .client_summary
        .is_none()
        .then(|| laravel::lang::get!("It has no client_summary: the client will only see the title."));
    Ok(json!({
        "summary": summary,
        "identifier": name,
        "title": story.title,
        "client_summary": story.client_summary,
        "epic": epic.as_ref().map(&identifier),
        "tasks": total,
        "moved_from": moved,
        "warning": warning,
        "url": format!("/issues/{name}"),
    }))
}

async fn issue_named(ws: &CurrentWorkspace, reference: &str) -> Result<Issue, ToolError> {
    find_issue_by_identifier(ws, reference)
        .await?
        .map_err(|error| ToolError::message(format!("{error} {}", untouched())))
}

fn untouched() -> String {
    laravel::lang::get!("Nothing has been changed.")
}

fn of_another_project(identifier: &str) -> ToolError {
    ToolError::message(laravel::lang::get!(
        ":identifier is of another project. Nothing has been changed.",
        identifier = identifier
    ))
}

fn above_the_story(identifier: &str) -> ToolError {
    ToolError::message(laravel::lang::get!(
        ":identifier is the story itself or is above it: it cannot go inside too. Nothing has been changed.",
        identifier = identifier
    ))
}

async fn tasks_named(
    ws: &CurrentWorkspace,
    args: &Validated<'_>,
    project_id: u64,
    identifier: &impl Fn(&Issue) -> String,
) -> Result<Vec<Issue>, ToolError> {
    let mut tasks: Vec<Issue> = Vec::new();
    for reference in args.items("tasks") {
        let task = issue_named(ws, &php_string(reference)).await?;
        if task.project_id != Some(project_id) {
            return Err(of_another_project(&identifier(&task)));
        }
        if task.variant_label.is_some() {
            return Err(ToolError::message(laravel::lang::get!(
                ":identifier is a variant: move the task it comes from. Nothing has been changed.",
                identifier = identifier(&task)
            )));
        }
        if !tasks.iter().any(|other| other.id == task.id) {
            tasks.push(task);
        }
    }
    Ok(tasks)
}

/// The team a new story goes to: the one named, its first task's, or the only one there is.
async fn team_of(
    ws: &CurrentWorkspace,
    args: &Validated<'_>,
    teams: &[Team],
    project_id: u64,
    task: Option<&Issue>,
) -> Result<Team, ToolError> {
    let key = text_of(args, "team_key");
    let key = php_trim(&key);
    if !key.is_empty() {
        let named = teams.iter().find(|team| team.key.eq_ignore_ascii_case(key));
        return named
            .cloned()
            .ok_or_else(|| ToolError::message(laravel::lang::get!("There is no team with the key :key.", key = key)));
    }
    if let Some(team) = task.and_then(|task| teams.iter().find(|team| team.id == task.team_id)) {
        return Ok(team.clone());
    }
    let of_project = ws
        .query::<ProjectTeam>()
        .filter(ProjectTeam::project_id.eq(project_id))
        .pluck(ProjectTeam::team_id)
        .await?;
    let mut candidates: Vec<&Team> = teams.iter().filter(|team| of_project.contains(&team.id)).collect();
    if candidates.is_empty() {
        candidates = teams.iter().collect();
    }
    match candidates.as_slice() {
        [team] => Ok((*team).clone()),
        several => Err(ToolError::message(laravel::lang::get!(
            "Pass team_key: there are several teams (:teams).",
            teams = listed(several.iter().map(|team| team.key.clone()))
        ))),
    }
}
