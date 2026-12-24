use laravel::db::Transaction;

/// The packages of an offer.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `offer_packages` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `offer_id` bigint unsigned NOT NULL,
          `title` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `price_cents` bigint unsigned NOT NULL,
          `lead_time_days` smallint unsigned DEFAULT NULL,
          `position` int unsigned NOT NULL DEFAULT '0',
          `dev_priority` int unsigned DEFAULT NULL,
          `status` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'pending',
          `decided_at` timestamp NULL DEFAULT NULL,
          `decided_by_user_id` bigint unsigned DEFAULT NULL,
          `snapshot` json DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `offer_packages_offer_id_foreign` (`offer_id`),
          KEY `offer_packages_decided_by_user_id_foreign` (`decided_by_user_id`),
          CONSTRAINT `offer_packages_decided_by_user_id_foreign` FOREIGN KEY (`decided_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `offer_packages_offer_id_foreign` FOREIGN KEY (`offer_id`) REFERENCES `offers` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
