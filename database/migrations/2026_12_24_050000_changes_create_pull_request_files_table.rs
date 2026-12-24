use laravel::db::Transaction;

/// The files each pull request touches, as GitHub lists them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS `pull_request_files` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `pull_request_id` bigint unsigned NOT NULL,
          `path` varchar(1024) COLLATE utf8mb4_unicode_ci NOT NULL,
          `path_hash` char(40) COLLATE utf8mb4_unicode_ci NOT NULL,
          `previous_path` varchar(1024) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `module` varchar(191) COLLATE utf8mb4_unicode_ci NOT NULL,
          `status` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `additions` int unsigned NOT NULL DEFAULT '0',
          `deletions` int unsigned NOT NULL DEFAULT '0',
          `is_test` tinyint(1) NOT NULL DEFAULT '0',
          `is_noise` tinyint(1) NOT NULL DEFAULT '0',
          PRIMARY KEY (`id`),
          KEY `pull_request_files_path_hash_index` (`path_hash`),
          KEY `pull_request_files_pull_request_id_module_index` (`pull_request_id`, `module`),
          CONSTRAINT `pull_request_files_pull_request_id_foreign` FOREIGN KEY (`pull_request_id`) REFERENCES `github_pull_requests` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
