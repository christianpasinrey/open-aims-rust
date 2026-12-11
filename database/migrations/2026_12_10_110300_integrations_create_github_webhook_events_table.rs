use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_webhook_events` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `delivery_id` varchar(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `installation_id` bigint unsigned DEFAULT NULL,
          `installation_external_id` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `event_type` varchar(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `action` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `repository_full_name` varchar(200) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `sender_login` varchar(100) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `signature_ok` tinyint(1) NOT NULL DEFAULT '1',
          `payload` json NOT NULL,
          `processed_at` timestamp NULL DEFAULT NULL,
          `processing_error` varchar(500) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `received_at` timestamp NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `github_webhook_events_delivery_id_unique` (`delivery_id`),
          KEY `github_webhook_events_installation_id_foreign` (`installation_id`),
          KEY `github_webhook_events_event_type_received_at_index` (`event_type`,`received_at`),
          KEY `github_webhook_events_repository_full_name_received_at_index` (`repository_full_name`,`received_at`),
          KEY `github_webhook_events_received_at_index` (`received_at`),
          CONSTRAINT `github_webhook_events_installation_id_foreign` FOREIGN KEY (`installation_id`) REFERENCES `github_installations` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
