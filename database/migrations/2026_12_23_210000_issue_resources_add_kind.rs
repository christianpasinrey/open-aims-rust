use laravel::db::Transaction;

/// What a link is for: `probar`, `diseno` or `documento` (HaTRuM's fork). NULL is any other link.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE `issue_resources` ADD COLUMN `kind` varchar(16) NULL AFTER `type`")
        .statement()
        .await?;

    Ok(())
}
