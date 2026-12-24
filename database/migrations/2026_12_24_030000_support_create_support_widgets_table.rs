use laravel::db::Transaction;

/// The support form a client embeds in their own app, one per project.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `support_widgets` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `project_id` bigint unsigned NOT NULL,
          `team_id` bigint unsigned NOT NULL,
          `public_key` varchar(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `secret` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `secret_revealed` tinyint(1) NOT NULL DEFAULT '0',
          `allowed_origins` json NOT NULL,
          `enabled` tinyint(1) NOT NULL DEFAULT '1',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `support_widgets_project_id_unique` (`project_id`),
          UNIQUE KEY `support_widgets_public_key_unique` (`public_key`),
          KEY `support_widgets_workspace_id_foreign` (`workspace_id`),
          KEY `support_widgets_team_id_foreign` (`team_id`),
          CONSTRAINT `support_widgets_project_id_foreign` FOREIGN KEY (`project_id`) REFERENCES `projects` (`id`) ON DELETE CASCADE,
          CONSTRAINT `support_widgets_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE,
          CONSTRAINT `support_widgets_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
