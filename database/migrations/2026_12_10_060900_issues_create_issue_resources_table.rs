use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `issue_resources` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `type` enum('file','link') COLLATE utf8mb4_unicode_ci NOT NULL,
          `is_plan` tinyint(1) NOT NULL DEFAULT '0',
          `name` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `url` varchar(1024) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `issue_resources_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `issue_resources_issue_id_created_at_index` (`issue_id`,`created_at`),
          KEY `issue_resources_issue_id_is_plan_index` (`issue_id`,`is_plan`),
          CONSTRAINT `issue_resources_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issue_resources_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
