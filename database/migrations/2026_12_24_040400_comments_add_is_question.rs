use laravel::db::Transaction;

/// A question of an agent: it waits until a person of the team answers.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `comments`
         ADD COLUMN `is_question` tinyint(1) NOT NULL DEFAULT '0'",
    )
    .statement()
    .await?;

    Ok(())
}
