//! String helpers PHP took from `Illuminate\Support\Str`, shared by the door and the modules.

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
