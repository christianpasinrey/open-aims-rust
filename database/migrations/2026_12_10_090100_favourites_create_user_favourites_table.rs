use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `user_favourites` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `user_id` bigint unsigned NOT NULL,
          `workspace_id` bigint unsigned NOT NULL,
          `kind` varchar(32) COLLATE utf8mb4_unicode_ci NOT NULL,
          `target_type` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `target_id` bigint unsigned DEFAULT NULL,
          `label` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `icon` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `color` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `href` varchar(500) COLLATE utf8mb4_unicode_ci NOT NULL,
          `sort_order` int unsigned NOT NULL DEFAULT '0',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `uf_target_unique` (`user_id`,`workspace_id`,`kind`,`target_type`,`target_id`),
          KEY `user_favourites_workspace_id_foreign` (`workspace_id`),
          KEY `uf_browse_idx` (`user_id`,`workspace_id`,`sort_order`),
          CONSTRAINT `user_favourites_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
          CONSTRAINT `user_favourites_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
