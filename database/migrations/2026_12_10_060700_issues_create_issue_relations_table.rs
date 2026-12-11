use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `issue_relations` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `source_issue_id` bigint unsigned NOT NULL,
          `target_issue_id` bigint unsigned NOT NULL,
          `type` enum('blocks','related','duplicate') COLLATE utf8mb4_unicode_ci NOT NULL,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `issue_relations_unique` (`source_issue_id`,`target_issue_id`,`type`),
          KEY `issue_relations_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `issue_relations_target_issue_id_type_index` (`target_issue_id`,`type`),
          CONSTRAINT `issue_relations_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issue_relations_source_issue_id_foreign` FOREIGN KEY (`source_issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          CONSTRAINT `issue_relations_target_issue_id_foreign` FOREIGN KEY (`target_issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
