//! The PHP string functions the Telegram formatters lean on, to the character: the messages are
//! compared with PHP's byte for byte (`tests/fixtures/php/telegram-format.json`).

use serde_json::Value;

use super::php_width::WIDE;

/// `htmlspecialchars($s, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8')`. A Rust string is valid UTF-8, so
/// there is nothing to substitute.
pub fn e(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            other => out.push(other),
        }
    }
    out
}

/// The characters PHP's `trim`/`rtrim` strip by default.
const PHP_BLANK: &[char] = &[' ', '\n', '\r', '\t', '\u{0B}', '\0'];

/// `trim($s)`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(PHP_BLANK)
}

/// What C's `isspace` answers in PHP's "C" locale.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\r' | '\t' | '\u{0B}' | '\u{0C}')
}

/// `strip_tags($s)` with no allowed tags: PHP's state machine (`php_strip_tags_ex`) for text, tags
/// (quotes hide a `>`, a nested `<` needs its own `>`), `<!-- -->` comments, `<!…>` declarations
/// and `<?…?>` blocks. A `<` before white space is text; an unclosed tag swallows the rest.
pub fn strip_tags(text: &str) -> String {
    #[derive(PartialEq)]
    enum State {
        Text,
        Tag,
        Php,
        Declaration,
        Comment,
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut state = State::Text;
    let mut depth = 0u32;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match state {
            State::Text => {
                if c == '<' && !next.is_some_and(is_space) {
                    state = State::Tag;
                    depth = 0;
                    quote = None;
                    match next {
                        Some('!') => {
                            if chars.get(i + 2) == Some(&'-') && chars.get(i + 3) == Some(&'-') {
                                state = State::Comment;
                                i += 3;
                            } else {
                                state = State::Declaration;
                                i += 1;
                            }
                        }
                        Some('?') => {
                            state = State::Php;
                            i += 1;
                        }
                        _ => {}
                    }
                } else {
                    out.push(c);
                }
            }
            State::Tag => match c {
                '"' | '\'' => match quote {
                    None => quote = Some(c),
                    Some(open) if open == c => quote = None,
                    Some(_) => {}
                },
                '<' if quote.is_none() && !next.is_some_and(is_space) => depth += 1,
                '>' if quote.is_none() => {
                    if depth > 0 {
                        depth -= 1;
                    } else {
                        state = State::Text;
                    }
                }
                _ => {}
            },
            State::Php => {
                if c == '>' && i > 0 && chars[i - 1] == '?' {
                    state = State::Text;
                }
            }
            State::Declaration => {
                if c == '>' {
                    state = State::Text;
                }
            }
            State::Comment => {
                if c == '>' && i >= 2 && chars[i - 1] == '-' && chars[i - 2] == '-' {
                    state = State::Text;
                }
            }
        }
        i += 1;
    }
    out
}

/// Columns `mb_strwidth` counts for one code point: two for East Asian wide and full-width, one for
/// everything else (combining marks and control characters included).
fn width(c: char) -> usize {
    let code = c as u32;
    let wide = WIDE
        .binary_search_by(|&(start, end)| {
            if code < start {
                std::cmp::Ordering::Greater
            } else if code > end {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok();
    if wide { 2 } else { 1 }
}

/// Laravel's `Str::limit($s, $limit)`: by display width (`mb_strwidth`), cut with `mb_strimwidth`,
/// right-trimmed, then `...`.
pub fn str_limit(text: &str, limit: usize) -> String {
    str_limit_end(text, limit, "...")
}

/// `Str::limit($s, $limit, $end)`.
pub fn str_limit_end(text: &str, limit: usize, end_with: &str) -> String {
    if text.chars().map(width).sum::<usize>() <= limit {
        return text.to_owned();
    }
    let mut used = 0;
    let mut end = 0;
    for (index, c) in text.char_indices() {
        used += width(c);
        if used > limit {
            break;
        }
        end = index + c.len_utf8();
    }
    format!("{}{end_with}", text[..end].trim_end_matches(PHP_BLANK))
}

/// `(string) $value` of a decoded JSON scalar; `None` for `null`. An array or an object also gives
/// `None`: PHP raises "Array to string conversion" there, which would fail the write that logged the
/// activity.
pub fn string_of(value: &Value) -> Option<String> {
    match value {
        Value::Null | Value::Array(_) | Value::Object(_) => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(true) => Some("1".to_owned()),
        Value::Bool(false) => Some(String::new()),
        Value::Number(number) => Some(match (number.as_i64(), number.as_u64()) {
            (Some(integer), _) => integer.to_string(),
            (_, Some(integer)) => integer.to_string(),
            _ => float_string(number.as_f64().unwrap_or(0.0)),
        }),
    }
}

/// A float as PHP prints it in the range the app meets: the shortest digits, no trailing `.0`.
fn float_string(value: f64) -> String {
    let text = format!("{value}");
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}

/// `(float) $value` of a decoded JSON value: a number, a string's numeric prefix (`0` without
/// one), a boolean, or whether an array has items.
fn float_of(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(flag) => f64::from(u8::from(*flag)),
        Value::Number(number) => number.as_f64().unwrap_or(0.0),
        Value::String(text) => numeric_prefix(text),
        Value::Array(items) => f64::from(u8::from(!items.is_empty())),
        Value::Object(_) => 1.0,
    }
}

/// The number PHP reads at the start of a string: optional white space and sign, digits with an
/// optional fraction and exponent.
fn numeric_prefix(text: &str) -> f64 {
    let text = text.trim_start_matches([' ', '\t', '\n', '\r', '\u{0B}', '\u{0C}']);
    let bytes = text.as_bytes();
    let mut end = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        end = 1;
    }
    let digits_from = end;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    let mut digits = end - digits_from;
    if bytes.get(end) == Some(&b'.') {
        let mut fraction = end + 1;
        while bytes.get(fraction).is_some_and(u8::is_ascii_digit) {
            fraction += 1;
        }
        digits += fraction - end - 1;
        if digits > 0 {
            end = fraction;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let mut exponent = end + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let exponent_digits = exponent;
        while bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
            exponent += 1;
        }
        if exponent > exponent_digits {
            end = exponent;
        }
    }
    text[..end].parse().unwrap_or(0.0)
}

/// The formatters' `num()`: `rtrim(rtrim(number_format((float) $v, 2, '.', ''), '0'), '.')`, `None`
/// for `null`. PHP rounds the value's shortest decimal form half away from zero (`0.125` is `0.13`,
/// `1000.005` is `1000.01`), which is done here on the digits.
pub fn number(value: &Value) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let value = float_of(value);
    if !value.is_finite() {
        return Some("0".to_owned());
    }
    let text = format!("{}", value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole.bytes().map(|b| b - b'0').collect();
    let mut fraction: Vec<u8> = fraction.bytes().map(|b| b - b'0').collect();
    let round_up = fraction.get(2).is_some_and(|&digit| digit >= 5);
    fraction.resize(2, 0);
    digits.extend(&fraction);
    if round_up {
        let mut index = digits.len();
        loop {
            if index == 0 {
                digits.insert(0, 1);
                break;
            }
            index -= 1;
            if digits[index] == 9 {
                digits[index] = 0;
            } else {
                digits[index] += 1;
                break;
            }
        }
    }
    let split = digits.len() - 2;
    let to_text = |digits: &[u8]| digits.iter().map(|digit| char::from(b'0' + digit)).collect::<String>();
    let whole = to_text(&digits[..split]);
    let fraction = to_text(&digits[split..]);
    let fraction = fraction.trim_end_matches('0');
    let zero = whole.bytes().all(|b| b == b'0') && fraction.is_empty();
    let sign = if value < 0.0 && !zero { "-" } else { "" };
    Some(if fraction.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    })
}
