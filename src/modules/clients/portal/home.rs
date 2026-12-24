use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use super::present::Presenter;
use crate::core::portal::ClientPortal;
use crate::modules::projects::models::Project;

pub async fn index(portal: ClientPortal) -> laravel::Result<Page> {
    let projects = portal.projects().order_by(Project::name).get().await?;
    let work = portal.work(None).await?;
    let presenter = Presenter::new(&work);
    let leaves = presenter.tree.all_leaves();
    let rows: Vec<Value> = projects
        .iter()
        .map(|project| {
            let own: Vec<_> = leaves
                .iter()
                .copied()
                .filter(|issue| issue.project_id == Some(project.id))
                .collect();
            json!({
                "slug": project.slug,
                "name": project.name,
                "color": project.color,
                "icon": project.icon,
                "target_date": project.target_date.map(|day| day.to_string()),
                "progress": presenter.work.progress(&own),
            })
        })
        .collect();

    Ok(inertia::render(
        "portal/Home",
        props! {
            client => json!({ "name": portal.client().display_name() }),
            projects => rows,
            portal_preview => portal.preview(),
        },
    ))
}
