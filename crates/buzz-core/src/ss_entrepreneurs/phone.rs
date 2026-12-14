//! Phone number stripping: an entrepreneur never sees an owner's number in a chat (Task 32).
//!
//! The one place a number is shown to an entrepreneur is the call button of a business that is
//! theirs. Everything else that reaches them, a chat message from the owner or what they type
//! themselves, goes through [`strip`], which turns any South African number into
//! [`HIDDEN`]. Pure: no database, no clock, no I/O.
//!
//! A South African number is written four ways, and all four are found with or without spaces,
//! dashes, dots or brackets between the digit groups:
//!
//! * national: `0` and nine more digits (`082 555 0171`, `0825550171`, `082-555-0171`);
//! * international: `+27` or `27` and nine digits, with an optional trunk `0` after the country
//!   code (`+27 82 555 0171`, `+27 (0)82 555 0171`);
//! * dialling prefix: `0027` and nine digits (`0027825550171`).
//!
//! Money, dates and years are left alone: a number must start with `0`, `27`, `+27` or `0027`, at
//! the start of a run of digits, and have the digits of a whole number. The text around a number is
//! kept as it was. A run of digits that goes on past the digits of a number is hidden whole, so a
//! number with a stray extra digit does not leak its first ten.

/// What a stripped number is replaced with.
pub const HIDDEN: &str = "[number hidden]";

/// The most characters between two digit groups of one number ("(0)" is the longest at three).
const MAX_GAP: usize = 3;

/// The most digits one number can have (`0027` and nine digits).
const MAX_DIGITS: usize = 13;

fn is_gap(c: char) -> bool {
    matches!(
        c,
        ' ' | '-' | '.' | '(' | ')' | '\u{a0}' | '\u{2010}'..='\u{2015}'
    )
}

/// The digits of the number that starts at `start`, with the index after the last one, when a
/// South African number starts there.
fn number_at(chars: &[char], start: usize) -> Option<usize> {
    let mut at = start;
    let plus = chars.get(at) == Some(&'+');
    if plus {
        at += 1;
    }
    // Collect digits (with where each one ends), allowing short gaps between them.
    let mut digits: Vec<(char, usize)> = Vec::with_capacity(MAX_DIGITS + 1);
    let mut gap = 0;
    while let Some(&c) = chars.get(at) {
        if c.is_ascii_digit() {
            if digits.len() > MAX_DIGITS {
                break;
            }
            digits.push((c, at + 1));
            gap = 0;
        } else if is_gap(c) && !digits.is_empty() {
            gap += 1;
            if gap > MAX_GAP {
                break;
            }
        } else {
            break;
        }
        at += 1;
    }
    let text: String = digits.iter().map(|(c, _)| *c).collect();
    let needed = needed_digits(&text, plus)?;
    let end = digits.get(needed - 1)?.1;
    // Whatever digits follow straight on belong to the same run: hide them with it.
    let mut end = end;
    while chars.get(end).is_some_and(char::is_ascii_digit) {
        end += 1;
    }
    Some(end)
}

/// How many of `digits` make a South African number, when they start with one.
fn needed_digits(digits: &str, plus: bool) -> Option<usize> {
    let b = digits.as_bytes();
    let nine_after = |prefix: usize| {
        b.len() >= prefix + 9
            && b[prefix..prefix + 9].iter().all(u8::is_ascii_digit)
            && b[prefix] != b'0'
    };
    if !plus && digits.starts_with("0027") {
        return nine_after(4).then_some(13);
    }
    if digits.starts_with("27") {
        // "+27 (0)82 ..." and "+27 082 ..." keep a trunk zero after the country code.
        if b.get(2) == Some(&b'0') {
            return (plus && nine_after(3)).then_some(12);
        }
        return nine_after(2).then_some(11);
    }
    if !plus && digits.starts_with('0') {
        return nine_after(1).then_some(10);
    }
    None
}

/// Where a number starts: not straight after another digit, so the tail of a longer figure is
/// never read as a number of its own.
fn can_start(chars: &[char], at: usize) -> bool {
    let c = chars[at];
    if !(c.is_ascii_digit() || c == '+') {
        return false;
    }
    at == 0 || !chars[at - 1].is_ascii_digit()
}

/// The text with every South African phone number replaced by [`HIDDEN`].
pub fn strip(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while at < chars.len() {
        // "(082) 555 0171": the bracket that opens the area code goes with the number.
        if chars[at] == '(' && chars.get(at + 1).is_some_and(char::is_ascii_digit) {
            if let Some(end) =
                number_at(&chars, at + 1).filter(|end| chars[at + 1..*end].contains(&')'))
            {
                out.push_str(HIDDEN);
                at = end;
                continue;
            }
        }
        if can_start(&chars, at) {
            if let Some(end) = number_at(&chars, at) {
                out.push_str(HIDDEN);
                at = end;
                continue;
            }
        }
        out.push(chars[at]);
        at += 1;
    }
    out
}

/// Whether the text holds a South African phone number.
pub fn has_number(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len()).any(|at| can_start(&chars, at) && number_at(&chars, at).is_some())
}

#[cfg(test)]
#[path = "phone_tests.rs"]
mod tests;
