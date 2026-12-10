use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `workspaces` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `slug` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `logo_url` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `owner_user_id` bigint unsigned NOT NULL,
          `join_policy` enum('open','request','private') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'request',
          `settings` json DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          `deleted_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `workspaces_slug_unique` (`slug`),
          KEY `workspaces_owner_user_id_index` (`owner_user_id`),
          CONSTRAINT `workspaces_owner_user_id_foreign` FOREIGN KEY (`owner_user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
