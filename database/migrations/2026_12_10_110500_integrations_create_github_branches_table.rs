use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `github_branches` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `repo_id` bigint unsigned NOT NULL,
          `name` varchar(300) COLLATE utf8mb4_unicode_ci NOT NULL,
          `head_sha` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `last_pusher_login` varchar(100) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `last_pushed_at` timestamp NULL DEFAULT NULL,
          `deleted_at` timestamp NULL DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `github_branches_repo_id_name_unique` (`repo_id`,`name`),
          KEY `github_branches_repo_id_last_pushed_at_index` (`repo_id`,`last_pushed_at`),
          CONSTRAINT `github_branches_repo_id_foreign` FOREIGN KEY (`repo_id`) REFERENCES `github_repos` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
