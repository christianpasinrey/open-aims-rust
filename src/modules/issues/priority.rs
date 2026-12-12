//! PHP's `IssuePriority` enum: the names of priorities 0..4. Callers differ in what they show for a
//! stored value outside the table, as PHP's callers do, so each applies its own fallback: the issue
//! page "No priority", an activity row "—", the board shape and `issues-get` nothing.

/// The names in priority order, as the pages list them (`priorities` prop).
pub const PRIORITIES: [&str; 5] = ["No priority", "Urgent", "High", "Medium", "Low"];

/// PHP's `IssuePriority::label()`; `None` for a value that is not a priority.
pub fn priority_name(priority: u8) -> Option<&'static str> {
    PRIORITIES.get(usize::from(priority)).copied()
}

#[cfg(test)]
mod tests {
    use super::priority_name;

    #[test]
    fn names_the_priorities_and_nothing_else() {
        assert_eq!(priority_name(0), Some("No priority"));
        assert_eq!(priority_name(1), Some("Urgent"));
        assert_eq!(priority_name(4), Some("Low"));
        assert_eq!(priority_name(5), None);
        assert_eq!(priority_name(7), None);
    }
}
