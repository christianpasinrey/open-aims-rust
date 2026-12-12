//! Who a page or a tool may name. `users` holds no workspace column, so membership is what ties a
//! user to the workspace: a user is shown only while a member of it, and anyone else (never a
//! member, gone since, or reached through a corrupt reference) is left out, so callers show `null`.

use std::collections::{HashMap, HashSet};

use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::workspaces::models::WorkspaceMember;

/// The users among `ids` who are members of the workspace now, by id, in one query (none for no ids).
pub async fn member_users(
    ws: &CurrentWorkspace,
    ids: impl IntoIterator<Item = u64>,
) -> laravel::Result<HashMap<u64, User>> {
    let ids: Vec<u64> = ids.into_iter().collect::<HashSet<_>>().into_iter().collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let members = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.is_in(ids.clone()))
        .select_column(WorkspaceMember::user_id);
    Ok(User::query()
        .filter(User::id.is_in(ids) & User::id.is_in(members))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect())
}
