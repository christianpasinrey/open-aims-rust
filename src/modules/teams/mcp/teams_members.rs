//! The fork's `TeamsMembers`: who is on a team, as its settings page keeps them.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::named::named_team;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::teams::handlers::members::add_member;
use crate::modules::teams::models::{Team, TeamMember};
use crate::modules::workspaces::mcp::members::workspace_member;
use crate::modules::workspaces::mcp::resolve::require_admin;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};
use crate::modules::workspaces::members::member_users;

const DESCRIPTION: &str = "List, add or remove the members of a team (workspace owners/admins only, like the web). `action`: \"list\", \"add\" (a workspace member by `user` = email or \"me\", with `role` \"member\" or \"lead\") or \"remove\". Only people already in the workspace can join a team — invite newcomers with `workspace-invite` first.";

const RULES: Rules = &[
    ("action", "required|in:list,add,remove"),
    ("team_key", "required|string|max:80"),
    ("user", "nullable|string|max:255"),
    ("role", "nullable|in:member,lead"),
];

pub struct TeamsMembers;

#[async_trait]
impl Tool for TeamsMembers {
    fn name(&self) -> &'static str {
        "teams-members"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "action": { "description": "\"list\", \"add\" or \"remove\".", "enum": ["list", "add", "remove"], "type": "string" },
        "team_key": { "description": "Team key (e.g. \"ENG\") or exact team name.", "type": "string" },
        "user": { "description": "add/remove: the person's email, or \"me\".", "type": "string" },
        "role": { "description": "add: team role. Defaults to \"member\".", "enum": ["member", "lead"], "type": "string" },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["action", "team_key"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(Box::pin(teams_members(ctx, &arguments)).await)
    }
}

async fn teams_members(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    require_admin(&ws)?;
    let args = validate(&TeamsMembers, arguments)?;
    let text = |field: &str| args.get(field).map(php_string).unwrap_or_default();
    let team = named_team(&ws, &text("team_key")).await?;
    let action = text("action");
    if action == "list" {
        let members = members_of(&ws, &team).await?;
        return Ok(answer(
            &team,
            laravel::lang::get!("Members of :team: :count.", team = team.key, count = members.len()),
            &members,
        ));
    }

    let reference = text("user");
    let Ok(Some(user_id)) = workspace_member(&ws, Some(&reference), ctx.user.id).await? else {
        return Err(ToolError::message(laravel::lang::get!(
            "“:person” is not a member of this workspace: bring someone new with workspace-invite. Nothing has changed.",
            person = reference
        )));
    };
    let people = member_users(&ws, [user_id]).await?;
    let name = people
        .get(&user_id)
        .map_or(reference.as_str(), |person| person.name.as_str());
    let on_the_team = ws
        .query::<TeamMember>()
        .filter(TeamMember::team_id.eq(team.id) & TeamMember::user_id.eq(user_id))
        .exists()
        .await?;
    let summary = match (action.as_str(), on_the_team) {
        ("add", false) => {
            let role = args.get("role").map_or_else(|| "member".to_owned(), php_string);
            add_member(&ws, &team, user_id, role).await?;
            laravel::lang::get!(":person joins :team.", person = name, team = team.key)
        }
        ("add", true) => laravel::lang::get!(
            ":person was already on :team: nothing changes.",
            person = name,
            team = team.key
        ),
        (_, true) => {
            ws.pivot(TeamMember::team_id, team.id, TeamMember::user_id)
                .detach(&[user_id])
                .await?;
            laravel::lang::get!(":person leaves :team.", person = name, team = team.key)
        }
        (_, false) => laravel::lang::get!(
            ":person was not on :team: nothing changes.",
            person = name,
            team = team.key
        ),
    };
    Ok(answer(&team, summary, &members_of(&ws, &team).await?))
}

fn answer(team: &Team, summary: String, members: &[Value]) -> Value {
    json!({ "summary": summary, "team_key": team.key, "members": members })
}

async fn members_of(ws: &CurrentWorkspace, team: &Team) -> laravel::Result<Vec<Value>> {
    let rows = ws
        .query::<TeamMember>()
        .filter(TeamMember::team_id.eq(team.id))
        .order_by(TeamMember::id)
        .get()
        .await?;
    // Someone who left the workspace is not named (D46).
    let people = member_users(ws, rows.iter().map(|row| row.user_id)).await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let person = people.get(&row.user_id)?;
            Some(json!({ "name": person.name, "email": person.email, "role": row.role }))
        })
        .collect())
}
