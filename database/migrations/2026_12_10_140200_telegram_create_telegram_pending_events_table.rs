use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `telegram_pending_events` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `telegram_batch_id` bigint unsigned NOT NULL,
          `html` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `mention` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NOT NULL DEFAULT CURRENT_TIMESTAMP,
          PRIMARY KEY (`id`),
          KEY `telegram_pending_events_telegram_batch_id_id_index` (`telegram_batch_id`,`id`),
          CONSTRAINT `telegram_pending_events_telegram_batch_id_foreign` FOREIGN KEY (`telegram_batch_id`) REFERENCES `telegram_batches` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
