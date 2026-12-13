//! PHP's `GraphView` (started here; Task 4.5 completes it).

use super::models::GraphNode;

/// PHP's `GraphView::labelOf`: the file's base name, the class, `Class::function` or the function,
/// `type:name` for a resource, the key otherwise.
pub fn label_of(node: &GraphNode) -> String {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    match node.kind.as_str() {
        "file" => basename(node.file_path.as_deref().unwrap_or_default()).to_owned(),
        "class" => text(&node.class_name),
        "function" => match &node.class_name {
            Some(class) => format!("{class}::{}", text(&node.function_name)),
            None => text(&node.function_name),
        },
        "resource" => format!("{}:{}", text(&node.resource_type), text(&node.resource_name)),
        _ => node.key.clone(),
    }
}

/// PHP's `basename` for a `/` path: the last segment, trailing slashes ignored.
fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

#[cfg(test)]
mod tests {
    use super::basename;

    #[test]
    fn the_base_name_is_phps() {
        assert_eq!(basename("app/Models/Issue.php"), "Issue.php");
        assert_eq!(basename("Makefile"), "Makefile");
        assert_eq!(basename("a/b/"), "b");
        assert_eq!(basename(""), "");
    }
}
