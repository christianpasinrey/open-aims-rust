//! What the issue's page shows of its criteria, questions, deliveries and variants.

use serde_json::{Value, json};

use super::models::Delivery;
use super::{criteria, deliveries, questions, variants};
use crate::core::workspace::CurrentWorkspace;
use crate::models::User;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::Team;
use crate::modules::workspaces::models::WorkspaceMember;

/// `parent` is the issue it hangs from, with its team.
pub async fn of(ws: &CurrentWorkspace, issue: &Issue, team: &Team, parent: Option<&Issue>) -> laravel::Result<Value> {
    let rows = ws
        .query::<Delivery>()
        .filter(Delivery::issue_id.eq(issue.id))
        .order_by(Delivery::id.desc())
        .get()
        .await?;
    let comparison = match issue.variant_label {
        Some(_) => None,
        None => variants::comparison(ws, issue).await?,
    };
    let variant_of = parent.filter(|_| issue.variant_label.is_some()).map(|parent| {
        // A variant is created in the team of its intent.
        json!({ "identifier": format!("{}-{}", team.key, parent.number), "title": parent.title })
    });

    Ok(json!({
        "criteria": criteria::json(&criteria::of(ws, issue).await?),
        "questions": questions::json(ws, &questions::of(ws, issue).await?).await?,
        "appetite": issue.appetite,
        "in_review": issue.in_review_since.is_some(),
        "variant_label": issue.variant_label,
        "variant_of": variant_of,
        "deliveries": deliveries::json(ws, &rows).await?,
        "comparison": comparison,
        "members": assignable(ws).await?,
        "can_decide": ws.is_editor(),
    }))
}

/// Who a variant can be given to, the agents first.
async fn assignable(ws: &CurrentWorkspace) -> laravel::Result<Vec<Value>> {
    let members = ws
        .query::<WorkspaceMember>()
        .filter(WorkspaceMember::role.ne("guest"))
        .select_column(WorkspaceMember::user_id);
    let users = User::query()
        .filter(User::id.is_in(members) & User::disabled_at.is_null())
        .order_by(User::is_agent.desc())
        .order_by(User::name)
        .get()
        .await?;
    Ok(users
        .iter()
        .map(|user| json!({ "id": user.id, "name": user.name, "is_agent": user.is_agent }))
        .collect())
}
