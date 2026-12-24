use laravel::db::Transaction;

/// Work handed in on an issue, which a person approves or returns.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS `deliveries` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `submitted_by_user_id` bigint unsigned DEFAULT NULL,
          `summary` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `preview_url` varchar(1024) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `evidence` json DEFAULT NULL,
          `status` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'submitted',
          `decided_by_user_id` bigint unsigned DEFAULT NULL,
          `decided_at` timestamp NULL DEFAULT NULL,
          `feedback` text COLLATE utf8mb4_unicode_ci,
          `shared_with_client` tinyint(1) NOT NULL DEFAULT '0',
          `client_verdict` varchar(16) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `client_note` text COLLATE utf8mb4_unicode_ci,
          `client_verdict_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `deliveries_issue_id_status_index` (`issue_id`, `status`),
          KEY `deliveries_decided_by_user_id_foreign` (`decided_by_user_id`),
          CONSTRAINT `deliveries_decided_by_user_id_foreign` FOREIGN KEY (`decided_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `deliveries_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          KEY `deliveries_submitted_by_user_id_foreign` (`submitted_by_user_id`),
          CONSTRAINT `deliveries_submitted_by_user_id_foreign` FOREIGN KEY (`submitted_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
