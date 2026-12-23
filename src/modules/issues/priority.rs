//! PHP's `IssuePriority` enum: the names of priorities 0..4. Callers differ in what they show for a
//! stored value outside the table, as PHP's callers do, so each applies its own fallback: the issue
//! page "No priority", an activity row "—", the board shape and `issues-get` nothing.

/// In priority order.
const PRIORITIES: [&str; 5] = ["No priority", "Urgent", "High", "Medium", "Low"];

/// PHP's `IssuePriority::label()`; `None` for a value that is not a priority.
pub fn priority_name(priority: u8) -> Option<String> {
    PRIORITIES
        .get(usize::from(priority))
        .map(|name| laravel::lang::get!(*name))
}

/// Every name in priority order, as the pages list them (`priorities` prop).
pub fn priority_names() -> Vec<String> {
    PRIORITIES.iter().map(|name| laravel::lang::get!(*name)).collect()
}

pub fn is_priority(value: u8) -> bool {
    usize::from(value) < PRIORITIES.len()
}

/// The name of a stored value, "No priority" when it is outside the table.
pub fn priority_or_none(priority: u8) -> String {
    priority_name(priority).unwrap_or_else(|| laravel::lang::get!(PRIORITIES[0]))
}
