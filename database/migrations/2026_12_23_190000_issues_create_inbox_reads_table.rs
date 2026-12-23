use laravel::db::Transaction;

/// What each user has read of their inbox: one row per issue opened from it, and one with no issue
/// for "mark everything as read". MySQL lets the unique key repeat rows with a NULL issue, so readers
/// take the latest `read_at`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `inbox_reads` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `user_id` bigint unsigned NOT NULL,
          `workspace_id` bigint unsigned NOT NULL,
          `issue_id` bigint unsigned DEFAULT NULL,
          `read_at` timestamp NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `inbox_reads_user_id_workspace_id_issue_id_unique` (`user_id`,`workspace_id`,`issue_id`),
          KEY `inbox_reads_workspace_id_foreign` (`workspace_id`),
          KEY `inbox_reads_issue_id_foreign` (`issue_id`),
          CONSTRAINT `inbox_reads_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
          CONSTRAINT `inbox_reads_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE,
          CONSTRAINT `inbox_reads_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
