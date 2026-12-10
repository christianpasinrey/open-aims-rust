use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `comments` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `parent_comment_id` bigint unsigned DEFAULT NULL,
          `body` longtext COLLATE utf8mb4_unicode_ci NOT NULL,
          `edited_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          `deleted_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `comments_user_id_foreign` (`user_id`),
          KEY `comments_parent_comment_id_foreign` (`parent_comment_id`),
          KEY `comments_issue_id_created_at_index` (`issue_id`,`created_at`),
          CONSTRAINT `comments_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          CONSTRAINT `comments_parent_comment_id_foreign` FOREIGN KEY (`parent_comment_id`) REFERENCES `comments` (`id`) ON DELETE CASCADE,
          CONSTRAINT `comments_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
