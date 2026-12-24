use laravel::db::Transaction;

/// What the client reads of an issue; its description stays internal.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        ALTER TABLE `issues`
          ADD COLUMN `client_summary` text COLLATE utf8mb4_unicode_ci AFTER `description`
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
