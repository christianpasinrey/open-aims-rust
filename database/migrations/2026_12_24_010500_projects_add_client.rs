use laravel::db::Transaction;

/// The client a project is for, who sees it in their portal.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        ALTER TABLE `projects`
          ADD COLUMN `client_id` bigint unsigned DEFAULT NULL AFTER `workspace_id`,
          ADD KEY `projects_client_id_foreign` (`client_id`),
          ADD CONSTRAINT `projects_client_id_foreign` FOREIGN KEY (`client_id`) REFERENCES `clients` (`id`) ON DELETE SET NULL
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
