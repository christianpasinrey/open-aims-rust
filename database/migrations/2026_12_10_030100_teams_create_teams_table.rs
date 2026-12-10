use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `teams` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `key` varchar(8) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `icon` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `color` varchar(9) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '#6366f1',
          `issue_counter` bigint unsigned NOT NULL DEFAULT '0',
          `private` tinyint(1) NOT NULL DEFAULT '0',
          `github_repo_full_name` varchar(200) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          `deleted_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `teams_workspace_id_key_unique` (`workspace_id`,`key`),
          KEY `teams_workspace_id_name_index` (`workspace_id`,`name`),
          CONSTRAINT `teams_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
