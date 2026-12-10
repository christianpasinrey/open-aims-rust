use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `projects` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `slug` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `state` enum('backlog','planned','started','paused','completed','canceled') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'backlog',
          `priority` tinyint unsigned NOT NULL DEFAULT '0',
          `lead_user_id` bigint unsigned DEFAULT NULL,
          `creator_user_id` bigint unsigned DEFAULT NULL,
          `start_date` date DEFAULT NULL,
          `target_date` date DEFAULT NULL,
          `color` varchar(9) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '#6366f1',
          `icon` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `sort_order` int unsigned NOT NULL DEFAULT '0',
          `completed_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          `deleted_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `projects_workspace_id_slug_unique` (`workspace_id`,`slug`),
          KEY `projects_lead_user_id_foreign` (`lead_user_id`),
          KEY `projects_workspace_id_state_index` (`workspace_id`,`state`),
          KEY `projects_creator_user_id_foreign` (`creator_user_id`),
          CONSTRAINT `projects_creator_user_id_foreign` FOREIGN KEY (`creator_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `projects_lead_user_id_foreign` FOREIGN KEY (`lead_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `projects_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
