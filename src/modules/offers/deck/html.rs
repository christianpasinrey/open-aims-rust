//! Checks the HTML an agent writes for a slide. A client will open it, so it is content only: nothing
//! that runs, asks for data or loads from outside. Parsing and serialising it back also closes
//! whatever was left open, so a slide cannot break the page around it. The page's own
//! `Content-Security-Policy` ([`super::render`]) is the second line of defence.

use std::sync::LazyLock;

use laravel::lang;
use regex::Regex;
use scraper::node::Element;
use scraper::{Html, Node, Selector};

const FORBIDDEN: [&str; 28] = [
    "script",
    "iframe",
    "frame",
    "frameset",
    "object",
    "embed",
    "form",
    "input",
    "button",
    "select",
    "textarea",
    "meta",
    "link",
    "base",
    "video",
    "audio",
    "source",
    "template",
    "noscript",
    "foreignobject",
    "animate",
    "set",
    "plaintext",
    "xmp",
    "noembed",
    "noframes",
    "title",
    // Reads differently once serialised and parsed again: the way around this kind of check.
    "math",
];

static OWN_IMAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(data:image/(png|jpeg|webp|gif);base64,|\{\{\s*imagen:\d+\s*\}\}$)").expect("a valid pattern")
});
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(https?://|mailto:|tel:|#)").expect("a valid pattern"));
static URL_OPENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)url\(\s*['"]?\s*"#).expect("a valid pattern"));

/// The slide as it is stored, or why it is refused. `slide` is its number, for the message.
pub fn clean(html: &str, slide: usize) -> Result<String, String> {
    let cleaned = parsed(html, slide)?;
    // What a browser reads is the serialised form, which can differ from what was checked.
    parsed(&cleaned, slide)
}

fn parsed(html: &str, slide: usize) -> Result<String, String> {
    let mut page = Html::parse_document(&format!("<!doctype html><html><body>{html}</body></html>"));
    let of_slide = lang::get!("Slide :number", number = slide);
    let mut links = Vec::new();
    let mut comments = Vec::new();
    for node in page.tree.nodes() {
        let Node::Element(element) = node.value() else {
            if node.value().is_comment() {
                comments.push(node.id());
            }
            continue;
        };
        check(element, &of_slide)?;
        let tag = element.name().to_lowercase();
        if tag == "style" {
            let text: String = node
                .descendants()
                .filter_map(|child| child.value().as_text().map(|text| text.to_string()))
                .collect();
            css(&text, &of_slide)?;
        }
        if tag == "a" {
            links.push(node.id());
        }
    }
    for id in comments {
        if let Some(mut comment) = page.tree.get_mut(id) {
            comment.detach();
        }
    }
    for id in links {
        if let Some(mut node) = page.tree.get_mut(id)
            && let Node::Element(element) = node.value()
        {
            set(element, "target", "_blank");
            set(element, "rel", "noopener noreferrer");
        }
    }
    let body = Selector::parse("body").expect("a valid selector");
    let inner = page.select(&body).next().map(|body| body.inner_html());
    Ok(inner.unwrap_or_default().trim().to_owned())
}

fn check(element: &Element, of_slide: &str) -> Result<(), String> {
    let tag = element.name().to_lowercase();
    if FORBIDDEN.contains(&tag.as_str()) || tag.starts_with("animate") {
        return Err(lang::get!(
            ":slide: <:tag> is not allowed. Only content: text, tables, images and SVG.",
            slide = of_slide,
            tag = tag
        ));
    }
    for (name, value) in element.attrs() {
        let name = name.to_lowercase();
        let value = value.trim();
        if name.starts_with("on") {
            return Err(lang::get!(
                ":slide: the attribute :name is not allowed.",
                slide = of_slide,
                name = name
            ));
        }
        if ["src", "srcset", "poster", "background"].contains(&name.as_str()) && !OWN_IMAGE.is_match(value) {
            return Err(lang::get!(
                ":slide: images from outside are not loaded. Upload it to the offer and use src=\":mark\".",
                slide = of_slide,
                mark = "{{imagen:ID}}"
            ));
        }
        if name == "href" && !LINK.is_match(value) {
            return Err(lang::get!(
                ":slide: links must start with https://, mailto: or tel:.",
                slide = of_slide
            ));
        }
        if name == "style" {
            css(value, of_slide)?;
        }
    }
    Ok(())
}

fn set(element: &mut Element, name: &str, value: &str) {
    use scraper::StrTendril;
    let known = element.attrs.iter().position(|(key, _)| &*key.local == name);
    match known {
        Some(at) => element.attrs[at].1 = StrTendril::from(value),
        None => {
            // The parser is the only way to a `QualName` without naming its interner's crate.
            let donor = Html::parse_fragment(&format!("<a {name}=\"{value}\"></a>"));
            let attribute = donor.tree.nodes().find_map(|node| {
                node.value()
                    .as_element()
                    .and_then(|element| element.attrs.first().cloned())
            });
            element.attrs.extend(attribute);
        }
    }
}

/// CSS that loads nothing from outside.
pub fn css(css: &str, of: &str) -> Result<String, String> {
    let outside = URL_OPENS.find_iter(css).any(|open| {
        let target = css[open.end()..].to_lowercase();
        !target.starts_with("data:image/") && !target.starts_with('#')
    });
    if outside || css.contains("</") || css.to_lowercase().contains("@import") {
        return Err(lang::get!(
            ":part: the CSS cannot load anything from outside (@import, url(…)). Use colours, gradients or inline SVG.",
            part = of
        ));
    }
    Ok(css.trim().to_owned())
}

/// How many words a slide shows.
pub fn words(html: &str) -> usize {
    let page = Html::parse_fragment(html);
    page.tree
        .nodes()
        .filter(|node| {
            !node.parent().is_some_and(|parent| {
                parent
                    .value()
                    .as_element()
                    .is_some_and(|parent| parent.name() == "style")
            })
        })
        .filter_map(|node| node.value().as_text().map(|text| text.split_whitespace().count()))
        .sum()
}
