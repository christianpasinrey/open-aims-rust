use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        r#"
        CREATE TABLE `issues` (
          `id` bigint unsigned NOT NULL AUTO_INCREMENT,
          `workspace_id` bigint unsigned NOT NULL,
          `team_id` bigint unsigned NOT NULL,
          `project_id` bigint unsigned DEFAULT NULL,
          `project_milestone_id` bigint unsigned DEFAULT NULL,
          `cycle_id` bigint unsigned DEFAULT NULL,
          `parent_issue_id` bigint unsigned DEFAULT NULL,
          `number` bigint unsigned NOT NULL,
          `title` varchar(255) COLLATE utf8mb4_unicode_ci NOT NULL,
          `description` longtext COLLATE utf8mb4_unicode_ci,
          `git_branch_name` varchar(255) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
          `workflow_state_id` bigint unsigned NOT NULL,
          `priority` tinyint unsigned NOT NULL DEFAULT '0',
          `assignee_user_id` bigint unsigned DEFAULT NULL,
          `creator_user_id` bigint unsigned NOT NULL,
          `estimate` double DEFAULT NULL,
          `due_date` date DEFAULT NULL,
          `started_at` timestamp NULL DEFAULT NULL,
          `completed_at` timestamp NULL DEFAULT NULL,
          `canceled_at` timestamp NULL DEFAULT NULL,
          `archived_at` timestamp NULL DEFAULT NULL,
          `sort_order` bigint unsigned NOT NULL DEFAULT '0',
          `created_at` timestamp NULL DEFAULT NULL,
          `updated_at` timestamp NULL DEFAULT NULL,
          `deleted_at` timestamp NULL DEFAULT NULL,
          PRIMARY KEY (`id`),
          UNIQUE KEY `issues_team_id_number_unique` (`team_id`,`number`),
          KEY `issues_parent_issue_id_foreign` (`parent_issue_id`),
          KEY `issues_workflow_state_id_foreign` (`workflow_state_id`),
          KEY `issues_assignee_user_id_foreign` (`assignee_user_id`),
          KEY `issues_creator_user_id_foreign` (`creator_user_id`),
          KEY `issues_workspace_id_team_id_workflow_state_id_index` (`workspace_id`,`team_id`,`workflow_state_id`),
          KEY `issues_workspace_id_assignee_user_id_index` (`workspace_id`,`assignee_user_id`),
          KEY `issues_project_id_index` (`project_id`),
          KEY `issues_cycle_id_index` (`cycle_id`),
          KEY `issues_git_branch_name_index` (`git_branch_name`),
          KEY `issues_project_milestone_id_index` (`project_milestone_id`),
          CONSTRAINT `issues_assignee_user_id_foreign` FOREIGN KEY (`assignee_user_id`) REFERENCES `users` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issues_creator_user_id_foreign` FOREIGN KEY (`creator_user_id`) REFERENCES `users` (`id`) ON DELETE CASCADE,
          CONSTRAINT `issues_cycle_id_foreign` FOREIGN KEY (`cycle_id`) REFERENCES `cycles` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issues_parent_issue_id_foreign` FOREIGN KEY (`parent_issue_id`) REFERENCES `issues` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issues_project_id_foreign` FOREIGN KEY (`project_id`) REFERENCES `projects` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issues_project_milestone_id_foreign` FOREIGN KEY (`project_milestone_id`) REFERENCES `project_milestones` (`id`) ON DELETE SET NULL,
          CONSTRAINT `issues_team_id_foreign` FOREIGN KEY (`team_id`) REFERENCES `teams` (`id`) ON DELETE CASCADE,
          CONSTRAINT `issues_workflow_state_id_foreign` FOREIGN KEY (`workflow_state_id`) REFERENCES `workflow_states` (`id`) ON DELETE RESTRICT,
          CONSTRAINT `issues_workspace_id_foreign` FOREIGN KEY (`workspace_id`) REFERENCES `workspaces` (`id`) ON DELETE CASCADE
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci
        "#,
    )
    .statement()
    .await?;

    Ok(())
}
