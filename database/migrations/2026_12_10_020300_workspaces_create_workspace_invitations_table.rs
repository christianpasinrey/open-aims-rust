use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `workspace_invitations` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `email` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `role` enum('admin','member','guest') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'member',
          `token` varchar(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `invited_by_user_id` bigint unsigned NOT NULL,
          `expires_at` timestamp NOT NULL,
          `accepted_at` timestamp NULL DEFAULT NULL,
          `declined_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `workspace_invitations_token_unique` (`token`),
          KEY `workspace_invitations_invited_by_user_id_foreign` (`invited_by_user_id`),
          KEY `workspace_invitations_workspace_id_email_index` (`workspace_id`,`email`),
          CONSTRAINT `workspace_invitations_invited_by_user_id_foreign` FOREIGN KEY (`invited_by_user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
          CONSTRAINT `workspace_invitations_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
