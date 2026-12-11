use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `users` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `email` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `telegram_username` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `email_verified_at` timestamp NULL DEFAULT NULL,
          `github_id` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `github_login` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `github_avatar_url` varchar(500) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `password` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `two_factor_secret` text COLLATE utf8mb4_unicode_ci,
          `two_factor_recovery_codes` text COLLATE utf8mb4_unicode_ci,
          `two_factor_confirmed_at` timestamp NULL DEFAULT NULL,
          `remember_token` varchar(100) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `users_email_unique` (`email`),
          KEY `users_github_id_index` (`github_id`)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
