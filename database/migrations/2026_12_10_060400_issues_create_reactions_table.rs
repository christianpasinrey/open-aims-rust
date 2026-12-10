use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `reactions` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `comment_id` bigint unsigned NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `emoji` varchar(32) COLLATE utf8mb4_unicode_ci NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `reactions_comment_id_user_id_emoji_unique` (`comment_id`,`user_id`,`emoji`),
          KEY `reactions_user_id_foreign` (`user_id`),
          CONSTRAINT `reactions_comment_id_foreign` FOREIGN KEY (`comment_id`) REFERENCES `comments` (`id`) ON DELETE CASCADE,
          CONSTRAINT `reactions_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
