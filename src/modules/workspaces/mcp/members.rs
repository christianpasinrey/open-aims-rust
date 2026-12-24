//! PHP: `ResolvesWorkspace::resolveWorkspaceMember`, which the issue, project and initiative tools
//! share to read a person argument (an assignee, a lead, an owner).

use serde_json::json;

use crate::core::text::slug;
use crate::core::workspace::CurrentWorkspace;
use crate::mcp::validation::{php_int, php_is_numeric, php_trim};
use crate::models::User;
use crate::modules::workspaces::models::WorkspaceMember;

/// PHP's `resolveWorkspaceMember`: `"me"`, a numeric id, an email or a full name, restricted to members of the
/// workspace. `Ok(None)` without a reference, `Err(())` for anyone who is not a member.
pub async fn workspace_member(
    ws: &CurrentWorkspace,
    reference: Option<&str>,
    current_user_id: u64,
) -> laravel::Result<Result<Option<u64>, ()>> {
    let Some(reference) = reference.map(php_trim).filter(|reference| !reference.is_empty()) else {
        return Ok(Ok(None));
    };
    let candidate = if reference == "me" {
        i64::try_from(current_user_id).unwrap_or(0)
    } else if php_is_numeric(&json!(reference)) {
        php_int(&json!(reference))
    } else {
        let id = match User::query().filter(User::email.eq(reference)).value(User::id).await? {
            Some(id) => Some(id),
            None => member_called(ws, reference).await?,
        };
        id.map_or(0, |id| i64::try_from(id).unwrap_or(0))
    };
    let Ok(candidate) = u64::try_from(candidate) else {
        return Ok(Err(()));
    };
    if candidate == 0 {
        return Ok(Err(()));
    }

    let is_member = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::user_id.eq(candidate))
        .exists()
        .await?;
    Ok(if is_member { Ok(Some(candidate)) } else { Err(()) })
}

/// The only active member of that name, however its case, accents and spaces are written.
async fn member_called(ws: &CurrentWorkspace, name: &str) -> laravel::Result<Option<u64>> {
    let wanted = slug(name);
    let ids = ws.query::<WorkspaceMember>().pluck(WorkspaceMember::user_id).await?;
    let mut named = User::query()
        .filter(User::id.is_in(ids) & User::disabled_at.is_null())
        .get()
        .await?
        .into_iter()
        .filter(|user| !wanted.is_empty() && slug(&user.name) == wanted);
    match (named.next(), named.next()) {
        (Some(user), None) => Ok(Some(user.id)),
        _ => Ok(None),
    }
}
