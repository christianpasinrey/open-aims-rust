//! `/files/{kind}/{id}`: attachments live on the private disk and only members of the workspace
//! download them (the fork's `ResourceFileController`).

mod support;

#[path = "../database/migrations/2026_12_23_170000_media_make_attachments_private.rs"]
mod make_private;

use app::models::User;
use app::modules::media::models::Media;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::php_dataset::{PhpDataset, php_dataset};

const PAGE: &str = "<html><script>alert(1)</script></html>";

/// Uploads a file to the first issue of A and returns its media row.
async fn upload(app: &Application, data: &PhpDataset) -> laravel::Result<Media> {
    app.post("/issues/ENG-1/resources")
        .acting_as(&data.a.user)
        .attach("file", Attachment::from_data(PAGE, "Informe año.html"))
        .form([("type", "file")])
        .await
        .assert_redirect();
    Media::query().first_or_fail().await
}

#[laravel::test]
async fn a_member_downloads_the_file_and_nobody_else(app: Application) -> laravel::Result<()> {
    let public = storage::fake("public")?;
    let private = storage::fake("local")?;
    let data = php_dataset(&app).await?;
    let media = upload(&app, &data).await?;
    let path = format!("{}/{}", media.id, media.file_name);
    private.assert_exists(&path).await;
    public.assert_missing(&path).await;
    let uri = format!("/files/issue/{}", media.model_id);

    let guest = User::factory().create().await?;
    support::join(&data.a.workspace, &guest, "guest").await?;
    for reader in [&data.a.user, &guest] {
        let file = app.get(&uri).acting_as(reader).await;
        file.assert_ok()
            .assert_header("content-type", "application/octet-stream")
            .assert_header("x-content-type-options", "nosniff")
            .assert_header("content-security-policy", "sandbox")
            .assert_header("cache-control", "max-age=600, private");
        let disposition = file.header("content-disposition").unwrap();
        assert!(disposition.starts_with("attachment;"), "{disposition}");
        assert!(disposition.contains("a%C3%B1o.html"), "{disposition}");
        assert_eq!(file.text(), PAGE);
    }

    app.get(&uri).await.assert_redirect_to("/login");
    app.get(&uri).acting_as(&data.b.user).await.assert_not_found();
    for wrong in [
        format!("/files/project/{}", media.model_id),
        format!("/files/plan/{}", media.model_id),
        "/files/issue/999999".to_owned(),
        "/files/issue/abc".to_owned(),
    ] {
        app.get(&wrong).acting_as(&data.a.user).await.assert_not_found();
    }

    private.delete(&path).await?;
    app.get(&uri).acting_as(&data.a.user).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_issue_page_links_to_the_download(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let data = php_dataset(&app).await?;
    let media = upload(&app, &data).await?;

    let response = app.get("/issues/ENG-1").acting_as(&data.a.user).await;
    let page = response.assert_inertia();
    let listed: &Value = &page.page().props["issue"]["resources"];
    let expected = format!(
        "{}/files/issue/{}",
        laravel::config().app.url.trim_end_matches('/'),
        media.model_id
    );
    assert!(listed.to_string().contains(&expected), "{listed}");

    Ok(())
}

/// The rows copied from PHP say `public`; their files are copied to the private disk.
#[laravel::test]
async fn the_migration_marks_attachments_as_private(_app: Application) -> laravel::Result<()> {
    let attachment = create!(Media::factory() { model_id: 1_u64, disk: "public", conversions_disk: "public" }).await?;
    let other = create!(Media::factory() { model_id: 2_u64, disk: "public", collection_name: "avatar" }).await?;

    laravel::db::transaction(async |tx| make_private::migrate(tx).await).await?;

    let row = Media::find_or_fail(attachment.id).await?;
    assert_eq!(
        (row.disk.as_str(), row.conversions_disk.as_deref()),
        ("local", Some("local"))
    );
    assert_eq!(Media::find_or_fail(other.id).await?.disk, "public");

    Ok(())
}
