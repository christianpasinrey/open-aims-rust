use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `media` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `model_type` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `model_id` bigint unsigned NOT NULL,
          `uuid` char(36) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `collection_name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `file_name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `mime_type` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `disk` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `conversions_disk` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `size` bigint unsigned NOT NULL,
          `manipulations` json NOT NULL,
          `custom_properties` json NOT NULL,
          `generated_conversions` json NOT NULL,
          `responsive_images` json NOT NULL,
          `order_column` int unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `media_uuid_unique` (`uuid`),
          KEY `media_model_type_model_id_index` (`model_type`,`model_id`),
          KEY `media_order_column_index` (`order_column`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
