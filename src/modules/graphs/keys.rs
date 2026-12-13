//! PHP's `NodeKey`: the canonical keys that merge nodes across graphs.
//!
//! ```text
//! file      open-aims:app/Models/Issue.php
//! class     open-aims:app/Models/Issue.php#Issue
//! function  open-aims:app/Models/Issue.php#Issue::milestone  (or #fn without class)
//! resource  open-aims:resource:column:issues.project_milestone_id
//! ```

use sha2::{Digest, Sha256};

pub fn file(repo: &str, file: &str) -> String {
    format!("{repo}:{file}")
}

pub fn class(repo: &str, file: &str, class: &str) -> String {
    format!("{}#{class}", self::file(repo, file))
}

pub fn function(repo: &str, file: &str, class: Option<&str>, function: &str) -> String {
    match class {
        Some(class) => format!("{}#{class}::{function}", self::file(repo, file)),
        None => format!("{}#{function}", self::file(repo, file)),
    }
}

pub fn resource(repo: &str, kind: &str, name: &str) -> String {
    format!("{repo}:resource:{kind}:{name}")
}

/// `hash('sha256', $key)`: lower-case hex.
pub fn hash(key: &str) -> String {
    hex::encode(Sha256::digest(key.as_bytes()))
}

/// A canonical key always carries the repo prefix; local ids never contain a colon.
pub fn is_canonical(reference: &str) -> bool {
    reference.contains(':')
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys_are_phps() {
        assert_eq!(super::file("r", "a/B.php"), "r:a/B.php");
        assert_eq!(super::class("r", "a/B.php", "B"), "r:a/B.php#B");
        assert_eq!(super::function("r", "a/B.php", Some("B"), "f"), "r:a/B.php#B::f");
        assert_eq!(super::function("r", "a/B.php", None, "f"), "r:a/B.php#f");
        assert_eq!(super::resource("r", "column", "t.c"), "r:resource:column:t.c");
        assert_eq!(
            super::hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(super::is_canonical("r:x") && !super::is_canonical("update#handle"));
    }
}
