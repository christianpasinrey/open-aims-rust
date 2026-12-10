use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `cycles` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `team_id` bigint unsigned NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `number` int unsigned NOT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `starts_at` timestamp NOT NULL,
          `ends_at` timestamp NOT NULL,
          `completed_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `cycles_team_id_number_unique` (`team_id`,`number`),
          KEY `cycles_team_id_starts_at_index` (`team_id`,`starts_at`),
          CONSTRAINT `cycles_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
