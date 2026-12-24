use laravel::db::Transaction;

/// The acceptance criteria of an issue, one per row, so a delivery can answer each.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS `issue_criteria` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `position` smallint unsigned NOT NULL DEFAULT '0',
          `text` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `issue_criteria_issue_id_position_index` (`issue_id`, `position`),
          CONSTRAINT `issue_criteria_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
