use laravel::db::Transaction;

/// The teams that work for a client.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `client_team` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `client_id` bigint unsigned NOT NULL,
          `team_id` bigint unsigned NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `client_team_client_id_team_id_unique` (`client_id`,`team_id`),
          KEY `client_team_team_id_foreign` (`team_id`),
          CONSTRAINT `client_team_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `clients` (`id`) ON DELETE CASCADE,
          CONSTRAINT `client_team_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
