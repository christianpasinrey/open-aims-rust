use laravel::db::Transaction;

/// What an agent needs a person to decide on an issue.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS `issue_questions` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `position` smallint unsigned NOT NULL DEFAULT '0',
          `body` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `options` json DEFAULT NULL,
          `asked_by_user_id` bigint unsigned DEFAULT NULL,
          `answer` text COLLATE utf8mb4_unicode_ci,
          `answered_by_user_id` bigint unsigned DEFAULT NULL,
          `answered_at` timestamp NULL DEFAULT NULL,
          `reported_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `issue_questions_issue_id_answered_at_index` (`issue_id`, `answered_at`),
          KEY `issue_questions_answered_by_user_id_foreign` (`answered_by_user_id`),
          CONSTRAINT `issue_questions_answered_by_user_id_foreign` FOREIGN KEY (`answered_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          KEY `issue_questions_asked_by_user_id_foreign` (`asked_by_user_id`),
          CONSTRAINT `issue_questions_asked_by_user_id_foreign` FOREIGN KEY (`asked_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issue_questions_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
