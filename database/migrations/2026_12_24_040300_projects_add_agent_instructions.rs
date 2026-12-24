use laravel::db::Transaction;

/// What agents read with each task of the project.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `projects`
         ADD COLUMN `agent_instructions` text COLLATE utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
