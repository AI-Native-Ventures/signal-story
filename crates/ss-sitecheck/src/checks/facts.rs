//! Judge the contact facts and the name against what the pages said.

use super::html::{digits, normalize_name, Summary};
use super::Sink;
use crate::{BusinessFacts, Code};

pub(crate) fn judge(summary: &Summary, facts: &BusinessFacts, sink: &mut Sink) {
    let phone = digits(&facts.phone_e164);
    let whatsapp = facts.whatsapp_e164.as_deref().map(digits);

    if summary.tel.is_empty() {
        sink.push(Code::NoCallButton, None, "no tel: link on any page");
    }
    for (file, number) in &summary.tel {
        if *number != phone {
            sink.push(
                Code::PhoneMismatch,
                Some(file),
                &format!("tel: link has {number}, the business number is {phone}"),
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
        let known = *number == phone || whatsapp.as_deref() == Some(number.as_str());
        if !known {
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
