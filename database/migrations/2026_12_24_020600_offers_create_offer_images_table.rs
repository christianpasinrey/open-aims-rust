use laravel::db::Transaction;

/// The images uploaded for the presentation of an offer.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `offer_images` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `offer_id` bigint unsigned NOT NULL,
          `path` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `mime` varchar(32) COLLATE utf8mb4_unicode_ci NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `size` int unsigned NOT NULL,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `offer_images_offer_id_foreign` (`offer_id`),
          KEY `offer_images_created_by_user_id_foreign` (`created_by_user_id`),
          CONSTRAINT `offer_images_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `offer_images_offer_id_foreign` FOREIGN KEY (`offer_id`) REFERENCES `offers` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
