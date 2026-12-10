use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `issue_activities` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `actor_user_id` bigint unsigned DEFAULT NULL,
          `kind` varchar(32) COLLATE utf8mb4_unicode_ci NOT NULL,
          `payload` json DEFAULT NULL,
          `occurred_at` timestamp NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `issue_activities_actor_user_id_foreign` (`actor_user_id`),
          KEY `issue_activities_issue_id_occurred_at_index` (`issue_id`,`occurred_at`),
          KEY `issue_activities_occurred_at_index` (`occurred_at`),
          CONSTRAINT `issue_activities_actor_user_id_foreign` FOREIGN KEY (`actor_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issue_activities_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
