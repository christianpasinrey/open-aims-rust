use laravel::db::Transaction;

/// The presentation of an offer, one row per version.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `offer_decks` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `offer_id` bigint unsigned NOT NULL,
          `version` int unsigned NOT NULL,
          `title` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `slides` longtext COLLATE utf8mb4_unicode_ci NOT NULL,
          `css` mediumtext COLLATE utf8mb4_unicode_ci,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `shared_at` timestamp NULL DEFAULT NULL,
          `shared_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `offer_decks_offer_id_version_unique` (`offer_id`,`version`),
          KEY `offer_decks_created_by_user_id_foreign` (`created_by_user_id`),
          KEY `offer_decks_shared_by_user_id_foreign` (`shared_by_user_id`),
          CONSTRAINT `offer_decks_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `offer_decks_offer_id_foreign` FOREIGN KEY (`offer_id`) REFERENCES `offers` (`id`) ON DELETE CASCADE,
          CONSTRAINT `offer_decks_shared_by_user_id_foreign` FOREIGN KEY (`shared_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
