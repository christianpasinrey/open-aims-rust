use laravel::db::Transaction;

/// Invitations to a client's portal. The token travels only in the mail: here is its sha256.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE IF NOT EXISTS `client_invitations` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `client_id` bigint unsigned NOT NULL,
          `email` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `token_hash` varchar(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `invited_by_user_id` bigint unsigned DEFAULT NULL,
          `expires_at` timestamp NOT NULL,
          `accepted_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `client_invitations_token_hash_unique` (`token_hash`),
          KEY `client_invitations_client_id_foreign` (`client_id`),
          KEY `client_invitations_invited_by_user_id_foreign` (`invited_by_user_id`),
          CONSTRAINT `client_invitations_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `clients` (`id`) ON DELETE CASCADE,
          CONSTRAINT `client_invitations_invited_by_user_id_foreign` FOREIGN KEY (`invited_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
