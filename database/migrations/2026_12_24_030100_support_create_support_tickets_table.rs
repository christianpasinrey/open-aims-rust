use laravel::db::Transaction;

/// Who sent an issue through the support form, and from where.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `support_tickets` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `support_widget_id` bigint unsigned DEFAULT NULL,
          `kind` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `reporter_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `reporter_email` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `reporter_external_id` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `verified` tinyint(1) NOT NULL DEFAULT '0',
          `page_url` varchar(2048) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `user_agent` varchar(512) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `app_version` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `viewport` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `support_tickets_issue_id_unique` (`issue_id`),
          KEY `support_tickets_support_widget_id_foreign` (`support_widget_id`),
          CONSTRAINT `support_tickets_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE,
          CONSTRAINT `support_tickets_support_widget_id_foreign` FOREIGN KEY (`support_widget_id`) REFERENCES `support_widgets` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
