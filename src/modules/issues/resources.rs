//! PHP's `IssueResourceController`: add a link or an uploaded file to an issue, and remove one.
//!
//! Any member of the workspace may (decision D1). Adding and removing run in one transaction with
//! the activity row; the file of an upload is written inside it and removed again when it is undone.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::{Value, json};

use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::issues::identifier::IssueCall;
use crate::modules::issues::models::{Issue, IssueResource};
use crate::modules::issues::{activity, identifier};
use crate::modules::media::files;
use crate::modules::media::forms::{FileForm, Kind, LinkForm, file_display_name};

#[derive(Fill)]
#[fills(IssueResource)]
struct NewResource {
    issue_id: u64,
    kind: String,
    purpose: Option<String>,
    name: String,
    url: Option<String>,
    created_by_user_id: u64,
}

/// The purpose of a link where the work can be tried.
pub(crate) const TRY: &str = "probar";

/// The links of the issue, newest first.
pub(crate) async fn links_of(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<Value>> {
    let links = ws
        .query::<IssueResource>()
        .filter(IssueResource::issue_id.eq(issue.id) & IssueResource::kind.eq("link"))
        .order_by(IssueResource::id.desc())
        .get()
        .await?;
    Ok(links
        .iter()
        .map(|link| json!({ "id": link.id, "kind": link.purpose, "name": link.name, "url": link.url }))
        .collect())
}

/// What an issue's link takes beyond the name and URL every link has.
#[laravel::input]
#[validate(authenticated)]
struct PurposeForm {
    #[validate(one_of(["probar", "diseno", "documento"]))]
    kind: Option<String>,
}

#[derive(Fill)]
#[fills(IssueResource)]
struct LeftAgain {
    name: String,
    purpose: Sometimes<Option<String>>,
}

/// `POST /issues/{identifier}/resources`.
pub async fn store(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
    mut request: Request,
) -> laravel::Result<Redirect> {
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;

    request.load_input().await?;
    let kind: Kind = request.parse()?;
    match kind.kind.as_ref().and_then(Value::as_str) {
        Some("link") => {
            let link: LinkForm = request.validate().await?;
            let purpose: PurposeForm = request.validate().await?;
            save_link(&ws, &issue, link, purpose.kind).await?;
        }
        Some("file") => add_file(&ws, &issue, request.validate().await?).await?,
        _ => {
            return Err(laravel::abort_with(
                422,
                laravel::lang::get!(r#"Resource type must be "file" or "link"."#),
            ));
        }
    }

    Ok(Redirect::back())
}

/// The fork's `IssueLinks::save`: a URL the issue already has is updated instead of repeated, so an
/// agent can leave it again on every round. Without a purpose it keeps the one it had.
pub(crate) async fn save_link(
    ws: &CurrentWorkspace,
    issue: &Issue,
    form: LinkForm,
    purpose: Option<String>,
) -> laravel::Result<IssueResource> {
    let user_id = ws.user_id();
    db::transaction(async |_| {
        // Two saves of the same URL at once: the second waits here and finds the first one's row.
        ws.lock(issue)
            .await
            .map_err(|error| identifier::gone_since_read(IssueCall::Row, error))?;
        let links = ws
            .query::<IssueResource>()
            .filter(IssueResource::issue_id.eq(issue.id) & IssueResource::kind.eq("link"))
            .get()
            .await?;
        // Compared here: the column's collation takes `/A` for `/a`.
        if let Some(link) = links.iter().find(|link| link.url.as_ref() == Some(&form.url)) {
            let again = LeftAgain {
                name: form.name,
                purpose: purpose.map_or(Sometimes::Missing, |purpose| Sometimes::Present(Some(purpose))),
            };
            return ws.update(link, again).await;
        }

        let resource = ws
            .create(NewResource {
                issue_id: issue.id,
                kind: "link".to_owned(),
                purpose,
                name: form.name,
                url: Some(form.url),
                created_by_user_id: user_id,
            })
            .await
            .map_err(|error| identifier::gone_since_read(IssueCall::Child, error))?;
        activity::resource_added(
            ws,
            issue,
            Some(user_id),
            resource.id,
            "link",
            &resource.name,
            resource.url.as_deref(),
        )
        .await?;
        Ok(resource)
    })
    .await
}

async fn add_file(ws: &CurrentWorkspace, issue: &Issue, form: FileForm) -> laravel::Result<()> {
    let display_name = file_display_name(&form)?;

    let user_id = ws.user_id();
    files::transaction(async |written| {
        let resource = ws
            .create(NewResource {
                issue_id: issue.id,
                kind: "file".to_owned(),
                purpose: None,
                name: display_name,
                url: None,
                created_by_user_id: user_id,
            })
            .await
            .map_err(|error| identifier::gone_since_read(IssueCall::Child, error))?;
        files::attach(ws, &resource, &form.file, written).await?;
        activity::resource_added(ws, issue, Some(user_id), resource.id, "file", &resource.name, None).await
    })
    .await
}

/// `DELETE /issues/{identifier}/resources/{id}`: the resource must be this issue's.
pub async fn destroy(
    ws: CurrentWorkspace,
    Params((identifier, id)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    // Digits only, as PHP's `whereNumber('id')` (a `u64` parse would also take `+5`).
    let id = route_id_or_404(&id)?;
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;
    remove(&ws, &issue, id.unwrap_or(0)).await?;
    Ok(Redirect::back())
}

/// Removes the resource `id` of `issue`, its files and all, and records it.
///
/// The issue is locked first and the resource read inside that transaction, after the lock (the
/// project and cycle pattern, task 3.5): of two deletes of one resource the second waits for the
/// first and answers `404`, with no second `resource_removed` (D76; Phase 2's M8 had accepted PHP's
/// two). The issue's lock is a direct record lock (no subquery), so the plain read after it sees
/// every delete committed before the lock was granted.
pub(crate) async fn remove(ws: &CurrentWorkspace, issue: &Issue, id: u64) -> laravel::Result<()> {
    let user_id = ws.user_id();
    let removed = db::transaction(async |_| {
        let locked = ws
            .lock(issue)
            .await
            .map_err(|error| identifier::gone_since_read(IssueCall::Row, error))?;
        let Some(resource) = ws
            .query::<IssueResource>()
            .filter(IssueResource::issue_id.eq(locked.id) & IssueResource::id.eq(id))
            .first()
            .await?
        else {
            return Err(laravel::abort_with(404, laravel::lang::get!("Resource not found.")));
        };
        let media = files::delete_media_of(ws, &resource).await?;
        ws.force_delete(&resource).await?;
        activity::resource_removed(ws, &locked, Some(user_id), &resource.kind, &resource.name).await?;
        Ok(media)
    })
    .await?;
    files::remove_files(&removed).await;
    Ok(())
}
