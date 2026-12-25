use laravel::db::Transaction;

/// Type, English default and Spanish name (`docs/ui-glossary.md`).
const RENAMES: [(&str, &str, &str); 6] = [
    ("triage", "Triage", "Por revisar"),
    ("unstarted", "Todo", "Pendiente"),
    ("started", "In Progress", "En curso"),
    ("started", "In Review", "En revisión"),
    ("completed", "Done", "Hecho"),
    ("canceled", "Canceled", "Cancelada"),
];

/// Only a state that still has its default name, in the type that name came with, is renamed.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for (kind, english, spanish) in RENAMES {
        tx.query("UPDATE `workflow_states` SET `name` = ? WHERE `type` = ? AND `name` = ?")
            .bind(spanish)
            .bind(kind)
            .bind(english)
            .update()
            .await?;
    }

    Ok(())
}
