use laravel::db::Transaction;

/// Each row is also the root of a token family: every access and refresh token issued from the
/// code, and from its refreshes, points back here so that reuse can revoke all of them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `oauth_auth_codes` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `code_hash` char(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `client_id` char(36) COLLATE utf8mb4_unicode_ci NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `redirect_uri` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `scope` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `code_challenge` varchar(128) COLLATE utf8mb4_unicode_ci NOT NULL,
          `expires_at` timestamp NOT NULL,
          `used_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `oauth_auth_codes_code_hash_unique` (`code_hash`),
          KEY `oauth_auth_codes_client_id_foreign` (`client_id`),
          KEY `oauth_auth_codes_user_id_foreign` (`user_id`),
          CONSTRAINT `oauth_auth_codes_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `oauth_clients` (`id`) ON DELETE CASCADE,
          CONSTRAINT `oauth_auth_codes_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
