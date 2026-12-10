//! The number filter: no phone number of an owner reaches an entrepreneur.
//!
//! [`strip_numbers`] replaces every run of nine or more digits, written with spaces, dashes,
//! dots or brackets in between ("082 555 0142", "+27 (82) 555-0142", "0825550142"), with
//! [`NUMBER_HIDDEN`]. It is a pure function over text: the server runs it over every message body
//! an entrepreneur is shown (and Phase 5 runs it again on what an entrepreneur sends).
//!
//! It is deliberately blunt. Any nine digits in a row hide, even when the text was not a phone
//! number (an invoice number): a missed number is a leak, a hidden invoice number is a nuisance.
//! Numbers written out in words are not caught, and no filter can promise they would be.

/// What a hidden number is replaced with.
pub const NUMBER_HIDDEN: &str = "[number hidden]";

/// Digits that count towards the nine: ASCII, plus the digit sets people type on a phone
/// (fullwidth, Arabic-Indic, extended Arabic-Indic), so a number is not hidden by a script change.
fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
        || ('\u{ff10}'..='\u{ff19}').contains(&c)
        || ('\u{0660}'..='\u{0669}').contains(&c)
        || ('\u{06f0}'..='\u{06f9}').contains(&c)
}

/// What may sit between the digits of one number: every kind of space and line break (NBSP, thin,
/// figure and narrow spaces, newlines), a slash, and every dash a keyboard or a spreadsheet makes
/// (hyphen, the Unicode hyphens, en dash, em dash, horizontal bar, minus sign, fullwidth hyphen),
/// plus dots and brackets.
fn is_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '/' | '.' | '(' | ')' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{ff0d}'
        )
}

/// Fewest digits in a run that is hidden.
pub const MIN_HIDDEN_DIGITS: usize = 9;

/// `text` with every run of [`MIN_HIDDEN_DIGITS`] or more digits (spaces, dashes, dots and
/// brackets allowed between them, a leading `+` kept with the number) replaced by
/// [`NUMBER_HIDDEN`]. Everything else is kept exactly.
pub fn strip_numbers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // A run starts at a digit, or at a `+` or `(` right before one.
        let starts = is_digit(c)
            || ((c == '+' || c == '(') && chars.get(i + 1).is_some_and(|n| is_digit(*n)));
        if !starts {
            out.push(c);
            i += 1;
            continue;
        }
        // Extend over digits and separators, remembering where the last digit was.
        let mut end = i;
        let mut digits = 0;
        let mut j = i;
        while j < chars.len() {
            let d = chars[j];
            if is_digit(d) {
                digits += 1;
                end = j;
            } else if !(is_separator(d) || (j == i && (d == '+' || d == '('))) {
                break;
            }
            j += 1;
        }
        if digits >= MIN_HIDDEN_DIGITS {
            out.push_str(NUMBER_HIDDEN);
        } else {
            // Not a number: keep the run as written.
            out.extend(&chars[i..=end]);
        }
        i = end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_the_ways_a_number_is_written() {
        for written in [
            "0825550142",
            "082 555 0142",
            "082-555-0142",
            "082.555.0142",
            "+27825550142",
            "+27 82 555 0142",
            "+27 (82) 555-0142",
            "(082) 555 0142",
            "27825550142",
            "0 8 2 5 5 5 0 1 4 2",
            "082\u{a0}555\u{a0}0142",
            "\u{ff10}\u{ff18}\u{ff12}\u{ff15}\u{ff15}\u{ff15}\u{ff10}\u{ff11}\u{ff14}\u{ff12}",
            "123456789",
            "082/555/0142",
            "082\n555\n0142",
            "082\r\n555\r\n0142",
            "082\u{2014}555\u{2014}0142",
            "082\u{2015}555\u{2015}0142",
            "082\u{2212}555\u{2212}0142",
            "082\u{ff0d}555\u{ff0d}0142",
            "082\u{2007}555\u{2007}0142",
            "082\u{2009}555\u{2009}0142",
            "082\u{2013}555\u{2013}0142",
        ] {
            assert_eq!(strip_numbers(written), NUMBER_HIDDEN, "{written}");
        }
    }

    #[test]
    fn the_brief_example_hides_both_numbers_and_keeps_the_words() {
        assert_eq!(
            strip_numbers("Call me on 082 555 0142 or 0825550142"),
            "Call me on [number hidden] or [number hidden]"
        );
    }

    #[test]
    fn short_runs_and_ordinary_numbers_stay() {
        for kept in [
            "I have 3 people and 12 chairs",
            "Quote R2500 for 8 weeks",
            "Open 08:00 to 18:00",
            "Order 12345678",
            "In 2026-12-09 at 10:30",
            "",
            "no digits here at all",
        ] {
            assert_eq!(strip_numbers(kept), kept, "{kept}");
        }
    }

    #[test]
    fn punctuation_around_a_number_stays() {
        assert_eq!(
            strip_numbers("(call 0825550142.) Thanks, +27825550142!"),
            "(call [number hidden].) Thanks, [number hidden]!"
        );
        assert_eq!(strip_numbers("a+27825550142"), "a[number hidden]");
        // A comma ends a number: two numbers in a list stay two.
        assert_eq!(
            strip_numbers("0825550142, 0825550143"),
            "[number hidden], [number hidden]"
        );
    }

    #[test]
    fn a_lone_plus_or_bracket_is_not_swallowed() {
        assert_eq!(strip_numbers("1 + 1 = 2 (ok)"), "1 + 1 = 2 (ok)");
        assert_eq!(strip_numbers("+ 0825550142"), "+ [number hidden]");
    }

    #[test]
    fn text_with_other_characters_survives_intact() {
        let text = "Ngiyabonga \u{1F44D} baba, call 0825550142 ngo-5";
        assert_eq!(
            strip_numbers(text),
            "Ngiyabonga \u{1F44D} baba, call [number hidden] ngo-5"
        );
    }

    #[test]
    fn no_text_leaves_nine_digits_behind() {
        // Whatever the separators, no output holds nine digits in a row (ignoring separators).
        for text in [
            "0825550142 0825550143 0825550144",
            "x 0 8 2 5 5 5 0 1 4 2 y",
            "82555 0142 and 8255 50142",
        ] {
            let out = strip_numbers(text);
            let mut run = 0;
            for c in out.chars() {
                if is_digit(c) {
                    run += 1;
                    assert!(run < MIN_HIDDEN_DIGITS, "{text} -> {out}");
                } else if !is_separator(c) {
                    run = 0;
                }
            }
        }
    }
}
