use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `team_members` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `team_id` bigint unsigned NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `role` enum('lead','member') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'member',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `team_members_team_id_user_id_unique` (`team_id`,`user_id`),
          KEY `team_members_user_id_foreign` (`user_id`),
          CONSTRAINT `team_members_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE,
          CONSTRAINT `team_members_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
