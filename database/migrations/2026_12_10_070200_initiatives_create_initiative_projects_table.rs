use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `initiative_projects` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `initiative_id` bigint unsigned NOT NULL,
          `project_id` bigint unsigned NOT NULL,
          `sort_order` int unsigned NOT NULL DEFAULT '0',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `initiative_projects_initiative_id_project_id_unique` (`initiative_id`,`project_id`),
          KEY `initiative_projects_project_id_foreign` (`project_id`),
          CONSTRAINT `initiative_projects_initiative_id_foreign` FOREIGN KEY (`initiative_id`) REFERENCES `initiatives` (`id`) ON DELETE CASCADE,
          CONSTRAINT `initiative_projects_project_id_foreign` FOREIGN KEY (`project_id`) REFERENCES `projects` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
