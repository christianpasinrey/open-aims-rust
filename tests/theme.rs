//! `AIMS_THEME` and `AIMS_THEME_FILE`: the installation's colours reach the page, and nothing that is
//! not a colour does.

use std::path::PathBuf;

use laravel::testing::prelude::*;

fn with_theme(preset: &str, file: Option<&PathBuf>) -> Application {
    let file = file.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default();
    app::testing::configure()
        .with_env("AIMS_THEME", preset)
        .with_env("AIMS_THEME_FILE", file)
        .create()
}

fn theme_file(name: &str, content: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("aims-theme-{name}-{}.json", std::process::id()));
    std::fs::write(&path, content).unwrap();
    path
}

fn bosque() -> Application {
    with_theme("bosque", None)
}

#[laravel::test(app = bosque)]
async fn a_preset_reaches_the_page_in_both_modes(app: Application) {
    app.get("/login")
        .await
        .assert_see_html("--t-accent-light:#2F6B3A")
        .assert_see_html("--t-accent-dark:#7BC48A")
        .assert_see_html("--t-accent-fg-light:#FFFFFF")
        // A light fill carries the dark paper instead of white...
        .assert_see_html("--t-accent-fg-dark:#121612");
}

fn unknown() -> Application {
    with_theme("neon", None)
}

#[laravel::test(app = unknown)]
async fn an_unknown_preset_falls_back_to_terracota(app: Application) {
    app.get("/login").await.assert_see_html("--t-accent-light:#C55026");
}

fn custom() -> Application {
    let file = theme_file("custom", r##"{"light": {"accent": "#0a7cff", "paper": "#ffffff"}}"##);
    with_theme("terracota", Some(&file))
}

#[laravel::test(app = custom)]
async fn a_file_overrides_colours_and_derives_the_missing_dark_one(app: Application) {
    app.get("/login")
        .await
        .assert_see_html("--t-accent-light:#0A7CFF")
        .assert_see_html("--t-paper-light:#FFFFFF")
        .assert_see_html("--t-accent-dark:#6CB0FF")
        // The paper is not a fill: its dark version stays the preset's...
        .assert_see_html("--t-paper-dark:#1B1A18");
}

fn hostile() -> Application {
    let file = theme_file(
        "hostile",
        r##"{"light": {"accent": "red;}</style><script>x", "text": "#12345", "info": 7}, "dark": {"accent": "#+1+2+3"}}"##,
    );
    with_theme("tinta", Some(&file))
}

#[laravel::test(app = hostile)]
async fn what_is_not_a_colour_is_ignored(app: Application) {
    app.get("/login")
        .await
        .assert_see_html("--t-accent-light:#1D2B64")
        .assert_see_html("--t-text-light:#1C2333")
        .assert_see_html("--t-info-light:#1D4ED8")
        .assert_see_html("--t-accent-dark:#8FA3E8")
        .assert_dont_see_html("<script>x");
}

fn unreadable() -> Application {
    with_theme("tinta", Some(&std::env::temp_dir().join("aims-no-such-theme.json")))
}

#[laravel::test(app = unreadable)]
async fn an_unreadable_file_leaves_the_preset(app: Application) {
    app.get("/login").await.assert_see_html("--t-accent-light:#1D2B64");
}
