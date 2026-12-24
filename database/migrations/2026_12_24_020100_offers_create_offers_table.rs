use laravel::db::Transaction;

/// Offers to a client, made of packages they accept or reject one by one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `offers` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `client_id` bigint unsigned NOT NULL,
          `project_id` bigint unsigned DEFAULT NULL,
          `number` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `title` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `intro` text COLLATE utf8mb4_unicode_ci,
          `status` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'draft',
          `vat_rate` tinyint unsigned NOT NULL DEFAULT '21',
          `valid_until` date DEFAULT NULL,
          `sent_at` timestamp NULL DEFAULT NULL,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `offers_workspace_id_number_unique` (`workspace_id`,`number`),
          KEY `offers_client_id_foreign` (`client_id`),
          KEY `offers_project_id_foreign` (`project_id`),
          KEY `offers_created_by_user_id_foreign` (`created_by_user_id`),
          CONSTRAINT `offers_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `clients` (`id`) ON DELETE CASCADE,
          CONSTRAINT `offers_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `offers_project_id_foreign` FOREIGN KEY (`project_id`) REFERENCES `projects` (`id`) ON DELETE SET NULL,
          CONSTRAINT `offers_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
