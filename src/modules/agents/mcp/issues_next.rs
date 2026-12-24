use async_trait::async_trait;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date::iso8601;
use crate::modules::agents::queue::Queues;
use crate::modules::issues::mcp::board::{branch_name, issue_url};
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::issues::resources::links_of;
use crate::modules::plans::attach::{Planable, current_plan};
use crate::modules::projects::models::Project;
use crate::modules::review::models::{Delivery, RETURNED};
use crate::modules::review::{criteria, questions};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "Your next piece of work — call it when you are free. Order: (1) resume an issue you already started that is not waiting for a human (it includes the latest answers to your questions); (2) otherwise CLAIM the next issue assigned to you that is ready: highest priority first, skipping issues blocked by open \"blocks\" relations or by offer packages. Claiming moves it to the team's started state atomically, so two callers never get the same issue (one identity = one worker; run several agents as several identities). Returns the issue, its description and plan, the workspace and project instructions for agents, recent comments, the git branch and a Spanish `summary`. `mode` is resume | claimed | empty. It includes the acceptance criteria and the feedback of a returned delivery. When stuck, ask with issues-ask; when done, hand it in with issues-submit (not issues-transition).";

pub struct IssuesNext;

#[async_trait]
impl Tool for IssuesNext {
    fn name(&self) -> &'static str {
        "issues-next"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
        })
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(issues_next(ctx, &arguments)).await)
    }
}

const COMMENTS: u64 = 12;
const LONGEST_COMMENT: usize = 4000;
const LONGEST_PLAN: usize = 20_000;

const WHEN_DONE: &str = "Work on the branch `branch`: the pull request links itself and issues-changes tells what it touched. Leave with issues-resources the URL to try it (kind \"probar\") and the designs (kind \"diseno\") as soon as you have them. Hand it in with issues-submit (summary, link to try it and evidence per criterion); do not mark it as done yourself.";

async fn issues_next(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let queues = Queues::load(&ws, vec![ctx.user.id]).await?;
    let lane = queues.lane(ctx.user.id);
    if let Some(issue) = lane.working.first() {
        return work(&ws, &queues, issue, "resume", &[]).await;
    }

    let claim = queues.claim_next(&ws).await?;
    if let Some(issue) = &claim.issue {
        return work(&ws, &queues, issue, "claimed", &claim.skipped).await;
    }
    let waiting = queues.identifiers(&lane.waiting);
    let mut summary = vec![laravel::lang::get!("You have no work ready.")];
    if !waiting.is_empty() {
        summary.push(laravel::lang::get!(
            "You are waiting for an answer in :issues.",
            issues = waiting.join(", ")
        ));
    }
    if !claim.skipped.is_empty() {
        summary.push(laravel::lang::get!(
            "Yours but not ready: :issues.",
            issues = claim.skipped.join("; ")
        ));
    }
    Ok(json!({
        "mode": "empty",
        "summary": summary.join(" "),
        "waiting_for_reply": waiting,
        "not_ready": claim.skipped,
    }))
}

/// Everything it takes to do the issue.
async fn work(
    ws: &CurrentWorkspace,
    queues: &Queues,
    issue: &Issue,
    mode: &str,
    skipped: &[String],
) -> Result<Value, ToolError> {
    let identifier = queues.identifier(issue);
    let branch = branch_name(issue.git_branch_name.as_deref(), &issue.title, &identifier);
    let project = match issue.project_id {
        Some(id) => ws.query::<Project>().filter(Project::id.eq(id)).first().await?,
        None => None,
    };
    let epic = match issue.parent_issue_id {
        Some(id) => ws.query::<Issue>().filter(Issue::id.eq(id)).first().await?,
        None => None,
    };
    let epic = match epic {
        Some(epic) => {
            let team = ws
                .query::<Team>()
                .filter(Team::id.eq(epic.team_id))
                .first_or_fail()
                .await?;
            Some(json!({ "identifier": format!("{}-{}", team.key, epic.number), "title": epic.title }))
        }
        None => None,
    };
    let plan = current_plan(ws, Planable::Issue(issue)).await?;
    let returned = ws
        .query::<Delivery>()
        .filter(Delivery::issue_id.eq(issue.id) & Delivery::status.eq(RETURNED))
        .order_by(Delivery::id.desc())
        .first()
        .await?;
    let mut comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.eq(issue.id))
        .order_by(Comment::created_at.desc())
        .order_by(Comment::id.desc())
        .limit(COMMENTS)
        .get()
        .await?;
    comments.reverse();
    let mut authors: Vec<u64> = comments.iter().map(|comment| comment.user_id).collect();
    authors.extend(returned.as_ref().and_then(|delivery| delivery.decided_by_user_id));
    let people = member_users(ws, authors).await?;
    let person = |id: Option<u64>| id.and_then(|id| people.get(&id));

    let said = if mode == "resume" {
        laravel::lang::get!(
            "Go on with :identifier “:title”. Branch :branch.",
            identifier = identifier,
            title = issue.title,
            branch = branch
        )
    } else {
        laravel::lang::get!(
            "Your turn with :identifier “:title”. Branch :branch.",
            identifier = identifier,
            title = issue.title,
            branch = branch
        )
    };
    Ok(json!({
        "mode": mode,
        "summary": said,
        "issue": {
            "identifier": identifier,
            "title": issue.title,
            "state": queues.state(issue).map(|state| &state.name),
            "priority": issue.priority,
            "description": issue.description,
            "epic": epic,
            "project": project.as_ref().map(|project| json!({ "slug": project.slug, "name": project.name })),
            "url": issue_url(&identifier),
        },
        "acceptance_criteria": criteria::json(&criteria::of(ws, issue).await?),
        "links": links_of(ws, issue).await?,
        "appetite": issue.appetite,
        "questions": questions::json(ws, &questions::of(ws, issue).await?).await?,
        "last_review": returned.as_ref().map(|delivery| json!({
            "returned_by": person(delivery.decided_by_user_id).map(|user| &user.name),
            "feedback": delivery.feedback,
            "at": delivery.decided_at.as_ref().map(iso8601),
        })),
        "when_done": laravel::lang::get!(WHEN_DONE),
        "branch": branch,
        "plan": plan.map(|plan| json!({
            "format": plan.format,
            "version": plan.version,
            "content": cut(&plan.content, LONGEST_PLAN),
        })),
        "instructions": {
            "workspace": ws.workspace().agent_instructions,
            "project": project.as_ref().and_then(|project| project.agent_instructions.as_ref()),
        },
        "comments": comments.iter().map(|comment| {
            let author = person(Some(comment.user_id));
            json!({
                "author": author.map(|user| &user.name),
                "author_is_agent": author.is_some_and(|user| user.is_agent),
                "question": comment.is_question,
                "body": cut(&comment.body, LONGEST_COMMENT),
                "at": comment.created_at.as_ref().map(iso8601),
            })
        }).collect::<Vec<_>>(),
        "skipped": skipped,
    }))
}

fn cut(text: &str, longest: usize) -> String {
    text.chars().take(longest).collect()
}
