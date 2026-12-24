use laravel::db::Transaction;

/// What every agent of the workspace reads with each task.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `workspaces`
         ADD COLUMN `agent_instructions` text COLLATE utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
