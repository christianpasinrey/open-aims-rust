use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `initiative_members` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `initiative_id` bigint unsigned NOT NULL,
          `user_id` bigint unsigned NOT NULL,
          `role` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'member',
          `joined_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `initiative_members_initiative_id_user_id_unique` (`initiative_id`,`user_id`),
          KEY `initiative_members_user_id_foreign` (`user_id`),
          CONSTRAINT `initiative_members_initiative_id_foreign` FOREIGN KEY (`initiative_id`) REFERENCES `initiatives` (`id`) ON DELETE CASCADE,
          CONSTRAINT `initiative_members_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
