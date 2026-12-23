use laravel::db::Transaction;

/// The sprint cadence of a team: how many weeks a sprint lasts and the ISO weekday it starts on
/// (1 = Monday). One statement, so a run that fails leaves no half of it behind.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `teams`
         ADD COLUMN `sprint_length_weeks` tinyint unsigned NOT NULL DEFAULT 2,
         ADD COLUMN `sprint_start_weekday` tinyint unsigned NOT NULL DEFAULT 1",
    )
    .statement()
    .await?;

    Ok(())
}
