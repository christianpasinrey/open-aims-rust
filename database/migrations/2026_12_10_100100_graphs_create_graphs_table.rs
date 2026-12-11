use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `graphs` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `owner_type` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `owner_id` bigint unsigned NOT NULL,
          `title` varchar(200) COLLATE utf8mb4_unicode_ci NOT NULL,
          `summary` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `stage` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `repo` varchar(100) COLLATE utf8mb4_unicode_ci NOT NULL,
          `ref` varchar(191) COLLATE utf8mb4_unicode_ci NOT NULL,
          `version` int unsigned NOT NULL DEFAULT '1',
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `graphs_owner_type_owner_id_title_unique` (`owner_type`,`owner_id`,`title`),
          KEY `graphs_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `graphs_workspace_id_stage_index` (`workspace_id`,`stage`),
          CONSTRAINT `graphs_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `graphs_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
