//! PHP's `GraphVocabulary`: the closed word lists of the graph schema, in PHP's order.

pub const STAGES: [&str; 3] = ["planned", "implemented", "observed"];

pub const CONTEXTS: [&str; 8] = [
    "backend", "frontend", "tests", "database", "infra", "config", "docs", "other",
];

pub const ROLES: [&str; 32] = [
    "model",
    "controller",
    "action",
    "service",
    "mcp_tool",
    "job",
    "listener",
    "observer",
    "event",
    "policy",
    "request",
    "middleware",
    "migration",
    "seeder",
    "factory",
    "route",
    "config",
    "provider",
    "command",
    "notification",
    "resource",
    "component",
    "page",
    "composable",
    "layout",
    "store",
    "util",
    "type",
    "style",
    "test",
    "doc",
    "other",
];

pub const CHANGES: [&str; 4] = ["added", "modified", "removed", "read"];

pub const CLASS_TYPES: [&str; 7] = ["class", "interface", "trait", "enum", "component", "module", "other"];

pub const VISIBILITIES: [&str; 5] = ["public", "protected", "private", "exported", "internal"];

pub const SIDE_EFFECTS: [&str; 9] = [
    "db_read",
    "db_write",
    "http",
    "queue",
    "event",
    "cache",
    "filesystem",
    "mail",
    "notification",
];

pub const RESOURCE_TYPES: [&str; 10] = [
    "table",
    "column",
    "route",
    "event",
    "queue",
    "env",
    "mcp_tool",
    "config_key",
    "external_api",
    "cache_key",
];

/// Directed: `from` does the verb to `to`.
pub const RELATIONS: [&str; 12] = [
    "calls",
    "reads",
    "writes",
    "dispatches",
    "listens",
    "renders",
    "extends",
    "implements",
    "uses",
    "tests",
    "routes_to",
    "migrates",
];

const LANGUAGES: [(&str, &str); 15] = [
    ("php", "php"),
    ("vue", "vue"),
    ("ts", "typescript"),
    ("tsx", "typescript"),
    ("js", "javascript"),
    ("mjs", "javascript"),
    ("css", "css"),
    ("json", "json"),
    ("yml", "yaml"),
    ("yaml", "yaml"),
    ("md", "markdown"),
    ("sql", "sql"),
    ("sh", "shell"),
    ("neon", "neon"),
    ("xml", "xml"),
];

/// PHP's `GraphVocabulary::languageOf`: `blade` for `*.blade.php`, else the lower-cased extension of
/// the base name (`pathinfo(.., PATHINFO_EXTENSION)`) looked up in PHP's map.
pub fn language_of(file: &str) -> Option<&'static str> {
    if file.ends_with(".blade.php") {
        return Some("blade");
    }
    let extension = extension(file)?.to_ascii_lowercase();
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == extension)
        .map(|(_, language)| *language)
}

/// `pathinfo($path, PATHINFO_EXTENSION)`: what follows the last `.` of the base name (the part after
/// the last `/`), when there is a dot.
fn extension(path: &str) -> Option<&str> {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.rfind('.').map(|dot| &base[dot + 1..])
}

#[cfg(test)]
mod tests {
    use super::language_of;

    #[test]
    fn the_language_comes_from_the_extension_like_php() {
        let cases = [
            ("app/Models/Issue.php", Some("php")),
            ("resources/views/page.blade.php", Some("blade")),
            ("app/Tool.PHP", Some("php")),
            ("src/a.tsx", Some("typescript")),
            ("Makefile", None),
            (".env.example", None),
            ("dir.v/file", None),
            ("a.tar.gz", None),
            ("docs/README.md", Some("markdown")),
        ];
        for (file, language) in cases {
            assert_eq!(language_of(file), language, "{file}");
        }
    }
}
