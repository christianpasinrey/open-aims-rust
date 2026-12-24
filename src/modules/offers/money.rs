/// Euros as typed in Spain, in cents: `500`, `350,50`, `1.200`, `1.200,00`, `1200.50`.
pub fn parse_euros(typed: &str) -> Option<u64> {
    let text: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '€').collect();
    let (whole, cents) = match text.split_once(',') {
        Some((whole, cents)) => (ungrouped(whole)?, cents),
        None => match text.rsplit_once('.') {
            // A dot is the decimal mark unless it groups thousands.
            Some((whole, cents)) if cents.len() <= 2 => (whole.to_owned(), cents),
            Some(_) => (ungrouped(&text)?, "00"),
            None => (text, "00"),
        },
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !digits(&whole) || whole.len() > 9 || !digits(cents) || cents.len() > 2 {
        return None;
    }
    let tens = if cents.len() == 1 { 10 } else { 1 };
    Some(whole.parse::<u64>().ok()? * 100 + cents.parse::<u64>().ok()? * tens)
}

/// `1.200` without its dots, when they group thousands.
fn ungrouped(text: &str) -> Option<String> {
    let mut groups = text.split('.');
    let first = groups.next()?;
    let rest: Vec<&str> = groups.collect();
    if !rest.is_empty() && (first.is_empty() || first.len() > 3 || rest.iter().any(|group| group.len() != 3)) {
        return None;
    }
    Some(text.replace('.', ""))
}

/// `1.200,50 €`
pub fn format_euros(cents: u64) -> String {
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    format!("{grouped},{:02} €", cents % 100)
}

/// `1.200 €`, `1.200,50 €`: as said aloud, without cents when there are none.
pub fn spoken_euros(cents: u64) -> String {
    format_euros(cents).replace(",00", "")
}

#[cfg(test)]
mod tests {
    use super::{format_euros, parse_euros};

    #[test]
    fn reads_euros_as_typed_in_spain() {
        for (typed, cents) in [
            ("500", Some(50_000)),
            ("350,50", Some(35_050)),
            ("350,5", Some(35_050)),
            ("1.200", Some(120_000)),
            ("1.200,00 €", Some(120_000)),
            ("1200.50", Some(120_050)),
            ("12.345.678", Some(1_234_567_800)),
            ("0", Some(0)),
            ("", None),
            ("-5", None),
            ("1,234", None),
            ("12.34,5", None),
            ("1.2000", None),
            ("mucho", None),
            ("1234567890", None),
        ] {
            assert_eq!(parse_euros(typed), cents, "{typed}");
        }
    }

    #[test]
    fn writes_them_grouped() {
        assert_eq!(format_euros(5), "0,05 €");
        assert_eq!(format_euros(120_050), "1.200,50 €");
        assert_eq!(format_euros(1_234_567_800), "12.345.678,00 €");
    }
}
