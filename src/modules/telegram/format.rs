//! PHP's `IssueActivityTelegramFormatter`, `ProjectActivityTelegramFormatter` and
//! `CommentTelegramFormatter`: one HTML message per event, `None` for the kinds the feed leaves out.
//! Payload values are read as PHP reads them (`string_of`, `number`); a value of another type never
//! panics.

use serde_json::Value;

use super::php_text::{e, number, str_limit, string_of, strip_tags, trim};
use crate::modules::projects::mails::state_label;

/// The issue an event is about, as the message names it.
#[derive(Debug, Clone, Copy)]
pub struct IssueRef<'a> {
    /// `KEY-N`.
    pub identifier: &'a str,
    pub title: &'a str,
    /// The issue's page (`APP_URL/issues/KEY-N`).
    pub url: &'a str,
}

/// The project an event is about.
#[derive(Debug, Clone, Copy)]
pub struct ProjectRef<'a> {
    pub name: &'a str,
    /// The project's page (`APP_URL/projects/slug`).
    pub url: &'a str,
}

/// How many characters of a comment the feed quotes (display width, `Str::limit`).
const EXCERPT: usize = 280;

/// An issue activity's message; `actor` is the actor's name.
pub fn issue_activity(kind: &str, payload: Option<&Value>, issue: IssueRef<'_>, actor: Option<&str>) -> Option<String> {
    let field = |key: &str| payload.and_then(|payload| payload.get(key));
    let named = |key: &str| e(&field(key).and_then(string_of).unwrap_or_else(|| "—".to_owned()));
    let text = |key: &str| field(key).and_then(string_of);
    let state = |key: &str| field(key).and_then(|side| side.get("name")).and_then(string_of);
    let (emoji, detail) = match kind {
        "created" => ("🆕", "Nueva tarea".to_owned()),
        "status_changed" => ("🔄", format!("Estado: {}", transition(state("from"), state("to")))),
        "assigned" => ("👤", format!("Asignada a <b>{}</b>", named("user_name"))),
        "unassigned" => ("👤", "Sin asignar".to_owned()),
        "priority_changed" => (
            "🚩",
            format!("Prioridad: {}", transition(text("from_label"), text("to_label"))),
        ),
        "title_changed" => ("✏️", "Título actualizado".to_owned()),
        "description_changed" => ("📝", "Descripción actualizada".to_owned()),
        "project_set" => ("📁", format!("Proyecto: <b>{}</b>", named("project_name"))),
        "project_unset" => ("📁", "Quitada del proyecto".to_owned()),
        "cycle_set" => ("🔁", format!("Sprint: <b>{}</b>", named("cycle_name"))),
        "cycle_unset" => ("🔁", "Quitada del sprint".to_owned()),
        "milestone_set" => ("🏁", format!("Hito: <b>{}</b>", named("milestone_name"))),
        "milestone_unset" => ("🏁", "Quitada del hito".to_owned()),
        "due_date_changed" => ("📅", format!("Fecha límite: {}", transition(text("from"), text("to")))),
        "estimate_changed" => (
            "⏱️",
            format!(
                "Estimación: {}",
                transition(field("from").and_then(number), field("to").and_then(number))
            ),
        ),
        "label_added" => ("🏷️", format!("Etiqueta añadida: <b>{}</b>", named("label_name"))),
        "label_removed" => ("🏷️", format!("Etiqueta quitada: <b>{}</b>", named("label_name"))),
        "archived" => ("🗄️", "Archivada".to_owned()),
        "unarchived" => ("🗄️", "Desarchivada".to_owned()),
        _ => return None,
    };
    let header = format!("{emoji} <b>{}</b> — {}", e(issue.identifier), e(issue.title));
    Some(format!("{header}\n{detail}\n{}", footer(issue.url, "ver tarea", actor)))
}

/// A project activity's message.
pub fn project_activity(
    kind: &str,
    payload: Option<&Value>,
    project: ProjectRef<'_>,
    actor: Option<&str>,
) -> Option<String> {
    let field = |key: &str| payload.and_then(|payload| payload.get(key));
    let named = |key: &str| e(&field(key).and_then(string_of).unwrap_or_else(|| "—".to_owned()));
    let text = |key: &str| field(key).and_then(string_of);
    // PHP's `str()`: a state that is not a string is no state.
    let state = |key: &str| state_label(field(key).and_then(Value::as_str));
    let (emoji, detail) = match kind {
        "created" => ("🆕", "Nuevo proyecto".to_owned()),
        "state_changed" => ("🔄", format!("Estado: {}", transition(state("from"), state("to")))),
        "priority_changed" => (
            "🚩",
            format!("Prioridad: {}", transition(text("from_label"), text("to_label"))),
        ),
        "name_changed" => ("✏️", "Nombre actualizado".to_owned()),
        "description_changed" => ("📝", "Descripción actualizada".to_owned()),
        "lead_set" => ("👤", format!("Responsable: <b>{}</b>", named("user_name"))),
        "lead_unset" => ("👤", "Sin responsable".to_owned()),
        "start_date_changed" => ("📅", format!("Inicio: {}", transition(text("from"), text("to")))),
        "target_date_changed" => (
            "📅",
            format!("Fecha objetivo: {}", transition(text("from"), text("to"))),
        ),
        "milestone_added" => ("🎯", format!("Hito añadido: <b>{}</b>", named("milestone_name"))),
        "milestone_updated" => ("🎯", format!("Hito actualizado: <b>{}</b>", named("milestone_name"))),
        "milestone_completed" => ("🏁", format!("Hito completado: <b>{}</b>", named("milestone_name"))),
        "milestone_reopened" => ("↩️", format!("Hito reabierto: <b>{}</b>", named("milestone_name"))),
        "member_added" => ("➕", format!("Miembro añadido: <b>{}</b>", named("user_name"))),
        "member_removed" => ("➖", format!("Miembro quitado: <b>{}</b>", named("user_name"))),
        "label_added" => ("🏷️", format!("Etiqueta añadida: <b>{}</b>", named("label_name"))),
        "label_removed" => ("🏷️", format!("Etiqueta quitada: <b>{}</b>", named("label_name"))),
        "trashed" => ("🗑️", "Proyecto enviado a la papelera".to_owned()),
        "restored" => ("♻️", "Proyecto restaurado".to_owned()),
        _ => return None,
    };
    Some(format!(
        "{emoji} <b>{}</b>\n{detail}\n{}",
        e(project.name),
        footer(project.url, "ver proyecto", actor)
    ))
}

/// A comment's message: the first [`EXCERPT`] columns of its text without tags; `author` is the
/// author's name.
pub fn comment(body: &str, is_reply: bool, issue: IssueRef<'_>, author: Option<&str>) -> String {
    let excerpt = e(&str_limit(trim(&strip_tags(body)), EXCERPT));
    let verb = if is_reply { "Respuesta" } else { "Comentario" };
    format!(
        "💬 <b>{}</b> — {}\n<i>{verb}:</i> {excerpt}\n{}",
        e(issue.identifier),
        e(issue.title),
        footer(issue.url, "ver tarea", author)
    )
}

/// What a client decided about a package of an offer.
pub fn package_decision(client: &str, accepted: bool, package: &str, price: &str, offer: &str) -> String {
    let (icon, verb) = if accepted {
        ("✅", "acepta")
    } else {
        ("❌", "rechaza")
    };
    format!(
        "{icon} <b>{}</b> {verb} «{}» ({}) de la oferta {}",
        e(client),
        e(package),
        e(price),
        e(offer)
    )
}

pub fn support_ticket(project: &str, identifier: &str, title: &str) -> String {
    format!(
        "🎫 Nuevo ticket de soporte en <b>{}</b>: {} «{}»",
        e(project),
        e(identifier),
        e(&str_limit(title, 120))
    )
}

fn transition(from: Option<String>, to: Option<String>) -> String {
    let side = |value: Option<String>| e(value.as_deref().unwrap_or("—"));
    format!("<code>{}</code> → <code>{}</code>", side(from), side(to))
}

fn footer(url: &str, label: &str, who: Option<&str>) -> String {
    let link = format!("<a href=\"{}\">{label}</a>", e(url));
    match who {
        Some(who) => format!("{link} · {}", e(who)),
        None => link,
    }
}
