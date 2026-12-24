use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use super::present::Presenter;
use crate::core::portal::ClientPortal;
use crate::modules::issues::models::Issue;
use crate::modules::projects::models::Project;

/// Epics with their stories, each with what was written for the client and how far it is; the tasks
/// go folded inside.
pub async fn show(portal: ClientPortal, Params(slug): Params<String>) -> laravel::Result<Page> {
    let project = portal
        .projects()
        .filter(Project::slug.eq(slug))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let work = portal.work(Some(&project)).await?;
    let presenter = Presenter::new(&work);
    let tree = &presenter.tree;
    let areas: Vec<Value> = tree
        .areas()
        .map(|area| {
            let children = || tree.children(area).iter().copied();
            let mut row = presenter.group(area);
            row["stories"] = json!(presenter.stories(children()));
            row["tasks"] = json!(presenter.tasks(children()));
            row
        })
        .collect();
    let roots: Vec<&Issue> = tree.roots().collect();

    Ok(inertia::render(
        "portal/Project",
        props! {
            project => json!({
                "slug": project.slug,
                "name": project.name,
                "color": project.color,
                "icon": project.icon,
                "description": project.description,
                "target_date": project.target_date.map(|day| day.to_string()),
                "progress": presenter.work.progress(&tree.all_leaves()),
            }),
            areas => areas,
            stories => presenter.stories(roots.iter().copied()),
            tasks => presenter.tasks(roots.iter().copied()),
            portal_preview => portal.preview(),
        },
    ))
}
