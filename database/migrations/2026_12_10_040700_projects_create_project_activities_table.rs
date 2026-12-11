use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `project_activities` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `project_id` bigint unsigned NOT NULL,
          `actor_user_id` bigint unsigned DEFAULT NULL,
          `kind` varchar(48) COLLATE utf8mb4_unicode_ci NOT NULL,
          `payload` json DEFAULT NULL,
          `occurred_at` timestamp NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `project_activities_actor_user_id_foreign` (`actor_user_id`),
          KEY `project_activities_project_id_occurred_at_index` (`project_id`,`occurred_at`),
          KEY `project_activities_occurred_at_index` (`occurred_at`),
          CONSTRAINT `project_activities_actor_user_id_foreign` FOREIGN KEY (`actor_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `project_activities_project_id_foreign` FOREIGN KEY (`project_id`) REFERENCES `projects` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
