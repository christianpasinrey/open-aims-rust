//! PHP: `App\Modules\Issues\Mcp\Tools\InboxList`.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::board::{by_id, member_users};
use crate::mcp::validation::Rules;
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date;
use crate::modules::issues::models::{Comment, Issue};
use crate::modules::teams::models::{Team, WorkflowState};
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Personal inbox for the authenticated user: latest assignments, updates \
     on issues they created, and comments by others on issues they're involved with.";

/// Each source contributes at most this many entries, and so does the merged feed.
const LIMIT: u64 = 30;

/// Longest comment snippet, in characters.
const SNIPPET_CHARS: usize = 200;

pub struct InboxList;

#[async_trait]
impl Tool for InboxList {
    fn name(&self) -> &'static str {
        "inbox-list"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({ "properties": { "workspace_slug": { "type": "string" } }, "type": "object" })
    }

    fn rules(&self) -> Rules {
        &[]
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(inbox_list(ctx, &arguments).await)
    }
}

async fn inbox_list(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    // PHP answers every resolution failure here with this fixed text, as `issues-list` does.
    let ws = match resolve_workspace(ctx, workspace_slug(arguments)?).await {
        Err(ToolError::Message(_)) => return Err(ToolError::message("No active workspace.")),
        resolved => resolved?,
    };
    let user_id = ctx.user.id;

    let assigned = ws
        .query::<Issue>()
        .filter(Issue::assignee_user_id.eq(user_id) & Issue::archived_at.is_null())
        .order_by(Issue::updated_at.desc())
        .limit(LIMIT)
        .get()
        .await?;

    let involved = ws
        .query::<Issue>()
        .filter(Issue::assignee_user_id.eq(user_id) | Issue::creator_user_id.eq(user_id))
        .select_column(Issue::id);
    let comments = ws
        .query::<Comment>()
        .filter(Comment::issue_id.is_in(involved) & Comment::user_id.ne(user_id))
        .order_by(Comment::created_at.desc())
        .limit(LIMIT)
        .get()
        .await?;
    let commented_issues = by_id(
        ws.query::<Issue>()
            .filter(Issue::id.is_in(comments.iter().map(|comment| comment.issue_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |issue| issue.id,
    );

    let teams = by_id(
        ws.query::<Team>()
            .filter(
                Team::id.is_in(
                    assigned
                        .iter()
                        .chain(commented_issues.values())
                        .map(|issue| issue.team_id)
                        .collect::<Vec<_>>(),
                ),
            )
            .get()
            .await?,
        |team| team.id,
    );
    let states = by_id(
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(assigned.iter().map(|issue| issue.workflow_state_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |state| state.id,
    );
    let actors = member_users(&ws, comments.iter().map(|comment| comment.user_id).collect()).await?;

    let identifier = |issue: &Issue| {
        let key = teams.get(&issue.team_id).map_or("?", |team| team.key.as_str());
        format!("{key}-{}", issue.number)
    };

    let mut entries: Vec<(String, Value)> = Vec::new();
    for issue in &assigned {
        let identifier = identifier(issue);
        entries.extend(issue.updated_at.as_ref().map(php_date::iso8601).map(|at| {
            (
                at.clone(),
                json!({
                    "kind": "assigned",
                    "occurred_at": at,
                    "identifier": identifier,
                    "title": issue.title,
                    "state": states.get(&issue.workflow_state_id).map(|state| &state.name),
                    "snippet": null,
                    "url": format!("/issues/{identifier}"),
                }),
            )
        }));
    }
    for comment in &comments {
        let Some(issue) = commented_issues.get(&comment.issue_id) else {
            continue;
        };
        let identifier = identifier(issue);
        entries.extend(comment.created_at.as_ref().map(php_date::iso8601).map(|at| {
            (
                at.clone(),
                json!({
                    "kind": "commented",
                    "occurred_at": at,
                    "identifier": identifier,
                    "title": issue.title,
                    "actor": actors.get(&comment.user_id).map(|user| &user.name),
                    "snippet": strip_tags(&comment.body).chars().take(SNIPPET_CHARS).collect::<String>(),
                    "url": format!("/issues/{identifier}"),
                }),
            )
        }));
    }

    // PHP's `sortByDesc('occurred_at')` (a stable sort of the ISO strings), then `take(30)`.
    entries.sort_by(|one, other| other.0.cmp(&one.0));
    let feed: Vec<Value> = entries
        .into_iter()
        .take(usize::try_from(LIMIT).unwrap_or(30))
        .map(|(_, entry)| entry)
        .collect();

    Ok(json!({ "count": feed.len(), "feed": feed }))
}

/// PHP's `strip_tags` for the markup comment bodies hold: a `<` followed by something other than
/// whitespace opens a tag that runs to the matching `>` (a `>` inside quotes does not close it,
/// nested `<` are counted); a tag left open drops the rest of the text. `<!-- .. -->` comments and
/// `<?..?>` blocks are not told apart from tags, and PHP's allowed-tags list is not needed.
fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '<' || chars.peek().is_none_or(|next| next.is_whitespace()) {
            out.push(c);
            continue;
        }
        let (mut depth, mut quote) = (1_u32, None);
        for inner in chars.by_ref() {
            match (inner, quote) {
                ('"' | '\'', None) => quote = Some(inner),
                (q, Some(open)) if q == open => quote = None,
                ('<', None) => depth += 1,
                ('>', None) => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip_tags;

    #[test]
    fn strips_tags_and_keeps_text() {
        assert_eq!(strip_tags("a <b>bold</b> <a href=\"x>y\">link</a>"), "a bold link");
        assert_eq!(strip_tags("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(strip_tags("<script>alert(1)</script>ok"), "alert(1)ok");
        assert_eq!(strip_tags("cut <b off"), "cut ");
    }
}
