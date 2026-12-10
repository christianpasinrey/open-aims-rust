use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_installations` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `installation_id` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `account_login` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `account_type` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'Organization',
          `repository_selection` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'all',
          `suspended_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `github_installations_installation_id_unique` (`installation_id`),
          KEY `github_installations_workspace_id_index` (`workspace_id`),
          CONSTRAINT `github_installations_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
