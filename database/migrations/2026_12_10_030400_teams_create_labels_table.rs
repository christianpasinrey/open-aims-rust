use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `labels` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `team_id` bigint unsigned NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `color` varchar(9) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '#64748b',
          `description` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `labels_team_id_name_unique` (`team_id`,`name`),
          CONSTRAINT `labels_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
