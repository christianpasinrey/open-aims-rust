use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `telegram_batches` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `chat_id` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `first_event_at` timestamp NOT NULL,
          `flush_at` timestamp NOT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `telegram_batches_workspace_id_unique` (`workspace_id`),
          KEY `telegram_batches_flush_at_index` (`flush_at`),
          CONSTRAINT `telegram_batches_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
