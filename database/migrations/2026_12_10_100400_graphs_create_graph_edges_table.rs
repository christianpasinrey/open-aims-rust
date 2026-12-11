use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `graph_edges` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `graph_id` bigint unsigned NOT NULL,
          `source_node_id` bigint unsigned NOT NULL,
          `target_node_id` bigint unsigned NOT NULL,
          `relation` varchar(24) COLLATE utf8mb4_unicode_ci NOT NULL,
          `label` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `graph_edges_unique` (`graph_id`,`source_node_id`,`target_node_id`,`relation`),
          KEY `graph_edges_source_node_id_relation_index` (`source_node_id`,`relation`),
          KEY `graph_edges_target_node_id_relation_index` (`target_node_id`,`relation`),
          CONSTRAINT `graph_edges_graph_id_foreign` FOREIGN KEY (`graph_id`) REFERENCES `graphs` (`id`) ON DELETE CASCADE,
          CONSTRAINT `graph_edges_source_node_id_foreign` FOREIGN KEY (`source_node_id`) REFERENCES `graph_nodes` (`id`) ON DELETE CASCADE,
          CONSTRAINT `graph_edges_target_node_id_foreign` FOREIGN KEY (`target_node_id`) REFERENCES `graph_nodes` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
