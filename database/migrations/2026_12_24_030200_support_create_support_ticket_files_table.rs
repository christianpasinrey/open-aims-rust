use laravel::db::Transaction;

/// The screenshots of a support ticket.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `support_ticket_files` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `support_ticket_id` bigint unsigned NOT NULL,
          `disk` varchar(32) COLLATE utf8mb4_unicode_ci NOT NULL,
          `path` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `original_name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `mime` varchar(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `size` int unsigned NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `support_ticket_files_support_ticket_id_foreign` (`support_ticket_id`),
          CONSTRAINT `support_ticket_files_support_ticket_id_foreign` FOREIGN KEY (`support_ticket_id`) REFERENCES `support_tickets` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
