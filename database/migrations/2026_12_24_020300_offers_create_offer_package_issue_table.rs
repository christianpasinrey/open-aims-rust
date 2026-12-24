use laravel::db::Transaction;

/// The issues put in each package.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `offer_package_issue` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `offer_package_id` bigint unsigned NOT NULL,
          `issue_id` bigint unsigned NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `offer_package_issue_offer_package_id_issue_id_unique` (`offer_package_id`,`issue_id`),
          KEY `offer_package_issue_issue_id_foreign` (`issue_id`),
          CONSTRAINT `offer_package_issue_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          CONSTRAINT `offer_package_issue_offer_package_id_foreign` FOREIGN KEY (`offer_package_id`) REFERENCES `offer_packages` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
