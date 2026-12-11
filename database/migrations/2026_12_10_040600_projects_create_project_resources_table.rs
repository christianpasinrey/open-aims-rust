use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `project_resources` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `project_id` bigint unsigned NOT NULL,
          `type` enum('file','link') COLLATE utf8mb4_unicode_ci NOT NULL,
          `is_plan` tinyint(1) NOT NULL DEFAULT '0',
          `name` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `url` varchar(1024) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `project_resources_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `project_resources_project_id_created_at_index` (`project_id`,`created_at`),
          KEY `project_resources_project_id_is_plan_index` (`project_id`,`is_plan`),
          CONSTRAINT `project_resources_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `project_resources_project_id_foreign` FOREIGN KEY (`project_id`) REFERENCES `projects` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
