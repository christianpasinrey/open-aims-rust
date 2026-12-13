//! PHP's `strnatcmp` (`ext/standard/strnatcmp.c`, `strnatcmp_ex` case-sensitive): the order the
//! Graphs section sorts owner identifiers by (`ENG-9` before `ENG-10`).
//!
//! Bytes, as PHP compares them. Leading zeros are skipped only at the very start of each string;
//! runs of whitespace are skipped before each comparison; two runs of digits compare as numbers
//! (the longer run wins, then the first differing digit) unless either starts with `0`, when they
//! compare left-aligned, digit by digit. Linear in the strings' lengths.

use std::cmp::Ordering;

/// PHP's `strnatcmp($a, $b)` as an [`Ordering`].
pub fn strnatcmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.is_empty() || b.is_empty() {
        return a.len().cmp(&b.len());
    }
    // PHP's strings end with a NUL byte that the C code reads past the end.
    let at = |text: &[u8], i: usize| text.get(i).copied().unwrap_or(0);
    let (mut ap, mut bp) = (0, 0);
    let mut leading = true;
    loop {
        let mut ca = at(a, ap);
        let mut cb = at(b, bp);
        if leading {
            while ca == b'0' && ap + 1 < a.len() && a[ap + 1].is_ascii_digit() {
                ap += 1;
                ca = a[ap];
            }
            while cb == b'0' && bp + 1 < b.len() && b[bp + 1].is_ascii_digit() {
                bp += 1;
                cb = b[bp];
            }
            leading = false;
        }
        while is_space(ca) {
            ap += 1;
            ca = at(a, ap);
        }
        while is_space(cb) {
            bp += 1;
            cb = at(b, bp);
        }
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let result = if ca == b'0' || cb == b'0' {
                compare_left(a, &mut ap, b, &mut bp)
            } else {
                compare_right(a, &mut ap, b, &mut bp)
            };
            if result != Ordering::Equal {
                return result;
            }
            match (ap == a.len(), bp == b.len()) {
                (true, true) => return Ordering::Equal,
                (true, false) => return Ordering::Less,
                (false, true) => return Ordering::Greater,
                (false, false) => {
                    ca = a[ap];
                    cb = b[bp];
                }
            }
        }
        match ca.cmp(&cb) {
            Ordering::Equal => {}
            other => return other,
        }
        ap += 1;
        bp += 1;
        match (ap >= a.len(), bp >= b.len()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            (false, false) => {}
        }
    }
}

/// C's `isspace` in the C locale.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn digit_at(text: &[u8], i: usize) -> bool {
    text.get(i).is_some_and(u8::is_ascii_digit)
}

/// Two right-aligned numbers: the longest run wins; with equal lengths, the first differing digit.
fn compare_right(a: &[u8], ap: &mut usize, b: &[u8], bp: &mut usize) -> Ordering {
    let mut bias = Ordering::Equal;
    loop {
        match (digit_at(a, *ap), digit_at(b, *bp)) {
            (false, false) => return bias,
            (false, true) => return Ordering::Less,
            (true, false) => return Ordering::Greater,
            (true, true) => {
                if bias == Ordering::Equal {
                    bias = a[*ap].cmp(&b[*bp]);
                }
            }
        }
        *ap += 1;
        *bp += 1;
    }
}

/// Two left-aligned numbers (a fraction): the first differing digit wins.
fn compare_left(a: &[u8], ap: &mut usize, b: &[u8], bp: &mut usize) -> Ordering {
    loop {
        match (digit_at(a, *ap), digit_at(b, *bp)) {
            (false, false) => return Ordering::Equal,
            (false, true) => return Ordering::Less,
            (true, false) => return Ordering::Greater,
            (true, true) => match a[*ap].cmp(&b[*bp]) {
                Ordering::Equal => {}
                other => return other,
            },
        }
        *ap += 1;
        *bp += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::strnatcmp;

    /// `strnatcmp($a, $b) <=> 0` as PHP 8.4 answered each pair (recorded with the PHP CLI).
    const PHP: &[(&str, &str, i8)] = &[
        ("ENG-9", "ENG-10", -1),
        ("ENG-10", "ENG-9", 1),
        ("ENG-1", "ENG-1", 0),
        ("ENG-01", "ENG-1", -1),
        ("ENG-001", "ENG-01", -1),
        ("a", "b", -1),
        ("", "a", -1),
        ("a", "", 1),
        ("", "", 0),
        ("abc", "abcd", -1),
        ("x2", "x10", -1),
        ("x02", "x1", -1),
        ("x0.5", "x0.25", -1),
        ("1.10", "1.9", 1),
        ("007", "7", 0),
        ("0", "00", 0),
        ("00", "0", 0),
        ("a 1", "a1", 0),
        ("a  1", "a 2", -1),
        (" a", "a", 0),
        ("a ", "a", 1),
        ("a1b", "a1", 1),
        ("10", "9", 1),
        ("9", "10", -1),
        ("1a", "1b", -1),
        ("01a", "1a", 0),
        ("zeta", "10", 1),
        ("12", "121", -1),
        ("121", "12", 1),
        ("A", "a", -1),
        ("ENG-9", "OPS-1", -1),
        ("123", "45", 1),
        ("0123", "45", 1),
        ("00012", "0012", 0),
        ("x10y2", "x10y10", -1),
        ("a\t1", "a 1", 0),
        ("1 2", "12", -1),
        ("0 1", "01", -1),
        ("a0", "a00", -1),
        ("a01", "a001", 1),
        ("99999999999999999999", "100000000000000000000", -1),
        ("1", "1 ", -1),
        ("a b", "ab", 0),
        ("0a", "00a", 0),
        ("002", "01", 1),
        ("00", "000", 0),
        ("0", "0", 0),
        ("web", "10", 1),
        ("5", "web", -1),
        ("a ", "a\t", 0),
        ("  ", " ", 0),
        ("a  ", "a", 1),
        ("x9z", "x09z", 1),
        ("x09z", "x9z", -1),
        ("1.05", "1.5", -1),
        ("v1.2.10", "v1.2.9", 1),
    ];

    #[test]
    fn answers_as_php_on_the_recorded_pairs() {
        for &(a, b, expected) in PHP {
            let expected = match expected {
                -1 => Ordering::Less,
                0 => Ordering::Equal,
                _ => Ordering::Greater,
            };
            assert_eq!(strnatcmp(a, b), expected, "strnatcmp({a:?}, {b:?})");
        }
    }
}
