use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_links` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `source_type` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `source_id` bigint unsigned NOT NULL,
          `linkable_type` varchar(80) COLLATE utf8mb4_unicode_ci NOT NULL,
          `linkable_id` bigint unsigned NOT NULL,
          `linked_by_user_id` bigint unsigned DEFAULT NULL,
          `auto` tinyint(1) NOT NULL DEFAULT '1',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `github_links_source_linkable_unique` (`source_type`,`source_id`,`linkable_type`,`linkable_id`),
          KEY `github_links_linked_by_user_id_foreign` (`linked_by_user_id`),
          KEY `github_links_linkable_idx` (`linkable_type`,`linkable_id`),
          KEY `github_links_source_idx` (`source_type`,`source_id`),
          CONSTRAINT `github_links_linked_by_user_id_foreign` FOREIGN KEY (`linked_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
