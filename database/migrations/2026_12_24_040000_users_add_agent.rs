use laravel::db::Transaction;

/// An agent is an account no person signs in with; `last_seen_at` is its last call over MCP.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `users`
         ADD COLUMN `is_agent` tinyint(1) NOT NULL DEFAULT '0',
         ADD COLUMN `last_seen_at` timestamp NULL DEFAULT NULL",
    )
    .statement()
    .await?;

    Ok(())
}
