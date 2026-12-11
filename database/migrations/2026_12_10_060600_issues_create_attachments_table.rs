use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `attachments` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `comment_id` bigint unsigned DEFAULT NULL,
          `filename` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `disk` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'local',
          `path` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `size_bytes` bigint unsigned NOT NULL,
          `mime_type` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `uploaded_by_user_id` bigint unsigned NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `attachments_comment_id_foreign` (`comment_id`),
          KEY `attachments_uploaded_by_user_id_foreign` (`uploaded_by_user_id`),
          KEY `attachments_issue_id_index` (`issue_id`),
          CONSTRAINT `attachments_comment_id_foreign` FOREIGN KEY (`comment_id`) REFERENCES `comments` (`id`) ON DELETE SET NULL,
          CONSTRAINT `attachments_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          CONSTRAINT `attachments_uploaded_by_user_id_foreign` FOREIGN KEY (`uploaded_by_user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
