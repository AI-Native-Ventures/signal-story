//! South African cell number normaliser.
//!
//! This decides who gets messaged, so it is strict: a number that is not
//! clearly a South African mobile is refused rather than guessed at.

/// Why a number was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PhoneError {
    /// Nothing but whitespace.
    #[error("the number is empty")]
    Empty,
    /// A character that is not a digit, a leading plus, or a spacer.
    #[error("the number has a character that is not a digit")]
    NonDigit,
    /// Fewer digits than a South African cell number has.
    #[error("the number is too short")]
    TooShort,
    /// More digits than a South African cell number has.
    #[error("the number is too long")]
    TooLong,
    /// Right length, but a landline or a non-geographic number.
    #[error("the number is not a cell number")]
    NotMobile,
    /// Written with another country code.
    #[error("the number is not a South African number")]
    NotSouthAfrican,
}

/// Turn what a person typed into `+27` and nine digits.
///
/// Accepts `+27`, `27`, `0027` and `0` prefixes, with spaces, dashes and
/// brackets in between, and a trailing or leading blank. Refuses landlines,
/// non-geographic numbers, wrong lengths, other country codes and anything
/// with a character that is not a digit.
pub fn normalise_za_cell(s: &str) -> Result<String, PhoneError> {
    let s = s.trim();
    if s.is_empty() {
        return Err(PhoneError::Empty);
    }

    // Keep the digits. A plus is allowed only as the very first character;
    // blanks, dashes and brackets are spacers; anything else is refused.
    let mut digits = String::with_capacity(s.len());
    let mut plus = false;
    for (i, c) in s.char_indices() {
        match c {
            '0'..='9' => digits.push(c),
            '+' if i == 0 => plus = true,
            '-' | '(' | ')' | '[' | ']' => {}
            c if c.is_whitespace() => {}
            _ => return Err(PhoneError::NonDigit),
        }
    }

    // Find the digits after the country code. `international` forms may carry
    // the trunk zero in brackets, as in +27 (0)82 555 0142.
    let (national, international) = if plus {
        match digits.strip_prefix("27") {
            Some(rest) => (rest, true),
            None if "27".starts_with(digits.as_str()) => return Err(PhoneError::TooShort),
            None => return Err(PhoneError::NotSouthAfrican),
        }
    } else if let Some(rest) = digits.strip_prefix("0027") {
        (rest, true)
    } else if digits.starts_with("00") {
        return Err(if digits.len() == 2 {
            PhoneError::TooShort
        } else {
            PhoneError::NotSouthAfrican
        });
    } else if let Some(rest) = digits.strip_prefix('0') {
        (rest, false)
    } else if let Some(rest) = digits.strip_prefix("27") {
        (rest, true)
    } else if digits.len() < 10 {
        // Includes nine digits with no 0 or 27 in front: not guessed at.
        return Err(PhoneError::TooShort);
    } else {
        return Err(PhoneError::NotSouthAfrican);
    };

    let national = match national.strip_prefix('0') {
        Some(rest) if international && national.len() == 10 => rest,
        _ => national,
    };

    if national.len() < 9 {
        return Err(PhoneError::TooShort);
    }
    if national.len() > 9 {
        return Err(PhoneError::TooLong);
    }

    // Cell ranges: 06x, 07x and 081 to 085. The rest (landlines, 080, 086,
    // 087, 088, 089) are not cells. The brief gives no list of prefixes, so
    // this is the implementer's reading of the national numbering plan. 085 is
    // the least certain and stays on purpose: a wrongly accepted number only
    // costs one undeliverable send (Graph error 131026, no retry), while a
    // wrongly refused number means a paying owner never gets a notice.
    let mut chars = national.chars();
    let is_cell = matches!(
        (chars.next(), chars.next()),
        (Some('6' | '7'), _) | (Some('8'), Some('1'..='5'))
    );
    if !is_cell {
        return Err(PhoneError::NotMobile);
    }

    Ok(format!("+27{national}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_forms_all_give_the_same_number() {
        let ok = [
            "082 555 0142",
            "0825550142",
            "+27 82 555 0142",
            "27825550142",
            "+27825550142",
            "27 82 555 0142",
            "  082 555 0142  ",
            "\t082 555 0142\n",
            "082-555-0142",
            "(082) 555 0142",
            "(082)555-0142",
            "[082] 555 0142",
            "+27-82-555-0142",
            "+27 (0)82 555 0142",
            "+27 0 82 555 0142",
            "0027 82 555 0142",
            "0027825550142",
            "082\u{a0}555\u{a0}0142",
            "270825550142",
        ];
        for input in ok {
            assert_eq!(
                normalise_za_cell(input).as_deref(),
                Ok("+27825550142"),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn every_mobile_range_is_accepted() {
        let ok = [
            ("060 555 0142", "+27605550142"),
            ("069 555 0142", "+27695550142"),
            ("071 555 0142", "+27715550142"),
            ("079 555 0142", "+27795550142"),
            ("081 555 0142", "+27815550142"),
            ("083 555 0142", "+27835550142"),
            ("084 555 0142", "+27845550142"),
            ("085 555 0142", "+27855550142"),
        ];
        for (input, want) in ok {
            assert_eq!(
                normalise_za_cell(input).as_deref(),
                Ok(want),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn landlines_and_service_numbers_are_not_cells() {
        let refused = [
            "011 555 0142",
            "0115550142",
            "+27 11 555 0142",
            "27115550142",
            "021 555 0142",
            "+27 21 555 0142",
            "010 555 0142",
            "012 555 0142",
            "031 555 0142",
            "0800 555 014",
            "0861 555 014",
            "087 555 0142",
            "088 555 0142",
            "089 555 0142",
            "050 555 0142",
        ];
        for input in refused {
            assert_eq!(
                normalise_za_cell(input),
                Err(PhoneError::NotMobile),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn too_short_is_refused() {
        let refused = [
            "12345",
            "0",
            "082",
            "082 555 014",
            "08255501",
            "+27 82 555 014",
            "2782555014",
            "+27",
            "+2",
            "+",
            "00",
            // Nine digits with no 0 or 27 in front is not guessed at.
            "825550142",
            "82 555 0142",
        ];
        for input in refused {
            assert_eq!(
                normalise_za_cell(input),
                Err(PhoneError::TooShort),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn too_long_is_refused() {
        let refused = [
            "082 555 01422",
            "08255501422",
            "+27 82 555 01422",
            "278255501422",
            "0027 82 555 01422",
            "+27 0 82 555 01422",
        ];
        for input in refused {
            assert_eq!(
                normalise_za_cell(input),
                Err(PhoneError::TooLong),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn empty_is_refused() {
        for input in ["", " ", "   \t\n"] {
            assert_eq!(
                normalise_za_cell(input),
                Err(PhoneError::Empty),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn non_digits_are_refused() {
        let refused = [
            "082 555 O142",
            "082 555 0142 ext 5",
            "082-555-0142x",
            "+27+825550142",
            "27+825550142",
            "082+5550142",
            "082*555*0142",
            "tel:0825550142",
            "+27 82 555 0142!",
            "eighty two",
            "082 555 0142, 083 555 0142",
            "082/555/0142",
            "082.555.0142",
            "\u{0668}\u{0662}5550142",
        ];
        for input in refused {
            assert_eq!(
                normalise_za_cell(input),
                Err(PhoneError::NonDigit),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn other_country_codes_are_refused() {
        let refused = [
            "+44 7700 900123",
            "+447700900123",
            "00447700900123",
            "0044 7700 900123",
            "447700900123",
            "+1 415 555 0100",
            "14155550100",
            "+234 802 555 0142",
            "+264 81 555 0142",
            "+258 82 555 0142",
        ];
        for input in refused {
            assert_eq!(
                normalise_za_cell(input),
                Err(PhoneError::NotSouthAfrican),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn the_output_is_always_plus_27_and_nine_digits() {
        for input in ["082 555 0142", "+27 71 555 0142", "27605550142"] {
            let out = normalise_za_cell(input).expect("valid");
            assert_eq!(out.len(), 12);
            assert!(out.starts_with("+27"));
            assert!(out[1..].chars().all(|c| c.is_ascii_digit()));
        }
    }

    #[test]
    fn normalising_twice_changes_nothing() {
        let once = normalise_za_cell("082 555 0142").expect("valid");
        assert_eq!(normalise_za_cell(&once).as_deref(), Ok(once.as_str()));
    }

    #[test]
    fn errors_have_plain_words() {
        let all = [
            PhoneError::Empty,
            PhoneError::NonDigit,
            PhoneError::TooShort,
            PhoneError::TooLong,
            PhoneError::NotMobile,
            PhoneError::NotSouthAfrican,
        ];
        for e in all {
            let text = e.to_string();
            assert!(!text.is_empty());
            assert!(!text.contains('\u{2014}'));
        }
    }
}
