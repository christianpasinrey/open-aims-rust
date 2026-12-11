use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `graph_references` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `graph_id` bigint unsigned NOT NULL,
          `graph_node_id` bigint unsigned NOT NULL,
          `context` varchar(16) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `role` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `change` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `purpose` text COLLATE utf8mb4_unicode_ci,
          `summary` text COLLATE utf8mb4_unicode_ci,
          `meta` json DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `graph_references_graph_id_graph_node_id_unique` (`graph_id`,`graph_node_id`),
          KEY `graph_references_graph_node_id_foreign` (`graph_node_id`),
          CONSTRAINT `graph_references_graph_id_foreign` FOREIGN KEY (`graph_id`) REFERENCES `graphs` (`id`) ON DELETE CASCADE,
          CONSTRAINT `graph_references_graph_node_id_foreign` FOREIGN KEY (`graph_node_id`) REFERENCES `graph_nodes` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
