use std::collections::BTreeSet;

use laravel::testing::prelude::*;
use serde_json::Value;

/// The reference page captured from the PHP app: `{component, props, url}`.
fn reference_page(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// Every key path of a JSON value, dot-separated. Objects are walked; arrays and scalars are leaves.
/// Values are not compared, so the fixture's placeholder rules (ids, tokens, host) do not come into play:
/// the guest login page carries none of them.
fn key_paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    let Value::Object(map) = value else { return };
    for (key, child) in map {
        let path = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        out.insert(path.clone());
        key_paths(child, &path, out);
    }
}

#[laravel::test]
async fn login_page_renders_the_vue_login_component(app: Application) {
    let reference = reference_page("inertia-login.json");

    let response = app.get("/login").await;
    response.assert_ok();
    let page = response.assert_inertia();
    page.component(reference["component"].as_str().unwrap());

    let mut expected = BTreeSet::new();
    key_paths(&reference["props"], "", &mut expected);
    let mut actual = BTreeSet::new();
    key_paths(&Value::Object(page.page().props.clone()), "", &mut actual);
    // The framework adds `head` (the page's <head> tags, which PHP renders in Blade instead of props).
    actual.retain(|path| path != "head" && !path.starts_with("head."));

    assert_eq!(
        actual, expected,
        "prop key paths differ from tests/fixtures/php/inertia-login.json"
    );
}
