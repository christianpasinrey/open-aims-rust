use laravel::db::Transaction;

/// Whom an issue waits for, how much time it is worth, and the letter of a variant.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE `issues`
         ADD COLUMN `waiting_reply_since` timestamp NULL DEFAULT NULL,
         ADD COLUMN `in_review_since` timestamp NULL DEFAULT NULL,
         ADD COLUMN `appetite` varchar(16) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
         ADD COLUMN `variant_label` varchar(2) COLLATE utf8mb4_unicode_ci DEFAULT NULL",
    )
    .statement()
    .await?;

    Ok(())
}
