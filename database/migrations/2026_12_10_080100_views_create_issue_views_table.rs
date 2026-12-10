use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `issue_views` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `name` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `owner_user_id` bigint unsigned NOT NULL,
          `scope` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'personal',
          `team_id` bigint unsigned DEFAULT NULL,
          `filters` json NOT NULL,
          `grouping` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'status',
          `sorting` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'priority',
          `is_favorite` tinyint(1) NOT NULL DEFAULT '0',
          `sort_order` int unsigned NOT NULL DEFAULT '0',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `issue_views_owner_user_id_foreign` (`owner_user_id`),
          KEY `issue_views_team_id_foreign` (`team_id`),
          KEY `issue_views_workspace_id_owner_user_id_index` (`workspace_id`,`owner_user_id`),
          KEY `issue_views_scope_team_id_index` (`scope`,`team_id`),
          CONSTRAINT `issue_views_owner_user_id_foreign` FOREIGN KEY (`owner_user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
          CONSTRAINT `issue_views_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE,
          CONSTRAINT `issue_views_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
