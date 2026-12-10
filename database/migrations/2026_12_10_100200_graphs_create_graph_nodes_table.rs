use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `graph_nodes` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `key` varchar(1024) COLLATE utf8mb4_unicode_ci NOT NULL,
          `key_hash` char(64) COLLATE utf8mb4_unicode_ci NOT NULL,
          `kind` varchar(16) COLLATE utf8mb4_unicode_ci NOT NULL,
          `repo` varchar(100) COLLATE utf8mb4_unicode_ci NOT NULL,
          `parent_node_id` bigint unsigned DEFAULT NULL,
          `file_path` varchar(512) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `language` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `namespace` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `class_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `class_type` varchar(16) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `function_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `signature` varchar(1024) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `visibility` varchar(16) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `resource_type` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `resource_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `context` varchar(16) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `role` varchar(32) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `description` text COLLATE utf8mb4_unicode_ci,
          `purpose` text COLLATE utf8mb4_unicode_ci,
          `summary` text COLLATE utf8mb4_unicode_ci,
          `meta` json DEFAULT NULL,
          `last_referenced_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `graph_nodes_workspace_id_key_hash_unique` (`workspace_id`,`key_hash`),
          KEY `graph_nodes_parent_node_id_foreign` (`parent_node_id`),
          KEY `graph_nodes_workspace_id_kind_index` (`workspace_id`,`kind`),
          KEY `graph_nodes_workspace_id_file_path_index` (`workspace_id`,`file_path`),
          KEY `graph_nodes_workspace_id_namespace_index` (`workspace_id`,`namespace`),
          KEY `graph_nodes_workspace_id_context_index` (`workspace_id`,`context`),
          CONSTRAINT `graph_nodes_parent_node_id_foreign` FOREIGN KEY (`parent_node_id`) REFERENCES `graph_nodes` (`id`) ON DELETE SET NULL,
          CONSTRAINT `graph_nodes_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
