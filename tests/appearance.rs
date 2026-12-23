//! PHP's `HandleAppearance`: the `appearance` cookie picks the theme on the server, so the first
//! paint is right. The cookie is written by the frontend, hence unencrypted.

use laravel::testing::prelude::*;

const DARK_HTML: &str = r#"<html lang="en" class="dark" style="#;
const PLAIN_HTML: &str = r#"<html lang="en" style="#;
const MEDIA_QUERY: &str = "window.matchMedia('(prefers-color-scheme: dark)')";

#[laravel::test]
async fn appearance_cookie_dark_renders_the_dark_class(app: Application) {
    app.get("/")
        .cookie("appearance", "dark")
        .await
        .assert_see_html(DARK_HTML)
        .assert_see_html("const appearance = 'dark';");
}

#[laravel::test]
async fn appearance_cookie_light_renders_no_dark_class(app: Application) {
    app.get("/")
        .cookie("appearance", "light")
        .await
        .assert_see_html(PLAIN_HTML)
        .assert_see_html("const appearance = 'light';");
}

#[laravel::test]
async fn appearance_cookie_system_inlines_the_media_query_script(app: Application) {
    app.get("/")
        .cookie("appearance", "system")
        .await
        .assert_see_html(PLAIN_HTML)
        .assert_see_html("const appearance = 'system';")
        .assert_see_html(MEDIA_QUERY);
}

#[laravel::test]
async fn without_the_cookie_the_theme_is_system(app: Application) {
    app.get("/")
        .await
        .assert_see_html(PLAIN_HTML)
        .assert_see_html("const appearance = 'system';")
        .assert_see_html(MEDIA_QUERY);
}

#[laravel::test]
async fn appearance_cookie_with_an_unexpected_value_falls_back_to_system(app: Application) {
    for hostile in [
        "<img src=x onerror=alert(1)>",
        "dark';alert(1);//",
        "\"><script>alert(1)</script>",
        "x\"onload=\"alert(1)",
        "%3C%2Fscript%3E%3Cscript%3Ealert(1)%3C%2Fscript%3E",
        "</script><script>alert(1)</script>",
        "Dark",
        "",
    ] {
        let response = app.get("/").cookie("appearance", hostile).await;
        let html = response.text();

        // Only the appearance script is judged: the Vite tags around it differ between a built
        // checkout and one with a stale `public/hot` (a dev server's tags contain `onerror`).
        let script = html
            .split("<script")
            .find(|block| block.contains("const appearance"))
            .and_then(|block| block.split("</script>").next())
            .expect("the page inlines the appearance script");

        assert!(script.contains("const appearance = 'system';"), "{hostile:?}");
        assert!(!script.contains("alert(1)"), "{hostile:?}");
        assert!(!script.contains("onerror"), "{hostile:?}");
        assert!(!html.contains("alert(1)"), "{hostile:?}");
        response.assert_see_html(PLAIN_HTML);
    }
}

#[laravel::test]
async fn the_not_found_page_honours_the_appearance_cookie(app: Application) {
    app.get("/no-such-page")
        .cookie("appearance", "dark")
        .await
        .assert_status(404)
        .assert_see_html(DARK_HTML)
        .assert_see_html("const appearance = 'dark';");
}

#[laravel::test]
async fn appearance_cookie_is_not_encrypted(app: Application) {
    // A raw `Cookie` header, as the frontend's `document.cookie` writes it: an encrypted
    // cookie would not decrypt, and the page would fall back to `system`.
    app.get("/")
        .header("cookie", "appearance=dark")
        .await
        .assert_see_html(DARK_HTML);
}
