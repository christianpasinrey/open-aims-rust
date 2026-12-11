//! PHP: `App\Modules\Issues\Mcp\Tools\ReadsIssueGraph`, the issue relation graph in the groupings the
//! issue detail page uses.
//!
//! Direction matters: a row (source=A, target=B, type=blocks) means A blocks B, and read from B the
//! same row is "blocked by A". `related` is symmetric and merged from both directions. `duplicate`
//! from the source means "this issue duplicates the target", hence `duplicate_of`.
//!
//! The relations are read from the source side through the door (`ws.query::<IssueRelation>()`),
//! so a row whose other end is in another workspace is not seen from either side; the other issues
//! are read through the door too, and a relation whose other issue is not visible (deleted, or not
//! the workspace's) is dropped, as PHP drops a relation whose `target` or `source` did not load.
//! Four queries, however many relations there are.

use serde_json::{Value, json};

use super::board::by_id;
use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::{Issue, IssueRelation};
use crate::modules::teams::models::{Team, WorkflowState};

/// The four lists of an issue's graph, each entry `{identifier, title, state}`.
pub struct IssueGraph {
    pub blocks: Vec<Value>,
    pub blocked_by: Vec<Value>,
    pub related: Vec<Value>,
    pub duplicate_of: Vec<Value>,
}

/// PHP's `issueGraph($issue)`.
pub async fn issue_graph(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<IssueGraph> {
    let mut relations = ws
        .query::<IssueRelation>()
        .filter(IssueRelation::source_issue_id.eq(issue.id) | IssueRelation::target_issue_id.eq(issue.id))
        .order_by(IssueRelation::id)
        .get()
        .await?;
    // MySQL reads PHP's `where source_issue_id = ?` through the unique key (source, target, type), so
    // the rows this issue is the source of come in target order, whatever order they were made in
    // (the rows it is the target of come in id order, through `(target, type)`). The sort is stable.
    // PHP's query has no ORDER BY, so this order is the optimizer's choice there, not a contract: the
    // fixtures pin what it chose; if MySQL ever plans it differently the fixture, not PHP's intent, moves.
    relations.sort_by_key(|relation| (relation.source_issue_id == issue.id).then_some(relation.target_issue_id));

    let others: Vec<u64> = relations
        .iter()
        .map(|relation| {
            if relation.source_issue_id == issue.id {
                relation.target_issue_id
            } else {
                relation.source_issue_id
            }
        })
        .collect();
    let issues = by_id(
        ws.query::<Issue>()
            .filter(Issue::id.is_in(others.clone()))
            .get()
            .await?,
        |other| other.id,
    );
    let teams = by_id(
        ws.query::<Team>()
            .filter(Team::id.is_in(issues.values().map(|other| other.team_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |team| team.id,
    );
    let states = by_id(
        ws.query::<WorkflowState>()
            .filter(WorkflowState::id.is_in(issues.values().map(|other| other.workflow_state_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |state| state.id,
    );

    let shape = |id: u64| -> Option<Value> {
        let other = issues.get(&id)?;
        let key = teams.get(&other.team_id).map_or("", |team| team.key.as_str());
        Some(json!({
            "identifier": format!("{key}-{}", other.number),
            "title": other.title,
            "state": states.get(&other.workflow_state_id).map(|state| &state.name),
        }))
    };
    // Rows this issue is the source of, then those it is the target of: PHP reads them in two queries.
    let outgoing = |kind: &str| -> Vec<Value> {
        relations
            .iter()
            .filter(|relation| relation.source_issue_id == issue.id && relation.kind == kind)
            .filter_map(|relation| shape(relation.target_issue_id))
            .collect()
    };
    let incoming = |kind: &str| -> Vec<Value> {
        relations
            .iter()
            .filter(|relation| relation.target_issue_id == issue.id && relation.kind == kind)
            .filter_map(|relation| shape(relation.source_issue_id))
            .collect()
    };

    let mut related = outgoing("related");
    related.extend(incoming("related"));
    let mut seen = Vec::new();
    related.retain(|entry| {
        let identifier = entry["identifier"].clone();
        let new = !seen.contains(&identifier);
        seen.push(identifier);
        new
    });

    Ok(IssueGraph {
        blocks: outgoing("blocks"),
        blocked_by: incoming("blocks"),
        related,
        duplicate_of: outgoing("duplicate"),
    })
}
