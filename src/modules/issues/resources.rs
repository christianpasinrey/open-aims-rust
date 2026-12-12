//! PHP's `IssueResourceController`: add a link or an uploaded file to an issue, and remove one.
//!
//! Any member of the workspace may (decision D1). Adding and removing run in one transaction with
//! the activity row; the file of an upload is written inside it and removed again when it is undone.

use laravel::db;
use laravel::http::UploadedFile;
use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::Value;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::{Issue, IssueResource};
use crate::modules::issues::{activity, identifier};
use crate::modules::media::files;
use crate::modules::media::models::{ISSUE_RESOURCE_MEDIA, Media};

/// `varchar(200)` of `issue_resources.name`, and PHP's `max:200`.
const NAME_LENGTH: usize = 200;
/// `varchar(255)` of `media.name`.
const MEDIA_NAME_LENGTH: usize = 255;

/// What `type` holds, whatever it is: PHP checks it before it validates anything else.
#[laravel::input]
struct Kind {
    #[serde(rename = "type")]
    kind: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
struct LinkForm {
    #[validate(required, max_length(200))]
    name: String,
    #[validate(required, url, max_length(1024))]
    url: String,
}

#[laravel::input]
#[validate(authenticated)]
struct FileForm {
    #[validate(required, file, max_kilobytes(25600))]
    file: UploadedFile,
    #[validate(max_length(200))]
    name: Sometimes<Option<String>>,
}

#[derive(Fill)]
#[fills(IssueResource)]
struct NewResource {
    issue_id: u64,
    kind: String,
    name: String,
    url: Option<String>,
    created_by_user_id: u64,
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
        Some("link") => add_link(&ws, &issue, request.validate().await?).await?,
        Some("file") => add_file(&ws, &issue, request.validate().await?).await?,
        _ => return Err(laravel::abort_with(422, r#"Resource type must be "file" or "link"."#)),
    }

    Ok(Redirect::back())
}

async fn add_link(ws: &CurrentWorkspace, issue: &Issue, form: LinkForm) -> laravel::Result<()> {
    let user_id = ws.user_id();
    db::transaction(async |_| {
        let resource = ws
            .create(NewResource {
                issue_id: issue.id,
                kind: "link".to_owned(),
                name: form.name,
                url: Some(form.url),
                created_by_user_id: user_id,
            })
            .await?;
        activity::resource_added(
            ws,
            issue,
            Some(user_id),
            resource.id,
            "link",
            &resource.name,
            resource.url.as_deref(),
        )
        .await
    })
    .await
}

async fn add_file(ws: &CurrentWorkspace, issue: &Issue, form: FileForm) -> laravel::Result<()> {
    // PHP's multipart parser drops a part sent with `filename=""` (`UPLOAD_ERR_NO_FILE`), so the
    // request carries no file at all. The framework keeps the part; it is refused the same way.
    if form.file.client_name().is_empty() {
        return Err(InvalidInput::new().with("file", "The file field is required.").into());
    }
    // PHP stores a name that long in `media.name` too and fails there with a 500.
    if form.file.client_name().chars().count() > MEDIA_NAME_LENGTH {
        return Err(InvalidInput::new()
            .with(
                "file",
                format!("The file name must not be greater than {MEDIA_NAME_LENGTH} characters."),
            )
            .into());
    }
    let display_name = match form.name {
        Sometimes::Present(Some(name)) => name,
        // PHP's `sometimes|string`: a name that was sent blank is null, which is not a string.
        Sometimes::Present(None) => {
            return Err(InvalidInput::new()
                .with("name", "The name field must be a string.")
                .into());
        }
        Sometimes::Missing => form.file.client_name().chars().take(NAME_LENGTH).collect(),
    };

    let user_id = ws.user_id();
    files::transaction(async |written| {
        let resource = ws
            .create(NewResource {
                issue_id: issue.id,
                kind: "file".to_owned(),
                name: display_name,
                url: None,
                created_by_user_id: user_id,
            })
            .await?;
        files::attach(ws, &resource, &form.file, written).await?;
        activity::resource_added(ws, issue, Some(user_id), resource.id, "file", &resource.name, None).await
    })
    .await
}

/// `DELETE /issues/{identifier}/resources/{id}`: the resource must be this issue's.
pub async fn destroy(
    ws: CurrentWorkspace,
    Params((identifier, id)): Params<(String, u64)>,
) -> laravel::Result<Redirect> {
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;
    let Some(resource) = ws
        .query::<IssueResource>()
        .filter(IssueResource::issue_id.eq(issue.id) & IssueResource::id.eq(id))
        .first()
        .await?
    else {
        return Err(laravel::abort_with(404, "Resource not found."));
    };

    let user_id = ws.user_id();
    let removed = db::transaction(async |_| {
        let media = ws
            .query::<Media>()
            .filter(Media::model_type.eq(ISSUE_RESOURCE_MEDIA) & Media::model_id.eq(resource.id))
            .get()
            .await?;
        for row in &media {
            ws.force_delete(row).await?;
        }
        ws.force_delete(&resource).await?;
        activity::resource_removed(&ws, &issue, Some(user_id), &resource.kind, &resource.name).await?;
        Ok(media)
    })
    .await?;
    files::remove_files(&removed).await;

    Ok(Redirect::back())
}
