//! P6-T42: the French WhatsApp templates in `deploy/whatsapp-templates/fr/`.
//!
//! One French file per English template on the Messages settings board (seven, the sign in code included), each in
//! Meta's template-create shape and with the same variable slots as the English one. The files are read from the
//! repository at test time, so a file edited, renamed or removed fails here.
//!
//! The English side comes from the one catalogue there is: `ss_notices::TEMPLATES`. Four of the seven board templates
//! are in it; their French files are compared against the catalogue row and cross-checked against the production Meta
//! payload builder ([`template_payload`], the builder P3-T12 sends with), so the name, language and parameter count a
//! French file must follow are derived from production code, never copied into this test. There is no template-create
//! payload builder in production code (templates are created by hand in Colony's screen), so category, buttons and the
//! document header come from the catalogue row itself.
//!
//! The other three board templates (the First offer, Your posts are ready and Payment failed) have no English text in
//! the code yet (Phase 2 creates the first by hand in Colony's template screen, Phase 4 owns the other two). Their
//! French files are drafts: this test checks them intrinsically (Meta shape, slots numbered without gaps, French
//! words) and asserts the catalogue still has no row for them, so the day real English lands this test fails and the
//! three must move into the catalogue comparison. Do not submit these three to Meta on the basis of this test.
//!
//! Submitting these to Meta and their approval are outside the build. Until a French template is approved the server
//! sends the English one (`lang::template_for`, Task 29).

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use buzz_core::ss::replies::{classify, Reply, Rules};
use buzz_core::ss::settings_p2::DEFAULT_STOP_WORDS;
use serde_json::Value;
use ss_notices::templates::{placeholders, template_by_name, TemplateCategory};

use crate::ss::p3::notices::whatsapp_sender::template_payload;

/// Meta's limits for what these files carry.
const BODY_MAX_CHARS: usize = 1024;
const HEADER_MAX_CHARS: usize = 60;
const BUTTON_MAX_CHARS: usize = 25;

/// The board templates whose English text is in the catalogue.
const CATALOGUE_TEMPLATES: [&str; 4] = [
    "ss_preview_ready",
    "ss_new_message",
    "ss_receipt",
    "ss_signin_code",
];

/// The board templates with no English text in the code yet: drafts, see the module note.
const DRAFT_TEMPLATES: [&str; 3] = ["first_offer", "ss_posts_ready", "ss_payment_failed"];

/// One English template on the Messages board, as far as the French file must follow it.
struct EnglishTemplate {
    /// The English template's name; the French one is `<name>_fr`.
    name: &'static str,
    /// Meta's category word.
    category: &'static str,
    /// The body, with its `{{n}}` slots. For the sign in code this is Meta's own fixed text.
    body: String,
    /// The buttons: `URL`, `OTP` or none.
    button_types: Vec<&'static str>,
    /// Whether a document header sits above the body (the receipt).
    document_header: bool,
}

/// From the catalogue: the row's name, category word, body and button.
fn from_catalogue(name: &'static str) -> EnglishTemplate {
    let def = template_by_name(name).expect("the catalogue holds this template");
    let category = match def.category {
        TemplateCategory::Utility => "UTILITY",
        TemplateCategory::Authentication => "AUTHENTICATION",
    };
    let button_types = match def.button {
        None => vec![],
        Some(b) => match b.kind {
            ss_notices::templates::ButtonKind::UrlToken => vec!["URL"],
            ss_notices::templates::ButtonKind::CopyCode => vec!["OTP"],
        },
    };
    EnglishTemplate {
        name,
        category,
        body: def.body.to_owned(),
        button_types,
        document_header: def.header == ss_notices::templates::HeaderKind::Document,
    }
}

/// The catalogue-backed English templates of the Messages board.
fn english_templates() -> Vec<EnglishTemplate> {
    CATALOGUE_TEMPLATES
        .iter()
        .map(|name| from_catalogue(name))
        .collect()
}

/// Every template name on the board: catalogue-backed and draft alike.
fn all_template_names() -> Vec<&'static str> {
    CATALOGUE_TEMPLATES
        .iter()
        .chain(DRAFT_TEMPLATES.iter())
        .copied()
        .collect()
}

fn fr_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../deploy/whatsapp-templates/fr")
}

/// A French file as submitted to Meta.
struct FrenchTemplate {
    json: Value,
}

impl FrenchTemplate {
    fn component(&self, kind: &str) -> Option<&Value> {
        self.json["components"]
            .as_array()?
            .iter()
            .find(|c| c["type"] == kind)
    }

    /// The body text, or `None` for an authentication template (Meta writes that text itself).
    fn body(&self) -> Option<&str> {
        self.component("BODY")?["text"].as_str()
    }

    fn header_text(&self) -> Option<&str> {
        self.component("HEADER")?["text"].as_str()
    }

    fn button_types(&self) -> Vec<String> {
        self.component("BUTTONS")
            .and_then(|b| b["buttons"].as_array())
            .map(|list| {
                list.iter()
                    .map(|b| b["type"].as_str().unwrap_or_default().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The slots a send fills. An authentication template has Meta's one slot, the code, whatever the body text.
    fn slots(&self) -> Vec<usize> {
        if self.json["category"] == "AUTHENTICATION" {
            return if self.button_types() == ["OTP"] {
                vec![1]
            } else {
                vec![]
            };
        }
        slots(self.body().expect("a body"))
    }
}

/// The slots of a body, in order of appearance.
fn slots(body: &str) -> Vec<usize> {
    placeholders(body).expect("a well formed body")
}

/// The French file for an English template name.
fn french_for(english: &str) -> FrenchTemplate {
    let path = fr_dir().join(format!("{english}_fr.json"));
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("no French file for {english} at {}: {e}", path.display()));
    let json = serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{english}_fr.json: {e}"));
    FrenchTemplate { json }
}

/// Every file in the folder, `(file name, text)`.
fn all_files() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = fs::read_dir(fr_dir())
        .expect("the French template folder exists")
        .map(|entry| {
            let path = entry.expect("a directory entry").path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = fs::read_to_string(&path).expect("a text file");
            (name, text)
        })
        .collect();
    files.sort();
    files
}

#[test]
fn every_english_template_has_a_french_file_with_the_same_slots() {
    let english = english_templates();
    assert_eq!(
        english.len(),
        4,
        "four board templates are in the catalogue"
    );
    for t in &english {
        let f = french_for(t.name);
        assert_eq!(
            f.json["name"],
            format!("{}_fr", t.name),
            "{}: the French name is the English name with _fr",
            t.name
        );
        assert_eq!(f.json["language"], "fr", "{}", t.name);
        assert_eq!(
            f.json["category"], t.category,
            "{}: the category is the English one",
            t.name
        );
        assert_eq!(f.slots(), slots(&t.body), "{}: slots", t.name);
        assert_eq!(
            f.button_types(),
            t.button_types,
            "{}: the same buttons",
            t.name
        );
        assert_eq!(
            f.component("HEADER").is_some(),
            t.document_header,
            "{}: the document header",
            t.name
        );
        if t.document_header {
            assert_eq!(f.component("HEADER").unwrap()["format"], "DOCUMENT");
        }
        // Cross-check against the production Meta payload builder: the payload P3-T12 sends with must carry the
        // catalogue name, the English language and one parameter per catalogue variable, which is the slot count the
        // French file follows. If the builder's shape changes, this comparison notices.
        let def = template_by_name(t.name).expect("the catalogue holds this template");
        let params = vec!["x".to_owned(); def.variables.len()];
        let button_param = match def.button.map(|b| b.kind) {
            Some(ss_notices::templates::ButtonKind::UrlToken) => Some("tok"),
            _ => None,
        };
        let payload = template_payload("27820000000", def, &params, button_param);
        assert_eq!(
            payload["template"]["name"], def.name,
            "{}: builder name",
            t.name
        );
        assert_eq!(
            payload["template"]["language"]["code"], "en",
            "{}: builder language",
            t.name
        );
        let built_params = payload["template"]["components"][0]["parameters"]
            .as_array()
            .map(|p| p.len())
            .unwrap_or(0);
        assert_eq!(
            f.slots().len(),
            built_params,
            "{}: the French slots are the parameters the builder sends",
            t.name
        );
        // Meta wants a sample value for each slot of a body it is given.
        if let Some(body) = f.component("BODY").filter(|b| b["text"].is_string()) {
            let sample = body["example"]["body_text"][0]
                .as_array()
                .unwrap_or_else(|| panic!("{}: body_text example", t.name));
            assert_eq!(
                sample.len(),
                f.slots().len(),
                "{}: one sample per slot",
                t.name
            );
        }
        // A URL button's address ends in the notice token slot, as the English template's does.
        if let Some(buttons) = f.component("BUTTONS") {
            for b in buttons["buttons"].as_array().unwrap() {
                if b["type"] == "URL" {
                    assert!(
                        b["url"].as_str().unwrap().ends_with("/n/{{1}}"),
                        "{}: the button address carries the token",
                        t.name
                    );
                }
            }
        }
    }
    // Nothing else sits in the folder but the seven files and the README.
    let names: BTreeSet<String> = all_files().into_iter().map(|(n, _)| n).collect();
    let mut want: BTreeSet<String> = all_template_names()
        .iter()
        .map(|name| format!("{name}_fr.json"))
        .collect();
    want.insert("README.md".to_owned());
    assert_eq!(names, want);
}

#[test]
fn draft_templates_are_intrinsically_well_formed_until_their_english_lands() {
    for name in DRAFT_TEMPLATES {
        // The guard that keeps the drafts honest: when the real English row lands in the catalogue this fails, and
        // the template must move into the catalogue comparison above.
        assert!(
            template_by_name(name).is_none(),
            "{name}: now in the catalogue; move it into CATALOGUE_TEMPLATES and compare against its row"
        );
        let f = french_for(name);
        assert_eq!(f.json["name"], format!("{name}_fr"), "{name}");
        assert_eq!(f.json["language"], "fr", "{name}");
        let keys: BTreeSet<&str> = f
            .json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from(["category", "components", "language", "name"]),
            "{name}: Meta's create shape and nothing else"
        );
        assert!(
            ["MARKETING", "UTILITY", "AUTHENTICATION"]
                .contains(&f.json["category"].as_str().unwrap()),
            "{name}: a Meta category word"
        );
    }
}

#[test]
fn slots_are_numbered_from_one_without_gaps() {
    for name in all_template_names() {
        let f = french_for(name);
        let n = f.slots().len();
        assert_eq!(
            f.slots().into_iter().collect::<BTreeSet<_>>(),
            (1..=n).collect::<BTreeSet<_>>(),
            "{name}"
        );
    }
}

#[test]
fn no_em_dash_and_within_meta_limits() {
    for (name, text) in all_files() {
        assert!(
            !text.contains('\u{2014}'),
            "{name}: no em-dash anywhere (owner rule)"
        );
    }
    for name in all_template_names() {
        let f = french_for(name);
        if let Some(body) = f.body() {
            assert!(
                body.chars().count() < BODY_MAX_CHARS,
                "{name}: body is {} characters",
                body.chars().count()
            );
            assert!(!body.trim().is_empty(), "{name}");
        }
        if let Some(header) = f.header_text() {
            assert!(header.chars().count() < HEADER_MAX_CHARS, "{name}");
        }
        if let Some(buttons) = f.component("BUTTONS") {
            for b in buttons["buttons"].as_array().unwrap() {
                let text = b["text"].as_str().expect("a button label");
                assert!(
                    text.chars().count() <= BUTTON_MAX_CHARS,
                    "{name}: button {text:?} is over {BUTTON_MAX_CHARS} characters"
                );
            }
        }
        // Meta's template names are lower case letters, digits and underscores.
        let name = f.json["name"].as_str().unwrap();
        assert!(
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
            "{name}"
        );
        // The file itself says nothing but what Meta takes: no stray top level field.
        let keys: BTreeSet<&str> = f
            .json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from(["category", "components", "language", "name"]),
            "{name}"
        );
    }
}

#[test]
fn the_french_is_french() {
    // A cheap guard against an English body left in a French file: every body with text carries at least two French
    // function words, keeps none of the English openings, and (for catalogue templates) is not the English body.
    const FRENCH_WORDS: [&str; 16] = [
        "bonjour",
        "votre",
        "vos",
        "merci",
        "nous",
        " pour ",
        "avec",
        "sont",
        " est ",
        "répondez",
        "rien",
        " les ",
        " des ",
        " sur ",
        " pas ",
        "question",
    ];
    let english_bodies: Vec<(&str, String)> = english_templates()
        .iter()
        .map(|t| (t.name, t.body.clone()))
        .collect();
    for name in all_template_names() {
        let f = french_for(name);
        let Some(body) = f.body() else { continue };
        for (english_name, english_body) in &english_bodies {
            if *english_name == name {
                assert_ne!(body, english_body.as_str(), "{name}: still English");
            }
        }
        assert!(!body.starts_with("Hi "), "{name}: still English");
        assert!(
            !body.to_lowercase().contains("hello"),
            "{name}: still English"
        );
        let lower = body.to_lowercase();
        let french_hits = FRENCH_WORDS
            .iter()
            .filter(|word| lower.contains(**word))
            .count();
        assert!(
            french_hits >= 2,
            "{name}: only {french_hits} French function word(s) in {body:?}"
        );
    }
}

#[test]
fn offer_keeps_the_opt_out_line_and_the_stop_words_are_unchanged() {
    let offer = french_for("first_offer");
    let body = offer.body().expect("the offer has a body");
    // The French offer ends with the opt-out line, and the line names the English stop word (the words are not translated).
    assert!(
        body.trim_end()
            .ends_with("Pour ne plus recevoir de messages, répondez Stop."),
        "the offer must end with the opt-out line, ends: {:?}",
        &body[body.len().saturating_sub(60)..]
    );
    // The yes phrase is the same words too.
    assert!(body.contains("Build it"));
    // The other six are not offers and carry no opt-out line.
    for name in all_template_names()
        .iter()
        .filter(|name| **name != "first_offer")
    {
        if let Some(b) = french_for(name).body() {
            assert!(!b.contains("Stop"), "{name}");
        }
    }

    // The stop words are unchanged: the same five, and each one still stops, said alone or inside a sentence.
    assert_eq!(
        DEFAULT_STOP_WORDS,
        "Stop\nUnsubscribe\nRemove me\nYeka\nEmisa"
    );
    let words: Vec<&str> = DEFAULT_STOP_WORDS.lines().collect();
    assert_eq!(words, ["Stop", "Unsubscribe", "Remove me", "Yeka", "Emisa"]);
    let rules = Rules::from_settings(&words, &["build it"]);
    for word in &words {
        for said in [
            (*word).to_owned(),
            format!("{word}."),
            format!("Bonjour, {word} s'il vous plaît"),
        ] {
            assert!(
                matches!(classify(&said, &rules), Reply::Stop { .. }),
                "{said:?} must stop"
            );
        }
    }
    // The French offer asks for Build it, and a French owner's Build it still means yes.
    assert_eq!(classify("Build it", &rules), Reply::BuildIt);
    // A stop next to a yes still stops, in any language.
    assert!(matches!(
        classify("Build it. Stop", &rules),
        Reply::Stop { .. }
    ));
}
