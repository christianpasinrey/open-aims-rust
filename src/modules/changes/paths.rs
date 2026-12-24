//! What a path says to whoever reviews: its module, whether it is a test, and whether it is noise.

use std::sync::LazyLock;

use regex::Regex;
use sha1::{Digest, Sha1};

const LOCKFILES: [&str; 9] = [
    "composer.lock",
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "Gemfile.lock",
    "poetry.lock",
    "Cargo.lock",
    "go.sum",
];

const GENERATED: [&str; 8] = [
    "public/build/",
    "dist/",
    "build/",
    "vendor/",
    "node_modules/",
    "resources/js/actions/",
    "resources/js/routes/",
    "resources/js/wayfinder/",
];

/// The folders whose children are modules, in lower case.
const MODULE_ROOTS: [&str; 5] = ["app/modules/", "src/modules/", "modules/", "packages/", "apps/"];

static TEST_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:(?:^|[/._-])(?:tests?|specs?)|Tests?|Spec)\.[A-Za-z]+$|(?:^|/)test_[^/]+\.py$")
        .expect("a valid pattern")
});

static COMPILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.min\.(?:js|css)$|\.map$").expect("a valid pattern"));

pub fn module(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    for root in MODULE_ROOTS {
        if lower.starts_with(root)
            && let Some((module, _)) = path[root.len()..].split_once('/')
        {
            return module.to_owned();
        }
    }
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match parts[..] {
        [] | [_] => "(raíz)".to_owned(),
        [folder, _] => folder.to_owned(),
        // `tests/Feature/Agents/…` counts for Agents: its card shows how much came with tests.
        ["tests", _, module, _, ..] => module.to_owned(),
        [folder, inner, ..] => format!("{folder}/{inner}"),
    }
}

pub fn is_test(path: &str) -> bool {
    let folders = format!("/{}", path.to_ascii_lowercase());
    ["/tests/", "/test/", "/__tests__/"]
        .iter()
        .any(|folder| folders.contains(folder))
        || TEST_FILE.is_match(path)
}

pub fn is_noise(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    LOCKFILES.contains(&name) || GENERATED.iter().any(|folder| path.starts_with(folder)) || COMPILED.is_match(path)
}

pub fn hash(repo_id: u64, path: &str) -> String {
    hex::encode(Sha1::digest(format!("{repo_id}:{path}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_tells_its_module_and_whether_it_is_a_test_or_noise() {
        for (path, expected, test, noise) in [
            ("app/Modules/Issues/Models/Issue.php", "Issues", false, false),
            ("src/modules/issues/work.rs", "issues", false, false),
            ("tests/Feature/Agents/AgentsTest.php", "Agents", true, false),
            ("tests/Feature/IssueTest.php", "tests/Feature", true, false),
            ("tests/review.rs", "tests", true, false),
            ("resources/js/pages/decide/Index.vue", "resources/js", false, false),
            ("src/components/Button.spec.ts", "src/components", true, false),
            ("app/IssueTest.php", "app", true, false),
            ("pkg/store_test.go", "pkg", true, false),
            ("src/contest.php", "src", false, false),
            ("src/latest.js", "src", false, false),
            ("composer.lock", "(raíz)", false, true),
            ("public/build/assets/app.js", "public/build", false, true),
            ("resources/js/routes/index.ts", "resources/js", false, true),
            ("assets/site.min.css", "assets", false, true),
        ] {
            assert_eq!(module(path), expected, "{path}");
            assert_eq!(is_test(path), test, "{path}");
            assert_eq!(is_noise(path), noise, "{path}");
        }
    }
}
