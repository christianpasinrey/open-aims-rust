use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_repos` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `installation_id` bigint unsigned NOT NULL,
          `github_id` bigint unsigned NOT NULL,
          `node_id` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `full_name` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `default_branch` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'main',
          `language` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `private` tinyint(1) NOT NULL DEFAULT '1',
          `archived` tinyint(1) NOT NULL DEFAULT '0',
          `html_url` varchar(300) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `last_pushed_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `github_repos_github_id_unique` (`github_id`),
          KEY `github_repos_installation_id_full_name_index` (`installation_id`,`full_name`),
          KEY `github_repos_full_name_index` (`full_name`),
          CONSTRAINT `github_repos_installation_id_foreign` FOREIGN KEY (`installation_id`) REFERENCES `github_installations` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
