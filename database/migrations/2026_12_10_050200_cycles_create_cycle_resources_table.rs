use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `cycle_resources` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `cycle_id` bigint unsigned NOT NULL,
          `type` enum('file','link') COLLATE utf8mb4_unicode_ci NOT NULL,
          `name` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `url` varchar(1024) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `cycle_resources_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `cycle_resources_cycle_id_created_at_index` (`cycle_id`,`created_at`),
          CONSTRAINT `cycle_resources_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `cycle_resources_cycle_id_foreign` FOREIGN KEY (`cycle_id`) REFERENCES `cycles` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
