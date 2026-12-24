use laravel::db::Transaction;

/// Which commit of a pull request its files were read at.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `github_pull_requests`
         ADD COLUMN `files_synced_sha` varchar(64) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
         ADD COLUMN `files_synced_merged` tinyint(1) NOT NULL DEFAULT '0',
         ADD COLUMN `files_synced_at` timestamp NULL DEFAULT NULL,
         ADD COLUMN `files_truncated` tinyint(1) NOT NULL DEFAULT '0'",
    )
    .statement()
    .await?;

    Ok(())
}
