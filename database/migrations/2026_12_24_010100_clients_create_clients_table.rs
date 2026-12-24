use laravel::db::Transaction;

/// The clients of a workspace: a person or a company, a lead until they buy.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `clients` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `type` enum('persona','empresa') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'persona',
          `status` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'cliente',
          `first_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `last_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `company_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `contact_name` varchar(200) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `tax_id` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `email` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `phone` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `notes` text COLLATE utf8mb4_unicode_ci,
          `archived_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `clients_workspace_id_email_unique` (`workspace_id`,`email`),
          CONSTRAINT `clients_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
