use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_linked_pull_requests` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `installation_id` bigint unsigned NOT NULL,
          `pr_number` int unsigned NOT NULL,
          `pr_node_id` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `pr_title` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `pr_state` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'open',
          `pr_url` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `branch_name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `author_login` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `opened_at` timestamp NULL DEFAULT NULL,
          `closed_at` timestamp NULL DEFAULT NULL,
          `merged_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `gh_links_install_node_unique` (`installation_id`,`pr_node_id`),
          KEY `github_linked_pull_requests_issue_id_index` (`issue_id`),
          KEY `github_linked_pull_requests_installation_id_pr_number_index` (`installation_id`,`pr_number`),
          CONSTRAINT `github_linked_pull_requests_installation_id_foreign` FOREIGN KEY (`installation_id`) REFERENCES `github_installations` (`id`) ON DELETE CASCADE,
          CONSTRAINT `github_linked_pull_requests_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
