use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::present::{self, Presenter};
use crate::core::portal::ClientPortal;
use crate::http::toast;
use crate::models::User;
use crate::models::php_date::iso8601;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

#[laravel::input]
#[validate(authenticated)]
struct NewComment {
    #[validate(required, max_length(10000))]
    body: String,
}

pub async fn show(portal: ClientPortal, Params(identifier): Params<String>) -> laravel::Result<Page> {
    let id = issue_or_404(&portal, &identifier).await?;
    let project = portal
        .projects()
        .filter(Project::id.eq(id.project_id.unwrap_or_default()))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let work = portal.work(Some(&project)).await?;
    let presenter = Presenter::new(&work);
    let tree = &presenter.tree;
    let issue = work
        .issues
        .iter()
        .find(|issue| issue.id == id.id)
        .ok_or_else(|| laravel::abort(404))?;

    let comments = portal.comments(issue).await?;
    let authors: HashMap<u64, User> = User::query()
        .filter(User::id.is_in(comments.iter().map(|comment| comment.user_id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user))
        .collect();
    let comments: Vec<Value> = comments
        .iter()
        .map(|comment| present::comment(&portal, comment, authors.get(&comment.user_id)))
        .collect();

    // How far it is and what is inside, for stories and epics only.
    let group = (!tree.is_task(issue)).then(|| {
        let mut group = presenter.group(issue);
        group["children"] = tree
            .children(issue)
            .iter()
            .map(|child| {
                let mut row = presenter.summary(child);
                row["progress"] = if tree.is_task(child) {
                    Value::Null
                } else {
                    json!(presenter.work.progress(&tree.leaves(child)))
                };
                row
            })
            .collect();
        group
    });

    Ok(inertia::render(
        "portal/Task",
        props! {
            task => json!({
                "identifier": presenter.work.identifier(issue),
                "title": issue.title,
                // What was written for the client; the description is internal.
                "description": issue.client_summary,
                "state": presenter.work.state_json(issue),
                "epic": tree.parent(issue).map(|epic| json!({
                    "identifier": presenter.work.identifier(epic), "title": epic.title,
                })),
                "project": json!({ "slug": project.slug, "name": project.name }),
                "updated_at": issue.updated_at.as_ref().map(iso8601),
            }),
            group => group,
            comments => comments,
            deliveries => portal.deliveries(issue).await?,
            portal_preview => portal.preview(),
        },
    ))
}

pub async fn comment(
    portal: ClientPortal,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let issue = issue_or_404(&portal, &identifier).await?;
    let form: NewComment = request.validate().await?;
    portal.comment(&issue, &form.body).await?;
    toast::success(laravel::lang::get!("Comment sent."))?;

    Ok(Redirect::back())
}

async fn issue_or_404(portal: &ClientPortal, identifier: &str) -> laravel::Result<Issue> {
    portal.issue(identifier).await?.ok_or_else(|| laravel::abort(404))
}
