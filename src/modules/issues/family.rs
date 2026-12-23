//! Which issue may hang from which: the fork's `IssueFamily::parentRefusal`.

use std::collections::HashSet;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParentRefusal {
    Itself,
    /// No such issue in this workspace, or a trashed one.
    Missing,
    /// It already hangs from the issue, at any depth.
    Below,
}

/// Why `parent_id` cannot be the parent of `issue`; `None` when it can. Read before the write, not
/// under its lock: two edits at once can still close a loop, so whoever walks parents remembers
/// what it has seen, as this walk does.
pub async fn parent_refusal(
    ws: &CurrentWorkspace,
    issue: &Issue,
    parent_id: u64,
) -> laravel::Result<Option<ParentRefusal>> {
    if parent_id == issue.id {
        return Ok(Some(ParentRefusal::Itself));
    }

    let mut seen = HashSet::new();
    let mut next = Some(parent_id);
    while let Some(id) = next {
        if id == issue.id {
            return Ok(Some(ParentRefusal::Below));
        }
        if !seen.insert(id) {
            break;
        }
        match ws.query::<Issue>().filter(Issue::id.eq(id)).first().await? {
            Some(above) => next = above.parent_issue_id,
            None if id == parent_id => return Ok(Some(ParentRefusal::Missing)),
            None => break,
        }
    }

    Ok(None)
}
