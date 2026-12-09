//! Reply rules: what an owner's answer to an offer means. Pure text rules, no AI.
//!
//! Colony's reviewed opt-out table lives here (moved from the relay's WhatsApp policy, which
//! re-exports it). The admin's own stop words and yes phrases are added on top of it by
//! [`Rules::from_settings`] and never replace or remove a Colony rule.

use crate::whatsapp_stage::OptOutKind;

/// How a conservative phrase rule may match a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptOutMatchMode {
    /// The complete reply must be the phrase. This protects an ambiguous bare word such as
    /// `stop` from matching a lead who says "don't stop now, call me".
    WholeReply,
    /// The phrase may appear as complete words inside a longer reply.
    Phrase,
}

/// One deterministic opt-out phrase. These are data, not an AI classification prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptOutRule {
    /// Stable audit id stored with an inbound opt-out.
    pub id: &'static str,
    /// ISO language code used for review and operator visibility.
    pub language: &'static str,
    /// The reviewed phrase, before Unicode-aware normalisation.
    pub phrase: &'static str,
    /// Existing semantic reason that older desktop stage parsing already understands.
    pub kind: OptOutKind,
    /// Whether the phrase must be the complete reply.
    pub mode: OptOutMatchMode,
}

/// A deterministic match, including the exact rule saved with the consent record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptOutMatch {
    /// Existing semantic reason used by the stage projection.
    pub kind: OptOutKind,
    /// Stable data-table rule id.
    pub rule_id: &'static str,
    /// Language code of the matched phrase.
    pub language: &'static str,
}

const WHOLE: OptOutMatchMode = OptOutMatchMode::WholeReply;
const PHRASE: OptOutMatchMode = OptOutMatchMode::Phrase;

/// Conservative, reviewable opt-out phrase data. Afrikaans, Zulu and Xhosa entries are held to
/// clearly unambiguous phrases and require native-speaker review before a wider language rollout.
pub const OPT_OUT_RULES: &[OptOutRule] = &[
    OptOutRule {
        id: "en_stop",
        language: "en",
        phrase: "stop",
        kind: OptOutKind::Stop,
        mode: WHOLE,
    },
    OptOutRule {
        id: "en_stop_all",
        language: "en",
        phrase: "stop all",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_stop_messages",
        language: "en",
        phrase: "stop messages",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_stop_sending",
        language: "en",
        phrase: "stop sending",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_stop_contacting",
        language: "en",
        phrase: "stop contacting",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_stop_promotions",
        language: "en",
        phrase: "stop promotions",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_unsubscribe",
        language: "en",
        phrase: "unsubscribe",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_opt_out",
        language: "en",
        phrase: "opt out",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_optout",
        language: "en",
        phrase: "optout",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_remove_me",
        language: "en",
        phrase: "remove me",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_do_not_contact_me",
        language: "en",
        phrase: "do not contact me",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_dont_contact_me",
        language: "en",
        phrase: "don't contact me",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_no_thanks",
        language: "en",
        phrase: "no thanks",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_no_thank_you",
        language: "en",
        phrase: "no thank you",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "en_not_interested",
        language: "en",
        phrase: "not interested",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "af_stop_boodskappe",
        language: "af",
        phrase: "stop boodskappe",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "af_moenie_my_kontak_nie",
        language: "af",
        phrase: "moenie my kontak nie",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "af_moenie_vir_my_boodskappe_stuur_nie",
        language: "af",
        phrase: "moenie vir my boodskappe stuur nie",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "af_geen_dankie",
        language: "af",
        phrase: "geen dankie",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "af_nie_geinteresseerd_nie",
        language: "af",
        phrase: "nie geïnteresseerd nie",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "zu_yeka_imilayezo",
        language: "zu",
        phrase: "yeka imilayezo",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "zu_ungangithumeli_imilayezo",
        language: "zu",
        phrase: "ungangithumeli imilayezo",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "zu_ungangithinti",
        language: "zu",
        phrase: "ungangithinti",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "zu_cha_ngiyabonga",
        language: "zu",
        phrase: "cha ngiyabonga",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "zu_anginantshisekelo",
        language: "zu",
        phrase: "anginantshisekelo",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "xh_yeka_imiyalezo",
        language: "xh",
        phrase: "yeka imiyalezo",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "xh_ungandithumeli_imiyalezo",
        language: "xh",
        phrase: "ungandithumeli imiyalezo",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "xh_ungandiqhagamsheli",
        language: "xh",
        phrase: "ungandiqhagamsheli",
        kind: OptOutKind::Stop,
        mode: PHRASE,
    },
    OptOutRule {
        id: "xh_hayi_enkosi",
        language: "xh",
        phrase: "hayi enkosi",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
    OptOutRule {
        id: "xh_andinamdla",
        language: "xh",
        phrase: "andinamdla",
        kind: OptOutKind::NoThanks,
        mode: PHRASE,
    },
];

/// Lowercase, keep letters and digits, collapse every other run to one space, trim.
pub fn normalise_opt_out_text(text: &str) -> String {
    let mut normalised = String::with_capacity(text.len());
    let mut previous_space = true;
    for lowered in text.chars().flat_map(char::to_lowercase) {
        if lowered.is_alphanumeric() {
            normalised.push(lowered);
            previous_space = false;
        } else if !previous_space {
            normalised.push(' ');
            previous_space = true;
        }
    }
    normalised.trim().to_string()
}

fn matches_opt_out_rule(normalised: &str, rule: &OptOutRule) -> bool {
    let phrase = normalise_opt_out_text(rule.phrase);
    match rule.mode {
        OptOutMatchMode::WholeReply => normalised == phrase,
        OptOutMatchMode::Phrase => {
            let haystack = format!(" {normalised} ");
            let needle = format!(" {phrase} ");
            haystack.contains(&needle)
        }
    }
}

/// Find the first deterministic opt-out rule for text or a quick-reply button. Rules are
/// ordered from precise stop requests through softer no-thanks answers, so the saved reason is
/// stable across relay restarts.
pub fn match_opt_out(text: &str) -> Option<OptOutMatch> {
    let normalised = normalise_opt_out_text(text);
    if normalised.is_empty() {
        return None;
    }
    OPT_OUT_RULES.iter().find_map(|rule| {
        matches_opt_out_rule(&normalised, rule).then_some(OptOutMatch {
            kind: rule.kind,
            rule_id: rule.id,
            language: rule.language,
        })
    })
}

/// Why a custom stop word was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StopWordError {
    /// Fewer than 4 characters: too short, it would stop ordinary replies.
    #[error("a stop word needs at least {MIN_STOP_WORD_CHARS} characters")]
    TooShort,
    /// More than 40 characters.
    #[error("a stop word has at most {MAX_STOP_WORD_CHARS} characters")]
    TooLong,
    /// Anything but letters and spaces.
    #[error("a stop word has letters and spaces only")]
    BadCharacter,
}

/// Fewest characters in a custom stop word.
pub const MIN_STOP_WORD_CHARS: usize = 4;
/// Most characters in a custom stop word.
pub const MAX_STOP_WORD_CHARS: usize = 40;

/// Check a stop word an admin typed: 4 to 40 characters, letters and spaces only. Returns the
/// word trimmed with single spaces.
pub fn validate_stop_word(word: &str) -> Result<String, StopWordError> {
    let cleaned = word.split_whitespace().collect::<Vec<_>>().join(" ");
    if !cleaned.chars().all(|c| c.is_alphabetic() || c == ' ') {
        return Err(StopWordError::BadCharacter);
    }
    match cleaned.chars().count() {
        n if n < MIN_STOP_WORD_CHARS => Err(StopWordError::TooShort),
        n if n > MAX_STOP_WORD_CHARS => Err(StopWordError::TooLong),
        _ => Ok(cleaned),
    }
}

/// What an owner's reply means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Asked to stop. `rule` is the matched rule id (`custom_<word>` for an admin word).
    Stop {
        /// Stable id of the rule that matched, saved with the consent record.
        rule: String,
        /// Always [`OptOutKind::Stop`].
        kind: OptOutKind,
    },
    /// "No thanks" or "Not interested".
    NoThanks {
        /// Stable id of the rule that matched.
        rule: String,
    },
    /// The owner said yes to the build offer.
    BuildIt,
    /// Anything else: a person reads it.
    Other,
}

/// The phrase that means yes to the offer.
const BUILD_IT: &str = "build it";

/// A stop word the admin added.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CustomWord {
    id: String,
    phrase: String,
}

/// The reply rules: Colony's reviewed opt-out table plus the admin's words. The admin's words
/// only add: nothing here can remove or weaken a Colony rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    custom_stop: Vec<CustomWord>,
    yes: Vec<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self::from_settings(&[] as &[&str], &[] as &[&str])
    }
}

impl Rules {
    /// Colony's table plus the admin's stop words and extra "yes" phrases. A stop word that
    /// fails [`validate_stop_word`] is skipped (a 2-letter word would stop ordinary replies).
    /// "build it" always counts as yes.
    pub fn from_settings<S: AsRef<str>, Y: AsRef<str>>(
        extra_stop_words: &[S],
        yes_phrases: &[Y],
    ) -> Self {
        let mut custom_stop: Vec<CustomWord> = Vec::new();
        for word in extra_stop_words {
            let Ok(valid) = validate_stop_word(word.as_ref()) else {
                continue;
            };
            let phrase = normalise_opt_out_text(&valid);
            let id = format!("custom_{}", phrase.replace(' ', "_"));
            if !phrase.is_empty() && !custom_stop.iter().any(|w| w.id == id) {
                custom_stop.push(CustomWord { id, phrase });
            }
        }
        let mut yes = vec![BUILD_IT.to_string()];
        for phrase in yes_phrases {
            let phrase = normalise_opt_out_text(phrase.as_ref());
            if !phrase.is_empty() && !yes.contains(&phrase) {
                yes.push(phrase);
            }
        }
        Self { custom_stop, yes }
    }
}

/// `true` when `phrase` appears in `normalised` as complete words.
fn has_phrase(normalised: &str, phrase: &str) -> bool {
    format!(" {normalised} ").contains(&format!(" {phrase} "))
}

/// The first stop rule (Colony table, then admin words) that `normalised` matches.
fn stop_rule(normalised: &str, rules: &Rules) -> Option<String> {
    OPT_OUT_RULES
        .iter()
        .filter(|rule| rule.kind == OptOutKind::Stop)
        .find(|rule| matches_opt_out_rule(normalised, rule))
        .map(|rule| rule.id.to_string())
        .or_else(|| {
            rules
                .custom_stop
                .iter()
                .find(|word| has_phrase(normalised, &word.phrase))
                .map(|word| word.id.clone())
        })
}

/// Classify an owner's reply. Order: stop, then no-thanks, then yes, then other, so a stop
/// request always wins.
///
/// Colony's bare "stop" only counts as the whole reply, so a yes phrase next to it ("Build it.
/// Stop") would hide it. When the reply holds a yes phrase, that phrase is cut out first and
/// the rest is checked again, and a leftover word "stop" is a stop. A mixed message is never
/// treated as a request to build.
pub fn classify(text: &str, rules: &Rules) -> Reply {
    let normalised = normalise_opt_out_text(text);
    if normalised.is_empty() {
        return Reply::Other;
    }
    let stop = |rule: String| Reply::Stop {
        rule,
        kind: OptOutKind::Stop,
    };
    if let Some(rule) = stop_rule(&normalised, rules) {
        return stop(rule);
    }
    if rules.yes.iter().any(|p| has_phrase(&normalised, p)) {
        let mut rest = format!(" {normalised} ");
        for phrase in &rules.yes {
            rest = rest.replace(&format!(" {phrase} "), " ");
        }
        let rest = rest.trim();
        if let Some(rule) = stop_rule(rest, rules) {
            return stop(rule);
        }
        if rest.split(' ').any(|word| word == "stop") {
            return stop("en_stop".to_string());
        }
    }
    if let Some(rule) = OPT_OUT_RULES
        .iter()
        .filter(|rule| rule.kind == OptOutKind::NoThanks)
        .find(|rule| matches_opt_out_rule(&normalised, rule))
    {
        return Reply::NoThanks {
            rule: rule.id.to_string(),
        };
    }
    if rules.yes.contains(&normalised) {
        return Reply::BuildIt;
    }
    Reply::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Rules {
        Rules::from_settings(&["Yeka"], &[] as &[&str])
    }

    fn colony() -> Rules {
        Rules::from_settings(&[] as &[&str], &[] as &[&str])
    }

    fn is_stop(r: &Reply) -> bool {
        matches!(
            r,
            Reply::Stop {
                kind: OptOutKind::Stop,
                ..
            }
        )
    }

    #[test]
    fn classify_build_it() {
        let rules = colony();
        for text in ["Build it", "build it!", "BUILD IT \u{1F44D}", " build  it "] {
            assert_eq!(classify(text, &rules), Reply::BuildIt, "{text:?}");
        }
        for text in ["Can you build it for R200?", "yes please", ""] {
            assert_eq!(classify(text, &rules), Reply::Other, "{text:?}");
        }
    }

    #[test]
    fn yes_phrases_add_build_it_answers() {
        let rules = Rules::from_settings(&[] as &[&str], &["Yes please", "go ahead"]);
        assert_eq!(classify("yes please!", &rules), Reply::BuildIt);
        assert_eq!(classify("Go ahead", &rules), Reply::BuildIt);
        assert_eq!(classify("build it", &rules), Reply::BuildIt);
        assert_eq!(classify("yes please call me", &rules), Reply::Other);
    }

    #[test]
    fn stop_beats_everything() {
        let rules = defaults();
        let build_then_stop = classify("Build it. Stop", &rules);
        assert!(is_stop(&build_then_stop), "{build_then_stop:?}");
        assert!(is_stop(&classify("Stop build it", &rules)));
        assert!(is_stop(&classify("build it, unsubscribe", &rules)));
        assert!(is_stop(&classify("Stop", &rules)));
        assert!(is_stop(&classify("please stop sending me these", &rules)));
        assert!(is_stop(&classify("Yeka", &rules)));
        assert!(matches!(
            classify("no thanks", &rules),
            Reply::NoThanks { .. }
        ));
        assert!(matches!(
            classify("Not interested", &rules),
            Reply::NoThanks { .. }
        ));
        // A stop request wins over a no-thanks in the same message.
        assert!(is_stop(&classify("no thanks, stop sending", &rules)));
        // "Build it" next to a no-thanks is not a build request.
        assert!(matches!(
            classify("build it? no thanks", &rules),
            Reply::NoThanks { .. }
        ));
    }

    #[test]
    fn stop_reports_the_rule_that_matched() {
        let rules = defaults();
        assert_eq!(
            classify("Stop", &rules),
            Reply::Stop {
                rule: "en_stop".to_string(),
                kind: OptOutKind::Stop
            }
        );
        assert_eq!(
            classify("not interested", &rules),
            Reply::NoThanks {
                rule: "en_not_interested".to_string()
            }
        );
        match classify("Yeka", &rules) {
            Reply::Stop { rule, .. } => assert_eq!(rule, "custom_yeka"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn stop_alone_in_a_longer_sentence_is_not_a_stop() {
        // Colony's rule: bare "stop" must be the whole reply.
        assert_eq!(classify("don't stop now, call me", &colony()), Reply::Other);
    }

    #[test]
    fn custom_words_add_only() {
        // Removing "Stop" from the admin list changes nothing: Colony's own table still matches.
        let without = Rules::from_settings(&["Hamba"], &[] as &[&str]);
        assert!(is_stop(&classify("stop", &without)));
        assert!(is_stop(&classify("Hamba", &without)));
        assert!(is_stop(&classify("stop", &colony())));
        assert!(validate_stop_word("no").is_err());
        assert!(validate_stop_word("Hamba").is_ok());
    }

    #[test]
    fn invalid_custom_words_are_ignored_not_trusted() {
        // "no" is too short and would stop every "no" reply; it is skipped.
        let rules = Rules::from_settings(&["no", "a1b2", "Hamba"], &[] as &[&str]);
        assert_eq!(classify("no", &rules), Reply::Other);
        assert!(is_stop(&classify("hamba", &rules)));
    }

    #[test]
    fn stop_word_validation_rules() {
        assert_eq!(validate_stop_word("  Hamba  ").unwrap(), "Hamba");
        assert!(validate_stop_word("abc").is_err());
        assert!(validate_stop_word("abcd").is_ok());
        assert!(validate_stop_word(&"a".repeat(40)).is_ok());
        assert!(validate_stop_word(&"a".repeat(41)).is_err());
        assert!(validate_stop_word("no more").is_ok());
        assert!(validate_stop_word("stop4").is_err());
        assert!(validate_stop_word("stop!").is_err());
        assert!(validate_stop_word("don't").is_err());
        assert!(validate_stop_word("    ").is_err());
        assert!(validate_stop_word("h\u{e4}\u{e4}nd").is_ok());
    }
}
