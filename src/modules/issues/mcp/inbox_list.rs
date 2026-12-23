//! PHP: `App\Modules\Issues\Mcp\Tools\InboxList`, on the feed of the inbox page.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::mcp::validation::Rules;
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::models::php_date;
use crate::modules::issues::inbox_feed;
use crate::modules::workspaces::mcp::resolve::{resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Personal inbox: what OTHER people and agents did on issues the caller created, is assigned to, \
     commented on or follows — one entry per issue with `what` happened, the actor, a comment snippet, how many \
     changes and whether it is unread. The caller's own changes never appear.";

const LIMIT: usize = 30;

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
    let mut entries = inbox_feed::feed(&ws).await?;
    entries.truncate(LIMIT);

    let unread = entries.iter().filter(|entry| entry.unread).count();
    let summary = if entries.is_empty() {
        laravel::lang::get!("Nothing new in the inbox.")
    } else {
        laravel::lang::get!(
            ":unread unread of :total issues with news.",
            unread = unread,
            total = entries.len()
        )
    };
    let feed: Vec<Value> = entries
        .iter()
        .map(|entry| {
            let key = entry.team.as_ref().map_or("?", |team| team.key.as_str());
            json!({
                "identifier": format!("{key}-{}", entry.issue.number),
                "title": entry.issue.title,
                "state": entry.state.as_ref().map(|state| &state.name),
                "actor": entry.actor.as_ref().map(|user| &user.name),
                "what": entry.summary,
                "snippet": entry.snippet,
                "changes": entry.count,
                "unread": entry.unread,
                "occurred_at": php_date::iso8601(&entry.occurred_at),
            })
        })
        .collect();

    Ok(json!({ "summary": summary, "count": feed.len(), "feed": feed }))
}

#[cfg(test)]
mod tests {
    use crate::core::text::strip_tags;

    #[test]
    fn strips_tags_and_keeps_text() {
        assert_eq!(strip_tags("a <b>bold</b> <a href=\"x>y\">link</a>"), "a bold link");
        assert_eq!(strip_tags("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(strip_tags("<script>alert(1)</script>ok"), "alert(1)ok");
        assert_eq!(strip_tags("cut <b off"), "cut ");
    }

    /// PHP removes a comment and a `<?..?>` block whole, a `>` inside them included (the inbox
    /// page's port, `core::text::strip_tags`, does; this tool's own copy ended them at that `>`).
    #[test]
    fn comments_and_php_blocks_are_removed_whole() {
        assert_eq!(strip_tags("a<!-- x > y -->b"), "ab");
        assert_eq!(strip_tags("a<?php if ($x > 1) ?>b"), "ab");
    }

    /// The other outputs the switch to the shared port changed, each toward PHP's
    /// `php_strip_tags_ex` (task review M3): only C-locale whitespace after `<` keeps it as text; a
    /// `<` followed by whitespace inside a tag does not nest; a `>` at depth > 0 closes a level
    /// even inside quotes (PHP checks the depth before the quote).
    #[test]
    fn whitespace_nesting_and_quotes_follow_php() {
        assert_eq!(strip_tags("a <\u{a0}b"), "a ");
        assert_eq!(strip_tags("<a < b>x"), "x");
        assert_eq!(strip_tags("<a<b \">\">x</a>"), "x");
    }
}
