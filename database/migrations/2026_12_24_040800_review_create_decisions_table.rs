use laravel::db::Transaction;

/// Which variant of an issue won, and why.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE IF NOT EXISTS `decisions` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `issue_id` bigint unsigned NOT NULL,
          `chosen_issue_id` bigint unsigned DEFAULT NULL,
          `chosen_delivery_id` bigint unsigned DEFAULT NULL,
          `rationale` text COLLATE utf8mb4_unicode_ci NOT NULL,
          `decided_by_user_id` bigint unsigned DEFAULT NULL,
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          KEY `decisions_chosen_delivery_id_foreign` (`chosen_delivery_id`),
          CONSTRAINT `decisions_chosen_delivery_id_foreign` FOREIGN KEY (`chosen_delivery_id`) REFERENCES `deliveries` (`id`) ON DELETE SET NULL,
          KEY `decisions_chosen_issue_id_foreign` (`chosen_issue_id`),
          CONSTRAINT `decisions_chosen_issue_id_foreign` FOREIGN KEY (`chosen_issue_id`) REFERENCES `issues` (`id`) ON DELETE SET NULL,
          KEY `decisions_decided_by_user_id_foreign` (`decided_by_user_id`),
          CONSTRAINT `decisions_decided_by_user_id_foreign` FOREIGN KEY (`decided_by_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          KEY `decisions_issue_id_foreign` (`issue_id`),
          CONSTRAINT `decisions_issue_id_foreign` FOREIGN KEY (`issue_id`) REFERENCES `issues` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci",
    )
    .statement()
    .await?;

    Ok(())
}
