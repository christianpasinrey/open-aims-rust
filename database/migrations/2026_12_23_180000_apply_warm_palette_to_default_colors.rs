use laravel::db::Transaction;

/// Old defaults, by table and by state type, and the colour that replaces them. Only exact old
/// defaults change: a colour somebody picked stays.
const ENTITIES: [&str; 3] = [
    "UPDATE `teams` SET `color` = '#c2552d' WHERE LOWER(`color`) = '#6366f1'",
    "UPDATE `projects` SET `color` = '#c2552d' WHERE LOWER(`color`) = '#6366f1'",
    "UPDATE `initiatives` SET `color` = '#c2552d' WHERE LOWER(`color`) = '#6366f1'",
];
const STATES: [(&str, &str, &str); 7] = [
    ("triage", "#e09a1a", "#94a3b8,#95a2b3,#bec2c8"),
    ("backlog", "#a8a29e", "#64748b,#94a3b8,#95a2b3,#bec2c8"),
    ("unstarted", "#8a837d", "#475569,#94a3b8,#95a2b3,#bec2c8"),
    ("started", "#d97706", "#facc15,#f2c94c,#fb923c"),
    ("started", "#2f7f8a", "#3b82f6,#a855f7,#10b981"),
    ("completed", "#3f8f5f", "#10b981,#5e6ad2"),
    ("canceled", "#b0a59c", "#ef4444,#94a3b8,#95a2b3"),
];

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for update in ENTITIES {
        tx.query(update).update().await?;
    }
    for (kind, new, old) in STATES {
        tx.query("UPDATE `workflow_states` SET `color` = ? WHERE `type` = ? AND FIND_IN_SET(LOWER(`color`), ?) > 0")
            .bind(new)
            .bind(kind)
            .bind(old)
            .update()
            .await?;
    }

    Ok(())
}
