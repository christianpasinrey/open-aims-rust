use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `workflow_states` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `team_id` bigint unsigned NOT NULL,
          `name` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `type` enum('backlog','unstarted','started','completed','canceled','triage') COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT 'unstarted',
          `color` varchar(9) COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '#94a3b8',
          `position` smallint unsigned NOT NULL DEFAULT '0',
          `description` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `workflow_states_team_id_position_index` (`team_id`,`position`),
          CONSTRAINT `workflow_states_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
