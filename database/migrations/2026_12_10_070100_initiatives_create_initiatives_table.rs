use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `initiatives` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `slug` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `color` varchar(9) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '#6366f1',
          `icon` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `state` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'planned',
          `owner_user_id` bigint unsigned DEFAULT NULL,
          `parent_initiative_id` bigint unsigned DEFAULT NULL,
          `start_date` date DEFAULT NULL,
          `target_date` date DEFAULT NULL,
          `completed_at` timestamp NULL DEFAULT NULL,
          `sort_order` int unsigned NOT NULL DEFAULT '0',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `initiatives_workspace_id_slug_unique` (`workspace_id`,`slug`),
          KEY `initiatives_owner_user_id_foreign` (`owner_user_id`),
          KEY `initiatives_workspace_id_state_index` (`workspace_id`,`state`),
          KEY `initiatives_parent_initiative_id_index` (`parent_initiative_id`),
          CONSTRAINT `initiatives_owner_user_id_foreign` FOREIGN KEY (`owner_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `initiatives_parent_initiative_id_foreign` FOREIGN KEY (`parent_initiative_id`) REFERENCES `initiatives` (`id`) ON DELETE SET NULL,
          CONSTRAINT `initiatives_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
