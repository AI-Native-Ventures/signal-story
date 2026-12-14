//! Tests for the phone number filter.

use super::*;

#[test]
fn phone_strip_cases() {
    for written in [
        "082 555 0171",
        "0825550171",
        "082-555-0171",
        "+27 82 555 0171",
        "0027825550171",
    ] {
        assert_eq!(strip(written), HIDDEN, "{written}");
        assert_eq!(
            strip(&format!("Call me on {written} today")),
            format!("Call me on {HIDDEN} today"),
            "{written}"
        );
        assert!(has_number(written), "{written}");
    }
}

#[test]
fn phone_other_ways_of_writing_a_number_are_found() {
    for written in [
        "+27825550171",
        "27825550171",
        "+27 (0)82 555 0171",
        "+27 082 555 0171",
        "082.555.0171",
        "(082) 555 0171",
        "0027 82 555 0171",
        "011 555 0171",
        "+27-82-555-0171",
    ] {
        assert_eq!(strip(written), HIDDEN, "{written}");
    }
}

#[test]
fn phone_money_dates_and_years_are_untouched() {
    for text in [
        "R1,500",
        "10 December",
        "2026",
        "R1,500 a month from 10 December 2026",
        "It costs R500.00 or R1 500",
        "27 December 2026",
        "2026-12-27",
        "27-12-2026",
        "Call me at 14:00 on 12/12/2026",
        "I have 3 shops and 12 staff",
        "R 150 000",
        "version 0.9",
    ] {
        assert_eq!(strip(text), text, "{text}");
        assert!(!has_number(text), "{text}");
    }
}

#[test]
fn phone_text_around_a_number_is_kept() {
    assert_eq!(
        strip("Hi, it is 082 555 0171, thanks!"),
        format!("Hi, it is {HIDDEN}, thanks!")
    );
    assert_eq!(
        strip("0825550171 or 083 555 0172"),
        format!("{HIDDEN} or {HIDDEN}")
    );
    assert_eq!(
        strip("wa.me/27825550171?text=hi"),
        format!("wa.me/{HIDDEN}?text=hi")
    );
    assert_eq!(strip(""), "");
    assert_eq!(strip("no number here"), "no number here");
}

#[test]
fn phone_a_longer_run_of_digits_is_hidden_whole() {
    assert_eq!(strip("08255501719"), HIDDEN);
    assert_eq!(strip("0825550171999"), HIDDEN);
    // The tail of a longer figure is not a number of its own.
    assert_eq!(strip("R10825550171"), "R10825550171");
}

#[test]
fn phone_a_number_that_is_too_short_or_not_south_african_stays() {
    for text in ["082 555", "+44 20 7946 0958", "+1 202 555 0171", "555 0171"] {
        assert_eq!(strip(text), text, "{text}");
    }
}

#[test]
fn phone_multibyte_text_does_not_break_the_scan() {
    assert_eq!(
        strip("Molo! Ndifuna 082 555 0171 \u{1F60A} enkosi"),
        format!("Molo! Ndifuna {HIDDEN} \u{1F60A} enkosi")
    );
}
