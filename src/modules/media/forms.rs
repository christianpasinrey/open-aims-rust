//! The request bodies of PHP's resource controllers (the issue, project and cycle ones are the same
//! controller copied): a link or an uploaded file, told apart by `type`, and the name a file is
//! listed under.

use laravel::http::UploadedFile;
use laravel::validation::{InvalidInput, Sometimes};
use serde_json::Value;

/// `varchar(200)` of a resource's `name`, and PHP's `max:200`.
const NAME_LENGTH: usize = 200;
/// `varchar(255)` of `media.name`.
const MEDIA_NAME_LENGTH: usize = 255;

/// The `{id}` of a resource route: digits only (PHP's `whereNumber`/`\d+`; `+5` or `abc` is the
/// router's plain `404`), and a number no `u64` holds names no resource, which is `None`.
pub(crate) fn route_id(raw: &str) -> laravel::Result<Option<u64>> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(laravel::abort(404));
    }
    Ok(raw.parse().ok())
}

/// What `type` holds, whatever it is: PHP checks it before it validates anything else.
#[laravel::input]
pub(crate) struct Kind {
    #[serde(rename = "type")]
    pub(crate) kind: Option<Value>,
}

#[laravel::input]
#[validate(authenticated)]
pub(crate) struct LinkForm {
    #[validate(required, max_length(200))]
    pub(crate) name: String,
    #[validate(required, url, max_length(1024))]
    pub(crate) url: String,
}

#[laravel::input]
#[validate(authenticated)]
pub(crate) struct FileForm {
    #[validate(required, file, max_kilobytes(25600))]
    pub(crate) file: UploadedFile,
    #[validate(max_length(200))]
    pub(crate) name: Sometimes<Option<String>>,
}

/// The name a file resource is listed under: the one sent, else the client's file name cut to the
/// column. Refuses what PHP refuses (or fails on) before anything is written.
pub(crate) fn file_display_name(form: &FileForm) -> laravel::Result<String> {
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
    match &form.name {
        Sometimes::Present(Some(name)) => Ok(name.clone()),
        // PHP's `sometimes|string`: a name that was sent blank is null, which is not a string.
        Sometimes::Present(None) => Err(InvalidInput::new()
            .with("name", "The name field must be a string.")
            .into()),
        Sometimes::Missing => Ok(form.file.client_name().chars().take(NAME_LENGTH).collect()),
    }
}
