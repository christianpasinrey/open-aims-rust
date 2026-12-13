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

/// A stable insertion sort that accepts any comparator, total or not: [`strnatcmp`] is not a total
/// order (see the tests), and `slice::sort_by` may panic on one since Rust 1.81. Each element moves
/// left past the elements that compare `Greater` than it, so equal elements keep their order, the
/// result is the one a stable sort gives whenever the comparator is a total order, and for any
/// comparator it is deterministic for a given input. Quadratic: for lists capped small (the owner
/// list holds at most 500 graphs).
pub fn insertion_sort_by<T>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && compare(&items[j - 1], &items[j]) == Ordering::Greater {
            items.swap(j - 1, j);
            j -= 1;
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

    use super::{insertion_sort_by, strnatcmp};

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

    /// The alphabet of the security scan's question: digits with and without leading zeros,
    /// spaces, letters of both cases, `-` and `.`.
    const ALPHABET: [char; 8] = ['0', '1', '9', ' ', 'a', 'A', '-', '.'];

    /// Every string of at most `len` characters of [`ALPHABET`].
    fn strings(len: usize) -> Vec<String> {
        let mut all = vec![String::new()];
        let mut last = vec![String::new()];
        for _ in 0..len {
            last = last
                .iter()
                .flat_map(|prefix| ALPHABET.iter().map(move |c| format!("{prefix}{c}")))
                .collect();
            all.extend(last.iter().cloned());
        }
        all
    }

    /// `a <= b <= c` but not `a <= c`, or `a == b == c` but not `a == c`.
    fn breaks_transitivity(ab: Ordering, bc: Ordering, ac: Ordering) -> bool {
        ab != Ordering::Greater
            && bc != Ordering::Greater
            && (ac == Ordering::Greater || (ab == Ordering::Equal && bc == Ordering::Equal && ac != Ordering::Equal))
    }

    /// Security scan (Task 4.6): is this port a total order? Exhaustively over every string of at
    /// most 3 characters of [`ALPHABET`] (585 strings: every pair for antisymmetry, every triple
    /// for transitivity), the comparison is antisymmetric and transitive. The sort does not rely on
    /// it ([`insertion_sort_by`]).
    #[test]
    fn is_antisymmetric_and_transitive_on_every_short_string() {
        let short = strings(3);
        let n = short.len();
        let order: Vec<Ordering> = short
            .iter()
            .flat_map(|a| short.iter().map(move |b| strnatcmp(a, b)))
            .collect();
        for a in 0..n {
            for b in 0..n {
                let ab = order[a * n + b];
                assert_eq!(ab, order[b * n + a].reverse(), "{:?} {:?}", short[a], short[b]);
                if ab == Ordering::Greater {
                    continue;
                }
                for c in 0..n {
                    assert!(
                        !breaks_transitivity(ab, order[b * n + c], order[a * n + c]),
                        "{:?} {:?} {:?}",
                        short[a],
                        short[b],
                        short[c]
                    );
                }
            }
        }
    }

    /// The same question on longer strings: 300,000 chains of up to 8 characters where each string
    /// is one or two edits of the one before (near neighbours, where natural order is delicate),
    /// with tab and NUL in the alphabet as well (PHP's C code reads the NUL past the end).
    #[test]
    fn no_intransitive_chain_among_near_neighbours() {
        const WIDER: [char; 10] = ['0', '1', '9', ' ', '\t', '\0', 'a', 'A', '-', '.'];
        let seed = std::cell::Cell::new(0x2545_f491_4f6c_dd1d_u64);
        let random = || {
            let mut x = seed.get();
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            seed.set(x);
            x as usize
        };
        let mutate = |from: &str| -> String {
            let mut chars: Vec<char> = from.chars().collect();
            for _ in 0..1 + random() % 2 {
                let at = random() % (chars.len() + 1);
                let c = WIDER[random() % WIDER.len()];
                match random() % 3 {
                    0 => chars.insert(at, c),
                    1 if at < chars.len() => chars[at] = c,
                    _ if at < chars.len() => {
                        chars.remove(at);
                    }
                    _ => chars.push(c),
                }
            }
            chars.into_iter().collect()
        };
        for _ in 0..300_000 {
            let a: String = (0..random() % 7).map(|_| WIDER[random() % WIDER.len()]).collect();
            let b = mutate(&a);
            let c = mutate(&b);
            for (x, y, z) in [
                (&a, &b, &c),
                (&a, &c, &b),
                (&b, &a, &c),
                (&b, &c, &a),
                (&c, &a, &b),
                (&c, &b, &a),
            ] {
                assert_eq!(strnatcmp(x, y), strnatcmp(y, x).reverse(), "{x:?} {y:?}");
                assert!(
                    !breaks_transitivity(strnatcmp(x, y), strnatcmp(y, z), strnatcmp(x, z)),
                    "{x:?} {y:?} {z:?}"
                );
            }
        }
    }

    /// The sort cannot panic on a comparator that is not an order (rock-paper-scissors, a cycle;
    /// and one that alternates its answer), answers the same for the same input, and is a stable
    /// sort on a total order.
    #[test]
    fn the_insertion_sort_tolerates_any_comparator() {
        let beats = |a: &u8, b: &u8| match (a % 3, b % 3) {
            (x, y) if x == y => Ordering::Equal,
            (0, 1) | (1, 2) | (2, 0) => Ordering::Less,
            _ => Ordering::Greater,
        };
        let input: Vec<u8> = (0..200_u32).map(|i| (i * 7 % 11) as u8).collect();
        let mut once = input.clone();
        insertion_sort_by(&mut once, beats);
        let mut again = input.clone();
        insertion_sort_by(&mut again, beats);
        assert_eq!(once, again, "deterministic");
        let mut sorted_once = once.clone();
        sorted_once.sort_unstable();
        let mut sorted_input = input.clone();
        sorted_input.sort_unstable();
        assert_eq!(sorted_once, sorted_input, "a permutation");
        let flip = std::cell::Cell::new(false);
        let mut noisy = input.clone();
        insertion_sort_by(&mut noisy, |_, _| {
            flip.set(!flip.get());
            if flip.get() { Ordering::Greater } else { Ordering::Less }
        });
        assert_eq!(noisy.len(), input.len());

        let mut pairs: Vec<(u8, usize)> = input.iter().copied().zip(0..).collect();
        let mut expected = pairs.clone();
        expected.sort_by_key(|(value, _)| value % 4);
        insertion_sort_by(&mut pairs, |a, b| (a.0 % 4).cmp(&(b.0 % 4)));
        assert_eq!(pairs, expected, "stable, as `sort_by` on a total order");
    }
}
