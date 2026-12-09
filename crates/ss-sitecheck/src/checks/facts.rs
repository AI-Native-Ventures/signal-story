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

pub(crate) fn judge(summary: &Summary, facts: &BusinessFacts, sink: &mut Sink) {
    let phone = phone_key(&facts.phone_e164);
    let whatsapp = facts.whatsapp_e164.as_deref().map(phone_key);

    if summary.tel_overflow || summary.whatsapp_overflow {
        sink.push(
            Code::PhoneMismatch,
            None,
            "more than 100 different tel or WhatsApp links in the bundle",
        );
    }

    if phone.is_empty() {
        sink.push(
            Code::PhoneMismatch,
            None,
            "the business facts have no phone number",
        );
    }

    if summary.tel.is_empty() {
        sink.push(Code::NoCallButton, None, "no tel: link on any page");
    }
    for (file, written) in &summary.tel {
        if phone.is_empty() || phone_key(written) != phone {
            sink.push(
                Code::PhoneMismatch,
                Some(file),
                &format!(
                    "tel: link has {written:?}, the business number is {}",
                    facts.phone_e164
                ),
            );
        }
    }

    if whatsapp.is_some() && summary.whatsapp.is_empty() {
        sink.push(
            Code::NoWhatsappButton,
            None,
            "the business has a WhatsApp number but no page links to it",
        );
    }
    for (file, number) in &summary.whatsapp {
        let Some(number) = number else { continue };
        let key = phone_key(number);
        let known = key == phone || whatsapp.as_deref() == Some(key.as_str());
        if !known || key.is_empty() {
            sink.push(
                Code::PhoneMismatch,
                Some(file),
                &format!("WhatsApp link has {number}, which is not a business number"),
            );
        }
    }

    if normalize_name(&facts.name).is_empty() {
        sink.push(Code::NameMissing, None, "the business facts have no name");
    } else if !summary.name_found {
        sink.push(
            Code::NameMissing,
            None,
            "the business name does not appear in the words of any page",
        );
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
