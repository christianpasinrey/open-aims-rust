//! How the tools read the name a person gives to something (a project, an initiative, a milestone, a
//! label): its slug or its exact name, or else every word of it. Never a guess: the callers refuse a
//! name that fits several, and say which.

use serde_json::Value;

use crate::core::text::slug;
use crate::mcp::validation::php_trim;

#[derive(Debug, PartialEq, Eq)]
pub enum Found<'a, T> {
    One(&'a T),
    /// Only by the words of its name: a tool that destroys asks again.
    ByWords(&'a T),
    Several(Vec<&'a T>),
    Nothing,
}

/// Accents, case and spacing do not count. `slug_of` answers `""` for what has no slug.
pub fn find<'a, T>(items: &'a [T], reference: &str, name_of: fn(&T) -> &str, slug_of: fn(&T) -> &str) -> Found<'a, T> {
    let reference = php_trim(reference);
    let wanted = slug(reference);
    let lower = reference.to_lowercase();
    let matching = |test: &dyn Fn(&T) -> bool| items.iter().filter(|item| test(item)).collect::<Vec<_>>();

    let mut exact = matching(&|item| !reference.is_empty() && slug_of(item).eq_ignore_ascii_case(reference));
    if exact.is_empty() {
        exact = matching(&|item| {
            let name = name_of(item);
            name.to_lowercase() == lower || (!wanted.is_empty() && slug(name) == wanted)
        });
    }
    match exact.as_slice() {
        [] => {}
        [one] => return Found::One(one),
        _ => return Found::Several(exact),
    }

    let words: Vec<&str> = wanted.split('-').filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Found::Nothing;
    }
    let loose = matching(&|item| {
        let text = format!("{} {}", slug(name_of(item)), slug_of(item).to_lowercase());
        words.iter().all(|word| text.contains(word))
    });
    match loose.as_slice() {
        [] => Found::Nothing,
        [one] => Found::ByWords(one),
        _ => Found::Several(loose),
    }
}

/// Whether every word of `reference` is somewhere in `text`, accents and case aside.
pub fn has_words(text: &str, reference: &str) -> bool {
    let (text, wanted) = (slug(text), slug(reference));
    !wanted.is_empty() && wanted.split('-').all(|word| text.contains(word))
}

/// The arguments with the numbers of `keys`, alone or in a list, as text: a model sends positions as
/// numbers.
pub fn spelled(arguments: &Value, keys: &[&str]) -> Value {
    fn spell(value: &mut Value) {
        match value {
            Value::Number(number) => *value = Value::String(number.to_string()),
            Value::Array(items) => items.iter_mut().for_each(spell),
            _ => {}
        }
    }
    let mut arguments = arguments.clone();
    for key in keys {
        if let Some(value) = arguments.get_mut(key) {
            spell(value);
        }
    }
    arguments
}

/// The most candidates a reply lists.
const LISTED: usize = 30;

/// `a, b, c`, cut at a bound, or "(none)".
pub fn listed(items: impl IntoIterator<Item = String>) -> String {
    let mut items: Vec<String> = items.into_iter().take(LISTED + 1).collect();
    if items.is_empty() {
        return laravel::lang::get!("(none)");
    }
    if items.len() > LISTED {
        items[LISTED] = "…".to_owned();
    }
    items.join(", ")
}

#[cfg(test)]
mod tests {
    use super::{Found, find};

    fn found(reference: &str) -> Found<'static, (&'static str, &'static str)> {
        const ITEMS: &[(&str, &str)] = &[
            ("Web pública", "web-publica-x1"),
            ("Web interna", "web-interna-x2"),
            ("日本", ""),
            ("Pagos", "pagos-a"),
            ("pagos", "pagos-b"),
        ];
        find(ITEMS, reference, |item| item.0, |item| item.1)
    }

    #[test]
    fn a_slug_and_an_exact_name_win_over_words() {
        assert_eq!(found("WEB-INTERNA-X2"), Found::One(&("Web interna", "web-interna-x2")));
        assert_eq!(found(" web  publica "), Found::One(&("Web pública", "web-publica-x1")));
        assert_eq!(found("日本"), Found::One(&("日本", "")));
        assert_eq!(found("interna"), Found::ByWords(&("Web interna", "web-interna-x2")));
    }

    #[test]
    fn what_fits_several_or_none_is_not_chosen() {
        assert!(matches!(found("web"), Found::Several(both) if both.len() == 2));
        assert!(matches!(found("Pagos"), Found::Several(both) if both.len() == 2));
        for reference in ["", "  ", "—", "nada"] {
            assert_eq!(found(reference), Found::Nothing, "{reference}");
        }
    }
}
