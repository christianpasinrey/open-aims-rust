use laravel::db::Transaction;

/// `client_id` makes an account a client's contact, confined to the portal. `disabled_at` is an account
/// whose access was taken away; the row stays because the person's comments hang from it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        ALTER TABLE `users`
          ADD COLUMN `client_id` bigint unsigned DEFAULT NULL AFTER `id`,
          ADD COLUMN `disabled_at` timestamp NULL DEFAULT NULL,
          ADD KEY `users_client_id_foreign` (`client_id`),
          ADD CONSTRAINT `users_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `clients` (`id`) ON DELETE RESTRICT
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
