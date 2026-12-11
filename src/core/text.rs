//! String helpers of PHP (`Illuminate\Support\Str` and the standard library), shared by the door and the modules.

/// Laravel's `Str::slug($title)`, as the port spells it (decision D19): transliterated to ASCII
/// with `deunicode`, where Laravel uses `voku/portable-ascii` (see "Deliberate deviations" in
/// `docs/framework-notes.md`). `@` reads as `at`, the result is lowercased, anything but letters,
/// digits, whitespace and `-`/`_` is dropped, and runs of those separators collapse to one `-`,
/// trimmed.
pub fn slug(title: &str) -> String {
    let ascii = deunicode::deunicode(title).replace('@', "-at-").to_lowercase();
    let kept = ascii
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '_'))
        .collect::<String>();
    kept.split(|c: char| c.is_whitespace() || matches!(c, '-' | '_'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// PHP's `strip_tags($text)` without an allow list, the subset comment snippets need (the inbox page and `inbox-list`): a `<` followed by
/// whitespace is text; otherwise a tag runs to the matching `>` (nested `<` counted, a quoted `>`
/// ignored); `<!-- … -->` and `<!…>` and `<? … ?>` are removed; an unterminated tag swallows the
/// rest. What is not modelled: NUL bytes, PHP's `<?` quote rules beyond the quotes of a tag, and
/// the 8.x special case of `<` at the very end of the input (kept here as text).
pub fn strip_tags(text: &str) -> String {
    #[derive(PartialEq)]
    enum State {
        Text,
        Tag,
        Bang,
        Php,
    }
    let chars: Vec<char> = text.chars().collect();
    let space = |c: Option<&char>| c.is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'));
    let mut out = String::with_capacity(text.len());
    let (mut state, mut depth, mut quote) = (State::Text, 0_u32, None::<char>);
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        match state {
            State::Text => {
                if c == '<' && at + 1 < chars.len() && !space(chars.get(at + 1)) {
                    state = State::Tag;
                    depth = 0;
                    quote = None;
                } else {
                    out.push(c);
                }
            }
            State::Tag => match c {
                '<' if quote.is_none() && !space(chars.get(at + 1)) => depth += 1,
                '>' if depth > 0 => depth -= 1,
                '>' if quote.is_none() => state = State::Text,
                '"' | '\'' if quote.is_none() => quote = Some(c),
                '"' | '\'' if quote == Some(c) => quote = None,
                '!' if at > 0 && chars[at - 1] == '<' => {
                    if chars.get(at + 1) == Some(&'-') && chars.get(at + 2) == Some(&'-') {
                        // `<!-- … -->`: to the closing `-->`, or the end.
                        let rest = &chars[at + 3..];
                        let end = rest.windows(3).position(|w| w == ['-', '-', '>']);
                        at = end.map_or(chars.len(), |end| at + 3 + end + 3);
                        state = State::Text;
                        continue;
                    }
                    state = State::Bang;
                }
                '?' if at > 0 && chars[at - 1] == '<' => state = State::Php,
                _ => {}
            },
            State::Bang => match c {
                '>' if quote.is_none() => state = State::Text,
                '"' | '\'' if quote.is_none() => quote = Some(c),
                '"' | '\'' if quote == Some(c) => quote = None,
                _ => {}
            },
            State::Php => {
                if c == '>' && at > 0 && chars[at - 1] == '?' {
                    state = State::Text;
                }
            }
        }
        at += 1;
    }
    out
}

/// A float the way PHP's `json_encode` writes it without `JSON_PRESERVE_ZERO_FRACTION`: a whole
/// number is an integer (`3`, not `3.0`). `integer_below` is the magnitude from which a whole number
/// stays a float: the issue page and `issues-get` were ported with different values.
#[allow(clippy::cast_possible_truncation)]
pub fn php_number(value: f64, integer_below: f64) -> serde_json::Value {
    if value.fract() == 0.0 && value.abs() < integer_below {
        serde_json::json!(value as i64)
    } else {
        serde_json::json!(value)
    }
}
