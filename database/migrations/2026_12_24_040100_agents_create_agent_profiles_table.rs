use laravel::db::Transaction;

/// What an agent does, and where it is told that there is work for it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS `agent_profiles` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `user_id` bigint unsigned NOT NULL,
          `workspace_id` bigint unsigned NOT NULL,
          `description` varchar(500) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `webhook_url` varchar(500) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `webhook_secret` text COLLATE utf8mb4_unicode_ci,
          `created_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `agent_profiles_user_id_unique` (`user_id`),
          KEY `agent_profiles_created_by_user_id_foreign` (`created_by_user_id`),
          CONSTRAINT `agent_profiles_created_by_user_id_foreign` FOREIGN KEY (`created_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `agent_profiles_user_id_foreign` FOREIGN KEY (`user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
          KEY `agent_profiles_workspace_id_foreign` (`workspace_id`),
          CONSTRAINT `agent_profiles_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
