use laravel::db::Transaction;

/// `internal` (only the team) or `client` (the project's client reads it in the portal too).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        ALTER TABLE `comments`
          ADD COLUMN `visibility` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'internal' AFTER `body`
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
