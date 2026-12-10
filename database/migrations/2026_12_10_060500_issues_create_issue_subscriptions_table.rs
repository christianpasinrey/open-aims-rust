use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `issue_subscriptions` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `issue_subscriptions_issue_id_user_id_unique` (`issue_id`,`user_id`),
          KEY `issue_subscriptions_user_id_foreign` (`user_id`),
          CONSTRAINT `issue_subscriptions_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          CONSTRAINT `issue_subscriptions_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
