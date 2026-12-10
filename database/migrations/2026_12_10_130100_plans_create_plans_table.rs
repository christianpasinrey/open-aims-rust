use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `plans` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `planable_type` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `planable_id` bigint unsigned NOT NULL,
          `format` enum('md','html') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'md',
          `content` longtext COLLATE utf8mb4_unicode_ci NOT NULL,
          `libs` json DEFAULT NULL,
          `version` int unsigned NOT NULL DEFAULT '1',
          `is_current` tinyint(1) NOT NULL DEFAULT '1',
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `plans_planable_type_planable_id_index` (`planable_type`,`planable_id`),
          KEY `plans_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `plans_planable_current_idx` (`planable_type`,`planable_id`,`is_current`),
          CONSTRAINT `plans_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
