//! The one canonical spelling of a stop list number (ruling R160).
//!
//! Colony's `normalize_wa_id` only strips a leading `00` or a local leading `0`. It does not drop
//! the trunk zero people write after a country code ("+27 (0)82 555 0144") and it accepts a number
//! that lost its leading zero ("82 555 0144"). Both would be stored as a different number than the
//! one the sender claims messages for, and the owner who asked to stop would keep getting
//! messages. So the stop list does its own normalising, here, and refuses what is not then a full
//! international number. Colony's function and T15's policy are not touched.
//!
//! The canonical form is digits only, no `+`, starting with a country code:
//!
//! * South Africa (27): exactly 11 digits, and the digit after 27 is never 0;
//! * any other country: 10 to 15 digits, the first not 0.
//!
//! The same rule is the table CHECK `ss_stop_list_wa_id_check` (migration 1130), so a plain SQL
//! insert of a bad spelling is refused too.

/// Fewest digits of a full international number outside South Africa.
const MIN_OTHER_DIGITS: usize = 10;
/// Most digits an international number has (E.164).
const MAX_DIGITS: usize = 15;
/// Digits in a full South African number with its country code.
const ZA_DIGITS: usize = 11;

/// Whether `wa_id` is already the canonical spelling.
pub fn is_canonical(wa_id: &str) -> bool {
    let bytes = wa_id.as_bytes();
    if !bytes.iter().all(u8::is_ascii_digit) || bytes.first().is_none_or(|b| *b == b'0') {
        return false;
    }
    if wa_id.starts_with("27") {
        return bytes.len() == ZA_DIGITS && bytes[2] != b'0';
    }
    (MIN_OTHER_DIGITS..=MAX_DIGITS).contains(&bytes.len())
}

/// Characters that only separate the groups of a written number.
fn is_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '.' | '/' | '(' | ')' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{ff0d}'
        )
}

/// The canonical number for any way people write it, or `None` when the text is not a full
/// international number once normalised ("825550144" has no country code, so it is refused and
/// never guessed at).
///
/// * spaces, dashes, dots, slashes, brackets and a "(0)" trunk marker are dropped;
/// * a leading `+` or `00` marks an international number;
/// * a leading `0` otherwise is a South African local number and becomes `27`;
/// * a trunk zero right after `27` is dropped (270825550144 is 27825550144).
pub fn canonical(written: &str) -> Option<String> {
    // The "(0)" trunk marker goes first, while its brackets are still there.
    let compact: String = written.chars().filter(|c| !c.is_whitespace()).collect();
    let compact = compact.replace("(0)", "");
    let stripped: String = compact.chars().filter(|c| !is_separator(*c)).collect();

    let (international, digits) = match stripped.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, stripped.as_str()),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut number = if international {
        digits.to_owned()
    } else if let Some(rest) = digits.strip_prefix("00") {
        rest.to_owned()
    } else if let Some(rest) = digits.strip_prefix('0') {
        format!("27{rest}")
    } else {
        digits.to_owned()
    };
    // The South African trunk zero after the country code.
    if let Some(rest) = number.strip_prefix("270") {
        number = format!("27{rest}");
    }
    is_canonical(&number).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: &str = "27825550144";

    #[test]
    fn every_spelling_of_one_number_is_the_same_number() {
        for written in [
            "27825550144",
            "+27825550144",
            "+27 82 555 0144",
            "+27 (0)82 555 0144",
            "+27 082 555 0144",
            "0027 (0)82 555 0144",
            "0027825550144",
            "00 27 82 555 0144",
            "0825550144",
            "082 555 0144",
            "082-555-0144",
            "082/555/0144",
            "082.555.0144",
            "(082) 555 0144",
            "+27-82-555-0144",
            "270825550144",
            "  +27\u{a0}82\u{a0}555\u{a0}0144 ",
            "+27\u{2013}82\u{2013}555\u{2013}0144",
        ] {
            assert_eq!(canonical(written).as_deref(), Some(REAL), "{written}");
        }
    }

    #[test]
    fn what_is_not_a_full_number_is_refused() {
        for written in [
            "",
            " ",
            "+",
            "825550144",
            "82 555 0144",
            "0",
            "012345678",
            "08255501440",
            "2782555014",
            "27 0 825550144 5",
            "+27 0082 555 0144",
            "abc",
            "+27 82 555 014x",
            "0825550144 ext 5",
            "++27825550144",
            "(0)82 555 0144",
        ] {
            assert_eq!(canonical(written), None, "{written}");
        }
    }

    #[test]
    fn other_countries_keep_their_numbers() {
        assert_eq!(
            canonical("+44 7911 123456").as_deref(),
            Some("447911123456")
        );
        assert_eq!(
            canonical("0044 7911 123456").as_deref(),
            Some("447911123456")
        );
        assert_eq!(
            canonical("+1 (415) 555-2671").as_deref(),
            Some("14155552671")
        );
        // Too short to be a full number outside South Africa.
        assert_eq!(canonical("+44 7911 123"), None);
        // Longer than E.164 allows.
        assert_eq!(canonical("+1234567890123456"), None);
    }

    #[test]
    fn canonical_is_a_fixed_point_and_is_canonical_agrees() {
        for n in [REAL, "447911123456", "14155552671"] {
            assert!(is_canonical(n), "{n}");
            assert_eq!(canonical(n).as_deref(), Some(n));
        }
        for n in [
            "270825550144",
            "825550144",
            "0825550144",
            "+27825550144",
            "",
            "27 825550144",
        ] {
            assert!(!is_canonical(n), "{n}");
        }
    }
}
