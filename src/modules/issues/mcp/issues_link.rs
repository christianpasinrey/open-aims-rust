//! PHP: `App\Modules\Issues\Mcp\Tools\IssuesLink`, with `ResolvesIssueRefs` and `ReadsIssueGraph`.
//!
//! Both ends are read through the door, so another workspace's identifier, a trashed issue and an
//! unknown number all answer alike. The duplicate check and the write run in one transaction that
//! first locks both issues in id order (decision D18): two identical calls, or a `related` pair in
//! opposite directions, take turns, and the second finds the first's row. The table's unique key
//! `(source, target, type)` is the backstop for the same-direction case; a refusal that still
//! reaches it answers PHP's "already exists" text.

use async_trait::async_trait;
use laravel::db;
use laravel::model::Fill;
use serde_json::{Value, json};

use super::graph::issue_graph;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{Rules, php_bool, php_string, validate};
use crate::mcp::{McpContext, Tool, ToolError, ToolOutput};
use crate::modules::issues::identifier::{self, IssueCall, IssueNotFound};
use crate::modules::issues::models::{Issue, IssueRelation};
use crate::modules::issues::refs::{find_issue_by_identifier, issue_not_found_text};
use crate::modules::teams::models::Team;
use crate::modules::workspaces::mcp::resolve::{WORKSPACE_SLUG_DESCRIPTION, resolve_workspace, workspace_slug};

const DESCRIPTION: &str = "Create or remove a relation (graph edge) between two issues in the same workspace. \
     DIRECTION MATTERS: type=\"blocks\" with from=A, to=B means \"A blocks B\" — read from B the same edge \
     appears as `blocked_by` in issues-get. type=\"related\" is symmetric (one edge, visible from both \
     sides). type=\"duplicate\" with from=A, to=B means \"A duplicates B\" and appears as `duplicate_of` on A. \
     Pass remove=true to delete an existing edge instead of creating one. Self-links and duplicate edges are \
     rejected. This tool does NOT touch hierarchy — set an epic/sub-issue relationship with the `parent` field \
     on issues-create / issues-update. Returns the full relation graph of the `from` issue after the change.";

const RULES: Rules = &[
    ("from", r"required|string|regex:/^[A-Za-z]+-\d+$/"),
    ("to", r"required|string|regex:/^[A-Za-z]+-\d+$/"),
    ("type", "required|string|in:blocks,related,duplicate"),
    ("remove", "nullable|boolean"),
];

pub struct IssuesLink;

#[async_trait]
impl Tool for IssuesLink {
    fn name(&self) -> &'static str {
        "issues-link"
    }

    fn description(&self) -> &'static str {
        DESCRIPTION
    }

    fn input_schema(&self) -> Value {
        json!({
            "properties": {
                "from": {
                    "description": "Source issue identifier (e.g. \"LAM-275\"). For type=\"blocks\" this is \
                                    the BLOCKING issue.",
                    "type": "string",
                },
                "to": {
                    "description": "Target issue identifier (e.g. \"LAM-280\"). For type=\"blocks\" this is \
                                    the BLOCKED issue.",
                    "type": "string",
                },
                "type": {
                    "description": "\"blocks\" (from blocks to), \"related\" (symmetric), or \"duplicate\" \
                                    (from duplicates to).",
                    "type": "string",
                },
                "remove": {
                    "description": "Set true to delete the edge instead of creating it (default false).",
                    "type": "boolean",
                },
                "workspace_slug": { "description": WORKSPACE_SLUG_DESCRIPTION, "type": "string" },
            },
            "type": "object",
            "required": ["from", "to", "type"],
        })
    }

    fn rules(&self) -> Rules {
        RULES
    }

    fn unvalidated_properties(&self) -> &'static [&'static str] {
        &["workspace_slug"]
    }

    async fn call(&self, ctx: &McpContext, arguments: Value) -> ToolOutput {
        ToolError::output(issues_link(ctx, &arguments).await)
    }
}

#[derive(Fill)]
#[fills(IssueRelation)]
struct NewRelation {
    source_issue_id: u64,
    target_issue_id: u64,
    kind: String,
    created_by_user_id: Option<u64>,
}

/// "TEAMKEY-N" with the issue's own team (PHP's `issueIdentifier`).
async fn identifier_of(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<String> {
    let key = ws
        .query::<Team>()
        .filter(Team::id.eq(issue.team_id))
        .value(Team::key)
        .await?
        .unwrap_or_default();
    Ok(format!("{key}-{}", issue.number))
}

async fn issues_link(ctx: &McpContext, arguments: &Value) -> Result<Value, ToolError> {
    let ws = resolve_workspace(ctx, workspace_slug(arguments)?).await?;
    let args = validate(&IssuesLink, arguments)?;

    let (from_typed, to_typed) = (
        args.get("from").map(php_string).unwrap_or_default(),
        args.get("to").map(php_string).unwrap_or_default(),
    );
    let from = find_issue_by_identifier(&ws, &from_typed)
        .await?
        .map_err(ToolError::Message)?;
    let to = find_issue_by_identifier(&ws, &to_typed)
        .await?
        .map_err(ToolError::Message)?;

    let from_name = identifier_of(&ws, &from).await?;
    let to_name = identifier_of(&ws, &to).await?;
    if from.id == to.id {
        return Err(ToolError::message(format!(
            "Cannot link an issue to itself ({from_name})."
        )));
    }

    let kind = args.get("type").map(php_string).unwrap_or_default();
    let remove = args.get("remove").is_some_and(php_bool);
    // `related` is symmetric: a single row serves both directions, so both the duplicate check and
    // the removal look at the reverse row too.
    let symmetric = kind == "related";

    let refused = |message: String| Err(ToolError::message(message));
    let already_exists = format!("A '{kind}' link between {from_name} and {to_name} already exists.");

    let outcome = db::transaction_with_attempts(3, async |_| {
        // Both issues locked in id order, whichever way the call names them: concurrent calls
        // queue here instead of each seeing no edge.
        let (first, second) = if from.id < to.id { (&from, &to) } else { (&to, &from) };
        for issue in [first, second] {
            // Both were read through this door above: one gone since is the lookup's "not found".
            if let Err(error) = ws.lock(issue).await {
                let error = identifier::gone_since_read(IssueCall::Row, error);
                if error.downcast_ref::<IssueNotFound>() != Some(&IssueNotFound::Issue) {
                    return Err(error);
                }
                let typed = if issue.id == from.id { &from_typed } else { &to_typed };
                return Ok(Err(issue_not_found_text(typed)));
            }
        }

        let mut ends = IssueRelation::source_issue_id.eq(from.id) & IssueRelation::target_issue_id.eq(to.id);
        if symmetric {
            ends |= IssueRelation::source_issue_id.eq(to.id) & IssueRelation::target_issue_id.eq(from.id);
        }
        let existing = ws
            .query::<IssueRelation>()
            .filter(IssueRelation::kind.eq(&kind) & ends)
            .order_by(IssueRelation::id)
            // A plain read: a locking one takes next-key locks on neighbouring edges and the
            // index's supremum, so links on unrelated pairs deadlocked on insert intention often
            // enough to exhaust the retries (task 2.9, `links_on_disjoint_pairs_never_fail`).
            // PRECONDITION: the two issue locks above must stay this transaction's first statements,
            // with no plain read before them; only then is this read's snapshot taken after any call
            // on the same pair committed. A plain read moved above them would let a reverse-direction
            // `related` duplicate in silently (the unique key only catches the same direction).
            // `tests/mcp_issues_write_locks.rs` checks the order.
            .get()
            .await?;

        if remove {
            if existing.is_empty() {
                return Ok(Err(format!("No '{kind}' link exists from {from_name} to {to_name}.")));
            }
            for relation in &existing {
                ws.force_delete(relation).await?;
            }
            return Ok(Ok("removed"));
        }
        if !existing.is_empty() {
            return Ok(Err(already_exists.clone()));
        }
        ws.create(NewRelation {
            source_issue_id: from.id,
            target_issue_id: to.id,
            kind: kind.clone(),
            created_by_user_id: Some(ctx.user.id),
        })
        .await?;
        Ok(Ok("created"))
    })
    .await;

    let action = match outcome {
        Ok(Ok(action)) => action,
        Ok(Err(message)) => return refused(message),
        Err(error) if db::is_unique_violation(&error) => return refused(already_exists),
        Err(error) => return Err(error.into()),
    };

    let graph = issue_graph(&ws, &from).await?;
    Ok(json!({
        "action": action,
        "from": from_name,
        "to": to_name,
        "type": kind,
        "relations": {
            "blocks": graph.blocks,
            "blocked_by": graph.blocked_by,
            "related": graph.related,
            "duplicate_of": graph.duplicate_of,
        },
        "url": format!("/issues/{from_name}"),
    }))
}
