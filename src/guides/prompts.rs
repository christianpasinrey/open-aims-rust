//! The three prompts of `prompts/list`: PHP's `App\Mcp\Prompts`, word for word.

use serde_json::Value;

use crate::mcp::validation::php_string;
use crate::mcp::{Prompt, PromptArgument};

/// `$request->get($name)`: a missing or null argument is absent.
fn argument(arguments: &Value, name: &str) -> Option<String> {
    arguments.get(name).filter(|value| !value.is_null()).map(php_string)
}

fn workspace_line(arguments: &Value) -> String {
    match argument(arguments, "workspace_slug") {
        Some(workspace_slug) => format!("Pass `workspace_slug=\"{workspace_slug}\"` on every tool call."),
        None => "Call `current` first; if it returns more than one workspace, ask which one and then pass `workspace_slug` on every subsequent call.".to_owned(),
    }
}

/// PHP's `App\Mcp\Prompts\PlanSprint`.
pub struct PlanSprint;

impl Prompt for PlanSprint {
    fn name(&self) -> &'static str {
        "plan-sprint"
    }

    fn title(&self) -> &'static str {
        "Plan a sprint"
    }

    fn description(&self) -> &'static str {
        "Given a team key and a sprint goal, produce a cycle plus estimated, dependency-ordered user stories: creates the cycle, selects and sizes the backlog stories that serve the goal, wires the blocks graph and checks the committed points against capacity."
    }

    fn arguments(&self) -> Vec<PromptArgument> {
        vec![
            PromptArgument {
                name: "team_key",
                description: "Team key that owns the sprint, e.g. \"LAM\". From `current` or `teams-list`.",
                required: true,
            },
            PromptArgument {
                name: "goal",
                description: "The sprint goal: one outcome-shaped sentence, not a task list.",
                required: true,
            },
            PromptArgument {
                name: "starts_at",
                description: "Sprint start date, YYYY-MM-DD. Ask the user if unknown.",
                required: false,
            },
            PromptArgument {
                name: "ends_at",
                description: "Sprint end date, YYYY-MM-DD. Ask the user if unknown.",
                required: false,
            },
            PromptArgument {
                name: "capacity",
                description: "Capacity in story points for this sprint. Defaults to the completed points of the previous cycle (velocity).",
                required: false,
            },
            PromptArgument {
                name: "project_slug",
                description: "Restrict candidate stories to this project (epic). From `projects-list`.",
                required: false,
            },
            PromptArgument {
                name: "workspace_slug",
                description: "Workspace to operate in. Required when `current` reports more than one workspace.",
                required: false,
            },
        ]
    }

    fn message(&self, arguments: &Value) -> String {
        let team_key = argument(arguments, "team_key").unwrap_or_else(|| "<TEAM_KEY>".to_owned());
        let goal = argument(arguments, "goal").unwrap_or_else(|| "<sprint goal>".to_owned());
        let window = match (argument(arguments, "starts_at"), argument(arguments, "ends_at")) {
            (Some(starts_at), Some(ends_at)) => format!("The sprint runs from {starts_at} to {ends_at}."),
            _ => "The sprint dates were not given: ask the user for `starts_at` and `ends_at` (YYYY-MM-DD) before creating the cycle.".to_owned(),
        };
        let capacity_line = match argument(arguments, "capacity") {
            Some(capacity) => format!("Capacity is {capacity} story points."),
            None => "No capacity was given: derive it from the completed points of the previous cycle (`cycles-list` then `cycles-get`) and state the number you used.".to_owned(),
        };
        let scope_line = match argument(arguments, "project_slug") {
            Some(project_slug) => format!("Draw candidate stories from project `{project_slug}` only."),
            None => "Draw candidate stories from the team backlog, preferring the project(s) that serve the goal."
                .to_owned(),
        };
        let workspace_line = workspace_line(arguments);

        format!(
            r###"Plan the next sprint for team `{team_key}`.

Sprint goal: {goal}

{window}
{capacity_line}
{scope_line}
{workspace_line}

Read the resource `aims://guides/planning` first and follow its sprint
planning procedure and story conventions. Read `aims://guides/diagrams`
before writing any plan that contains a diagram.

Steps:

1. Orient with `current`, then `teams-list` to confirm `{team_key}` exists.
2. `cycles-list` for `{team_key}`; `cycles-get` the most recent completed
   cycle to read velocity.
3. `issues-list` for candidate backlog stories. Reject anything that fails
   INVEST; rewrite weak titles/descriptions into the
   "As a <role> I want <capability> so that <benefit>" form with Gherkin
   acceptance criteria before scheduling it.
4. Give every candidate an `estimate` in story points (1, 2, 3, 5, 8, 13).
   Split anything above 8 into vertical slices. Set it with
   `issues-update`.
5. Build the dependency graph: create the missing edges with
   `issues-link {{from: <blocker>, to: <blocked>, type: "blocks"}}` and
   topologically sort the candidates. Drop any story
   whose blocker is not in the sprint, or pull the blocker in. Report any
   cycle in the graph as a modelling error to fix, do not work around it.
6. Cut the list from the bottom of the dependency order until the summed
   estimates fit capacity.
7. `cycles-create` the sprint (`team_key`, `starts_at`, `ends_at`, `name`),
   then attach the selected stories with `cycle_number`.
8. Attach a plan to the driving project or lead issue with
   `plan_format="html"` and `plan_libs=["mermaid"]` containing: the sprint
   goal, the ordered story table (identifier, title, points, blocked-by),
   the committed total vs capacity, and a `graph LR` dependency diagram.

Finish with a short summary: cycle `(team_key, number)`, committed points vs
capacity, the execution order, and anything you deliberately left out."###
        )
    }
}

/// PHP's `App\Mcp\Prompts\BreakdownEpic`.
pub struct BreakdownEpic;

impl Prompt for BreakdownEpic {
    fn name(&self) -> &'static str {
        "breakdown-epic"
    }

    fn title(&self) -> &'static str {
        "Break down an epic"
    }

    fn description(&self) -> &'static str {
        "Given a project slug (the epic), break it into user stories and sub-issues with Gherkin acceptance criteria, estimates, parent links and the `blocks` dependency edges between them."
    }

    fn arguments(&self) -> Vec<PromptArgument> {
        vec![
            PromptArgument {
                name: "project_slug",
                description: "Slug of the project (epic) to break down. From `projects-list`.",
                required: true,
            },
            PromptArgument {
                name: "team_key",
                description: "Team key to create the issues under, e.g. \"LAM\". Defaults to the project's first team.",
                required: false,
            },
            PromptArgument {
                name: "focus",
                description: "Optional slice of the epic to break down, when the whole epic is too large for one pass.",
                required: false,
            },
            PromptArgument {
                name: "workspace_slug",
                description: "Workspace to operate in. Required when `current` reports more than one workspace.",
                required: false,
            },
        ]
    }

    fn message(&self, arguments: &Value) -> String {
        let project_slug = argument(arguments, "project_slug").unwrap_or_else(|| "<project-slug>".to_owned());
        let team_line = match argument(arguments, "team_key") {
            Some(team_key) => format!("Create the issues under team `{team_key}`."),
            None => "Read the project's teams from `projects-get` and create the issues under the team that owns the work; ask if it is ambiguous.".to_owned(),
        };
        let focus_line = match argument(arguments, "focus") {
            Some(focus) => format!("Limit this breakdown to: {focus}. Note explicitly what remains unbroken."),
            None => "Break down the whole epic. If it yields more than ~12 stories, break down the highest-value slice first and say what is left.".to_owned(),
        };
        let workspace_line = workspace_line(arguments);

        format!(
            r###"Break the epic `{project_slug}` down into deliverable work.

{team_line}
{focus_line}
{workspace_line}

Read the resource `aims://guides/planning` first and follow its story
template, INVEST rules and hierarchy-vs-dependency rules.

Steps:

1. `projects-get` `{project_slug}` and read its goal, scope and current
   plan. Everything you create must serve the goal and stay inside the
   scope; anything outside it is reported, not created.
2. `issues-list` filtered to the project so you do not duplicate stories
   that already exist. Extend existing stories instead of forking them.
3. Propose the story set as vertical slices of user value, each sized
   <= 8 points. For every story write:
   * a specific imperative title;
   * a description starting with
     "As a <role> I want <capability> so that <benefit>";
   * `## Acceptance criteria` with at least two Gherkin scenarios
     (Given/When/Then) — the happy path and one failure or edge case;
   * `## Definition of done`;
   * an `estimate` in story points.
4. For each story, add the implementation tasks as **sub-issues** — issues
   whose `parent` is the story identifier. Tasks are not estimated; the
   story carries the points.
5. Wire the **dependency** edges with
   `issues-link {{from: <blocker>, to: <blocked>, type: "blocks"}}`. Do not
   add an edge between a parent and its own sub-issue — containment already
   implies it. Keep the graph acyclic.
6. Create everything with `issues-create` (`team_key`, `title`,
   `description`, `project_slug`, `parent` for sub-issues), then set
   estimates and links.
7. Attach or update the project plan with `plan_format="html"` and
   `plan_libs=["mermaid"]` showing the story map and a `graph LR`
   dependency diagram — see `aims://guides/diagrams` for the markup.

Before creating anything, show the proposed story list (title, points,
blocked-by) and get confirmation. Finish with the created identifiers, the
total points, and the suggested execution order."###
        )
    }
}

/// PHP's `App\Mcp\Prompts\WriteIssue`.
pub struct WriteIssue;

impl Prompt for WriteIssue {
    fn name(&self) -> &'static str {
        "write-issue"
    }

    fn title(&self) -> &'static str {
        "Write a user story"
    }

    fn description(&self) -> &'static str {
        "Turn a one-line request into a full user story: role/capability/benefit statement, Gherkin acceptance criteria, out-of-scope list, definition of done and an estimate, ready to create with `issues-create`."
    }

    fn arguments(&self) -> Vec<PromptArgument> {
        vec![
            PromptArgument {
                name: "request",
                description: "The one-line request, in the user's own words. E.g. \"let people reset their password\".",
                required: true,
            },
            PromptArgument {
                name: "team_key",
                description: "Team key to create the issue under, e.g. \"LAM\". From `current` or `teams-list`.",
                required: false,
            },
            PromptArgument {
                name: "project_slug",
                description: "Project (epic) the story belongs to. From `projects-list`.",
                required: false,
            },
            PromptArgument {
                name: "parent",
                description: "Parent issue identifier (TEAMKEY-N) if this is a sub-issue of an existing story.",
                required: false,
            },
            PromptArgument {
                name: "workspace_slug",
                description: "Workspace to operate in. Required when `current` reports more than one workspace.",
                required: false,
            },
        ]
    }

    fn message(&self, arguments: &Value) -> String {
        let line = argument(arguments, "request").unwrap_or_else(|| "<one-line request>".to_owned());
        let team_line = match argument(arguments, "team_key") {
            Some(team_key) => format!("Create it under team `{team_key}`."),
            None => "Ask which team key to use (`teams-list`) if it is not obvious from context.".to_owned(),
        };
        let project_line = match argument(arguments, "project_slug") {
            Some(project_slug) => format!("Attach it to project `{project_slug}` via `project_slug`."),
            None => "If an existing project (epic) covers this work, attach the story with `project_slug`; otherwise leave it in the backlog and say so.".to_owned(),
        };
        let parent_line = match argument(arguments, "parent") {
            Some(parent) => format!("This is a sub-issue: set `parent` to `{parent}`, and do not estimate it — the parent story carries the points."),
            None => "If it turns out to be a task inside an existing story rather than a story of its own, set `parent` to that story instead of creating a standalone issue.".to_owned(),
        };
        let workspace_line = workspace_line(arguments);

        format!(
            r###"Turn this request into a complete user story:

"{line}"

{team_line}
{project_line}
{parent_line}
{workspace_line}

Read the resource `aims://guides/planning` and follow its story template
and INVEST rules. Do not invent requirements: where the request is
ambiguous, ask at most three sharp questions first, then write the story.

Produce:

* **Title** — specific and imperative, no ticket-speak.
* **Description** — starting with
  "As a <role> I want <capability> so that <benefit>", where the role is a
  real user of this product and the benefit is the reason the work is
  worth doing.
* **`## Acceptance criteria`** — Gherkin scenarios, one behaviour each:
  `Given` the context, `When` the action, `Then` an outcome that is
  observable by the user or by a test. At least the happy path plus one
  failure or edge case. Never two `When` steps in one scenario.
* **`## Out of scope`** — what this story deliberately does not do.
* **`## Definition of done`** — checklist: criteria pass, automated tests
  cover them, reviewed and merged, no regressions, docs updated when
  user-visible.
* **`estimate`** — story points (1, 2, 3, 5, 8, 13). Above 8, split it into
  vertical slices and say so instead of creating one oversized story.
* **Dependencies** — if the story needs other work first, name it and
  record the edge with `issues-link` (`blocks`) once both issues exist.

Show the draft, then create it with `issues-create` on approval. Attach a
short plan (`plan_content`) describing the intended approach so a later
session can pick the work up without re-reading the codebase."###
        )
    }
}
