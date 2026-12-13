//! PHP's `IssueViewShowController::show`: no page of its own, a redirect to `/issues` with the saved
//! filters spelled out in the query string (see [`filters::issues_url`]).

use laravel::prelude::*;

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::teams::models::Team;
use crate::modules::views::filters::issues_url;
use crate::modules::views::lookup::{not_found, visible_view};

pub async fn show(ws: CurrentWorkspace, Params(view): Params<String>) -> laravel::Result<Redirect> {
    let id = route_id_or_404(&view)?;
    let view = visible_view(&ws, id).await?.ok_or_else(not_found)?;

    // A team view names its team's key; a team of another workspace is not one the door shows.
    let team = match (view.scope.as_str(), view.team_id) {
        ("team", Some(team_id)) => ws.query::<Team>().filter(Team::id.eq(team_id)).first().await?,
        _ => None,
    };
    Ok(Redirect::to(issues_url(
        &view,
        team.as_ref().map(|team| team.key.as_str()),
    )))
}
