use laravel::db::Transaction;

/// What each package needs accepted and finished first.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `offer_package_dependencies` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `offer_package_id` bigint unsigned NOT NULL,
          `depends_on_package_id` bigint unsigned NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `offer_package_deps_unique` (`offer_package_id`,`depends_on_package_id`),
          KEY `offer_package_deps_depends_on_foreign` (`depends_on_package_id`),
          CONSTRAINT `offer_package_deps_depends_on_foreign` FOREIGN KEY (`depends_on_package_id`) REFERENCES `offer_packages` (`id`) ON DELETE CASCADE,
          CONSTRAINT `offer_package_deps_package_foreign` FOREIGN KEY (`offer_package_id`) REFERENCES `offer_packages` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
