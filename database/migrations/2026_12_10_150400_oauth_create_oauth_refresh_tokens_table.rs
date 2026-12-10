use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `oauth_refresh_tokens` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `token_hash` char(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `auth_code_id` bigint unsigned NOT NULL,
          `access_token_id` bigint unsigned NOT NULL,
          `client_id` char(36) COLLATE utf8mb4_unicode_ci NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `scope` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `expires_at` timestamp NOT NULL,
          `revoked_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `oauth_refresh_tokens_token_hash_unique` (`token_hash`),
          KEY `oauth_refresh_tokens_auth_code_id_foreign` (`auth_code_id`),
          KEY `oauth_refresh_tokens_access_token_id_foreign` (`access_token_id`),
          KEY `oauth_refresh_tokens_client_id_foreign` (`client_id`),
          KEY `oauth_refresh_tokens_user_id_foreign` (`user_id`),
          CONSTRAINT `oauth_refresh_tokens_auth_code_id_foreign` FOREIGN KEY (`auth_code_id`) REFERENCES `oauth_auth_codes` (`id`) ON DELETE CASCADE,
          CONSTRAINT `oauth_refresh_tokens_access_token_id_foreign` FOREIGN KEY (`access_token_id`) REFERENCES `oauth_access_tokens` (`id`) ON DELETE CASCADE,
          CONSTRAINT `oauth_refresh_tokens_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `oauth_clients` (`id`) ON DELETE CASCADE,
          CONSTRAINT `oauth_refresh_tokens_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
