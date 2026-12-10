use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_pull_requests` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `repo_id` bigint unsigned NOT NULL,
          `github_id` bigint unsigned NOT NULL,
          `node_id` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `number` int unsigned NOT NULL,
          `title` varchar(500) COLLATE utf8mb4_unicode_ci NOT NULL,
          `body` mediumtext COLLATE utf8mb4_unicode_ci,
          `state` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'open',
          `merged` tinyint(1) NOT NULL DEFAULT '0',
          `draft` tinyint(1) NOT NULL DEFAULT '0',
          `author_login` varchar(100) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `author_id` bigint unsigned DEFAULT NULL,
          `head_branch_name` varchar(300) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `head_branch_id` bigint unsigned DEFAULT NULL,
          `head_sha` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `base_ref` varchar(300) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `merge_commit_sha` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `additions` int unsigned NOT NULL DEFAULT '0',
          `deletions` int unsigned NOT NULL DEFAULT '0',
          `changed_files` int unsigned NOT NULL DEFAULT '0',
          `commits_count` int unsigned NOT NULL DEFAULT '0',
          `html_url` varchar(300) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `opened_at` timestamp NULL DEFAULT NULL,
          `closed_at` timestamp NULL DEFAULT NULL,
          `merged_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `github_pull_requests_repo_id_number_unique` (`repo_id`,`number`),
          UNIQUE KEY `github_pull_requests_github_id_unique` (`github_id`),
          KEY `github_pull_requests_head_branch_id_foreign` (`head_branch_id`),
          KEY `github_pull_requests_repo_id_state_index` (`repo_id`,`state`),
          KEY `github_pull_requests_repo_id_merged_index` (`repo_id`,`merged`),
          KEY `github_pull_requests_opened_at_index` (`opened_at`),
          CONSTRAINT `github_pull_requests_head_branch_id_foreign` FOREIGN KEY (`head_branch_id`) REFERENCES `github_branches` (`id`) ON DELETE SET NULL,
          CONSTRAINT `github_pull_requests_repo_id_foreign` FOREIGN KEY (`repo_id`) REFERENCES `github_repos` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
