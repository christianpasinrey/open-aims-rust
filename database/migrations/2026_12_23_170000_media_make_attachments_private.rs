use laravel::db::Transaction;

/// Attachments move from the public disk to the private one. Their files are copied straight to
/// `storage/app/private` with the data (`docs/cutover.md`), so only the rows change here.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE `media` SET `disk` = 'local', `conversions_disk` = 'local' \
         WHERE `disk` = 'public' AND `collection_name` = 'attachment'",
    )
    .update()
    .await?;

    Ok(())
}
