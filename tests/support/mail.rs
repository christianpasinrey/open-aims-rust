//! Compares the Rust auth mails with the PHP app's (`tests/fixtures/php/mail-*.json`).
//!
//! The fixtures replace volatile values with placeholders (`tools/reference/README.md`); the same
//! rules are applied here to the Rust mail before comparing.

use laravel::mail::Email;
use serde_json::Value;

/// The PHP mail of a fixture: `{subject, from, to, text, html}`.
pub fn php_mail(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/php/{name}", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    serde_json::from_str(&json).expect("the fixture is valid JSON")
}

/// The Rust mail in the fixture's shape, with the fixture's placeholders. `user_id` is the id of the
/// recipient, which the PHP fixture calls `<id:user:1>`.
pub fn normalized(email: &Email, user_id: u64) -> Value {
    let address = |address: &laravel::mail::Address| {
        serde_json::json!({
            "address": address.email(),
            "name": placeholders(address.name().unwrap_or(""), user_id),
        })
    };
    serde_json::json!({
        "subject": email.subject(),
        "from": [address(email.from())],
        "to": email.to().iter().map(address).collect::<Vec<_>>(),
        "text": placeholders(email.text().unwrap_or(""), user_id),
        "html": placeholders(email.html().unwrap_or(""), user_id),
    })
}

/// Asserts the parts of the HTML body a reader sees: the text and, in order, every link.
pub fn assert_same_html(rust: &str, php: &str) {
    assert_eq!(visible_text(rust), visible_text(php), "visible text of the HTML body");
    assert_eq!(links(rust), links(php), "links of the HTML body");
}

fn placeholders(value: &str, user_id: u64) -> String {
    let app_name = laravel::config().app.name.clone();
    let year = laravel::now().year();

    let value = replace_hosts(value);
    let value = replace_after(&value, "/reset-password/", |c| c.is_ascii_hexdigit(), "<token>");
    let value = replace_after(&value, "/invite/", |c| c.is_ascii_alphanumeric(), "<token>");
    let value = replace_after(&value, "expires=", |c| c.is_ascii_digit(), "<expires>");
    let value = replace_after(&value, "signature=", |c| c.is_ascii_hexdigit(), "<signature>");
    value
        .replace(&format!("/email/verify/{user_id}/"), "/email/verify/<id:user:1>/")
        .replace(&format!("© {year}"), "© <year>")
        .replace(&format!("&copy; {year}"), "&copy; <year>")
        .replace(&app_name, "<app_name>")
}

/// `http://anything` up to the end of its authority becomes `http://<host>`.
fn replace_hosts(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("http://") {
        out.push_str(&rest[..start + "http://".len()]);
        rest = &rest[start + "http://".len()..];
        let end = rest
            .find(|c: char| matches!(c, '/' | '?' | '"' | '\'' | '<' | '>' | ')' | ']') || c.is_whitespace())
            .unwrap_or(rest.len());
        out.push_str("<host>");
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Replaces each run of `keep` characters right after `marker` with `placeholder`.
fn replace_after(value: &str, marker: &str, keep: impl Fn(char) -> bool, placeholder: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find(marker) {
        out.push_str(&rest[..start + marker.len()]);
        rest = &rest[start + marker.len()..];
        let end = rest.find(|c: char| !keep(c)).unwrap_or(rest.len());
        if end > 0 {
            out.push_str(placeholder);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The text a mail client shows: tags removed, entities decoded, whitespace collapsed. Placeholders
/// look like tags, so they are protected first.
fn visible_text(html: &str) -> String {
    let body = html.find("<body").map_or(html, |start| &html[start..]);
    let protected = protect_placeholders(body);
    let mut text = String::new();
    let mut in_tag = false;
    let mut in_style = false;
    let lower = protected.to_lowercase();
    let mut index = 0;
    for (i, c) in protected.char_indices() {
        if i < index {
            continue;
        }
        if !in_tag && c == '<' {
            in_tag = true;
            if lower[i..].starts_with("<style") {
                in_style = true;
            }
            if lower[i..].starts_with("</style") {
                in_style = false;
            }
            text.push(' ');
            continue;
        }
        if in_tag {
            if c == '>' {
                in_tag = false;
            }
            continue;
        }
        if lower[i..].starts_with("<!--") {
            index = lower[i..].find("-->").map_or(protected.len(), |end| i + end + 3);
            continue;
        }
        if !in_style {
            text.push(c);
        }
    }
    let decoded = text
        .replace("&amp;", "&")
        .replace("&copy;", "©")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn links(html: &str) -> Vec<String> {
    let protected = protect_placeholders(html);
    protected
        .split("href=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(|href| href.replace("&amp;", "&"))
        .collect()
}

fn protect_placeholders(value: &str) -> String {
    ["app_name", "host", "token", "year", "expires", "signature", "id:user:1"]
        .iter()
        .fold(value.to_owned(), |value, name| {
            value.replace(&format!("<{name}>"), &format!("[{name}]"))
        })
}
