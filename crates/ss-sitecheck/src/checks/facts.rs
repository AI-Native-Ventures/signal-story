//! Judge the contact facts and the name against what the pages said.

use super::html::{normalize_name, Summary};
use super::Sink;
use crate::{BusinessFacts, Code};

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

/// The number without its country code or trunk zero, so every way of writing
/// one South African number gives the same key:
/// `+27825550142`, `+27 (0)82 555 0142`, `0027 82 555 0142`, `27825550142`,
/// `082 555 0142` and `0825550142` all give `825550142`. Numbers of other
/// countries keep their own country code, so they never equal a local one.
pub(crate) fn phone_key(raw: &str) -> String {
    let d = digits(raw);
    let international = raw.trim_start().starts_with('+');
    let (international, rest) = match d.strip_prefix("00") {
        Some(r) if !international => (true, r),
        _ => (international, d.as_str()),
    };
    let strip_trunk = |r: &str| r.strip_prefix('0').unwrap_or(r).to_string();
    if international {
        return match rest.strip_prefix("27") {
            Some(r) => strip_trunk(r),
            None => rest.to_string(),
        };
    }
    if let Some(r) = rest.strip_prefix('0') {
        return r.to_string();
    }
    // 27 and nine digits, written without the plus (wa.me style).
    match rest.strip_prefix("27") {
        Some(r) if rest.len() >= 11 => strip_trunk(r),
        _ => rest.to_string(),
    }
}

/// Turn what the pages said into findings. Mismatching links were already
/// refused while the pages were read; this only asks whether the right ones
/// are there.
pub(crate) fn judge(summary: &Summary, facts: &BusinessFacts, sink: &mut Sink) {
    if phone_key(&facts.phone_e164).is_empty() {
        sink.push(
            Code::PhoneMismatch,
            None,
            "the business facts have no phone number",
        );
    }

    if !summary.tel_found {
        sink.push(
            Code::NoCallButton,
            None,
            &format!(
                "no page has the link tel:{} exactly",
                facts.phone_e164.trim()
            ),
        );
    }

    if facts.whatsapp_e164.is_some() && !summary.wa_found {
        sink.push(
            Code::NoWhatsappButton,
            None,
            "the business has a WhatsApp number but no page has its exact https://wa.me link",
        );
    }

    if normalize_name(&facts.name).is_empty() {
        sink.push(Code::NameMissing, None, "the business facts have no name");
    } else if summary.index_seen {
        if !summary.title_has_name {
            sink.push(
                Code::NameMissing,
                Some("index.html"),
                "the business name is not in the <title> of the index page",
            );
        }
        if !summary.h1_has_name {
            sink.push(
                Code::NameMissing,
                Some("index.html"),
                "the business name is not in the text of a visible <h1> on the index page",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_south_african_spelling_has_one_key() {
        for written in [
            "+27825550142",
            "+27 82 555 0142",
            "+27 (0)82 555 0142",
            "+27-82-555-0142",
            "0027825550142",
            "0027 (0) 82 555 0142",
            "27825550142",
            "0825550142",
            "082 555 0142",
            "(082) 555-0142",
        ] {
            assert_eq!(phone_key(written), "825550142", "{written}");
        }
    }

    #[test]
    fn other_numbers_do_not_collide() {
        assert_ne!(phone_key("+27825550143"), phone_key("+27825550142"));
        assert_ne!(phone_key("0825550143"), phone_key("+27825550142"));
        assert_ne!(phone_key("+44825550142"), phone_key("+27825550142"));
        assert_ne!(phone_key("+27 (0)82 555 0143"), phone_key("+27825550142"));
        assert_eq!(phone_key(""), "");
        assert_eq!(phone_key("tel"), "");
    }

    #[test]
    fn the_027_area_code_is_not_mistaken_for_a_country_code() {
        assert_eq!(phone_key("0275550142"), phone_key("+27275550142"));
    }
}
