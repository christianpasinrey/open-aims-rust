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

/// Below this magnitude PHP writes a whole float without an exponent (`serialize_precision = -1`
/// prints up to 17 digits before switching to `1.0e+17`).
const PHP_WHOLE_FLOAT_BELOW: f64 = 1e17;

/// A float the way PHP's `json_encode` writes it without `JSON_PRESERVE_ZERO_FRACTION` (decision
/// D56, fixture `p3-1-core-numbers.json`): a whole number below 1e17 is an integer token of its
/// shortest round-trip digits (`3`, `2000000000000000`, `9007199254741000`), anything else a float
/// (`1.0e+17`, `2.5`), which a client reads as the same number.
pub fn php_number(value: f64) -> serde_json::Value {
    if value.fract() == 0.0 && value.abs() < PHP_WHOLE_FLOAT_BELOW {
        // Rust's `Display` writes the shortest digits that round-trip, padded with zeros, as PHP does.
        if let Ok(whole) = value.to_string().parse::<i64>() {
            return serde_json::json!(whole);
        }
    }
    serde_json::json!(value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::php_number;

    /// The tokens PHP wrote (`p3-1-core-numbers.json`) and the edges around its 1e17 switch.
    #[test]
    fn php_number_writes_what_php_writes() {
        assert_eq!(php_number(3.0), json!(3));
        assert_eq!(php_number(-4.0), json!(-4));
        assert_eq!(php_number(2.5), json!(2.5));
        assert_eq!(php_number(1e15), json!(1_000_000_000_000_000_i64));
        assert_eq!(php_number(2e15), json!(2_000_000_000_000_000_i64));
        assert_eq!(php_number(9_007_199_254_741_000.0), json!(9_007_199_254_741_000_i64));
        assert_eq!(php_number(9_007_199_254_740_993.0), json!(9_007_199_254_740_992_i64));
        // Not exactly representable: PHP prints the shortest digits, `99999999999999980`.
        assert_eq!(php_number(99_999_999_999_999_984.0), json!(99_999_999_999_999_980_i64));
        assert_eq!(php_number(1e17), json!(1e17));
        assert!(php_number(1e17).is_f64());
        // Known difference, recorded (review 3.1 N1): PHP writes `-0` for negative zero, this
        // writes `0`. A client can store it (`-0` passes `numeric|min:0`); both read as zero.
        assert_eq!(php_number(-0.0), json!(0));
    }
}
