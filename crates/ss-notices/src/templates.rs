//! The WhatsApp template catalogue.
//!
//! One row per [`NoticeKind`](crate::NoticeKind). Bodies come word for word
//! from the boards. To add a template (Phases 4 and 5) append one row to
//! [`TEMPLATES`]; [`validate`] and the tests below check it.

use crate::NoticeKind;

/// What Meta files the template under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateCategory {
    /// A message about something the person asked for or is part of.
    Utility,
    /// A one-time code. Meta fixes the shape of these.
    Authentication,
}

/// What sits above the body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderKind {
    /// No header.
    None,
    /// A document (the invoice PDF).
    Document,
}

/// What the button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Opens a link. The link's last part is the notice token.
    UrlToken,
    /// Copies the one-time code.
    CopyCode,
}

/// A button under the body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonDef {
    /// What it does.
    pub kind: ButtonKind,
    /// What it says.
    pub text: &'static str,
}

/// One WhatsApp template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateDef {
    /// The template name registered with Meta.
    pub name: &'static str,
    /// The notice kind it carries.
    pub kind: NoticeKind,
    /// Meta category.
    pub category: TemplateCategory,
    /// Language code.
    pub language: &'static str,
    /// Header above the body.
    pub header: HeaderKind,
    /// Body text with `{{1}}`, `{{2}}` placeholders.
    pub body: &'static str,
    /// One name per placeholder, in order: `variables[0]` fills `{{1}}`.
    pub variables: &'static [&'static str],
    /// Button under the body.
    pub button: Option<ButtonDef>,
}

/// Why a template or a render was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    /// A `{{` or `}}` that is not a well formed `{{n}}`.
    #[error("the body has a placeholder that is not written like {{{{1}}}}")]
    BadPlaceholder,
    /// The body uses `{{n}}` but no variable n is declared.
    #[error("the body uses placeholder {0} but no variable is declared for it")]
    PlaceholderWithoutVariable(usize),
    /// A variable is declared but the body never uses it.
    #[error("variable {0} is declared but the body never uses it")]
    VariableWithoutPlaceholder(usize),
    /// The wrong number of values for the template.
    #[error("the template takes {expected} values, got {got}")]
    ParamCount {
        /// How many the template declares.
        expected: usize,
        /// How many were given.
        got: usize,
    },
}

/// Every template. Append new rows at the end, one per notice kind.
pub const TEMPLATES: &[TemplateDef] = &[
    TemplateDef {
        name: "ss_preview_ready",
        kind: NoticeKind::PreviewReady,
        category: TemplateCategory::Utility,
        language: "en",
        header: HeaderKind::None,
        body: "Hi {{1}}. Your new website for {{2}} is ready, with your first week of posts. Have a look. Nothing to pay yet.",
        variables: &["owner_name", "business_name"],
        button: Some(ButtonDef { kind: ButtonKind::UrlToken, text: "See my website" }),
    },
    TemplateDef {
        name: "ss_new_message",
        kind: NoticeKind::NewMessage,
        category: TemplateCategory::Utility,
        language: "en",
        header: HeaderKind::None,
        body: "{{1}} from Signal Story answered your question about {{2}}.",
        variables: &["assistant_name", "business_name"],
        button: Some(ButtonDef { kind: ButtonKind::UrlToken, text: "Open my messages" }),
    },
    TemplateDef {
        name: "ss_receipt",
        kind: NoticeKind::Receipt,
        category: TemplateCategory::Utility,
        language: "en",
        header: HeaderKind::Document,
        body: "Hi {{1}}. Thank you for your payment for {{2}}. Your receipt is attached.",
        variables: &["owner_name", "business_name"],
        button: None,
    },
    TemplateDef {
        name: "ss_website_live",
        kind: NoticeKind::WebsiteLive,
        category: TemplateCategory::Utility,
        language: "en",
        header: HeaderKind::None,
        body: "Your website for {{1}} is live.",
        variables: &["business_name"],
        button: Some(ButtonDef { kind: ButtonKind::UrlToken, text: "See my website" }),
    },
    TemplateDef {
        name: "ss_signin_code",
        kind: NoticeKind::SignInCode,
        category: TemplateCategory::Authentication,
        language: "en",
        header: HeaderKind::None,
        body: "{{1}} is your verification code.",
        variables: &["code"],
        button: Some(ButtonDef { kind: ButtonKind::CopyCode, text: "Copy code" }),
    },
    TemplateDef {
        name: "ss_team_new_message",
        kind: NoticeKind::EntrepreneurMessage,
        category: TemplateCategory::Utility,
        language: "en",
        header: HeaderKind::None,
        body: "You have a new message from {{1}} at Signal Story about {{2}}.",
        variables: &["sender_name", "business_name"],
        button: Some(ButtonDef { kind: ButtonKind::UrlToken, text: "Open my messages" }),
    },
];

/// The template for a notice kind.
pub fn template_for(kind: NoticeKind) -> Option<&'static TemplateDef> {
    TEMPLATES.iter().find(|t| t.kind == kind)
}

/// The template with a Meta name.
pub fn template_by_name(name: &str) -> Option<&'static TemplateDef> {
    TEMPLATES.iter().find(|t| t.name == name)
}

/// The placeholder numbers in a body, in the order they appear.
///
/// A placeholder is `{{` then digits (no sign, no leading zero) then `}}`.
/// Any other `{{` or `}}` is an error, so a typo cannot ship to Meta.
pub fn placeholders(body: &str) -> Result<Vec<usize>, TemplateError> {
    let mut found = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find(['{', '}']) {
        let tail = &rest[i..];
        if let Some(after) = tail.strip_prefix("{{") {
            let end = after.find("}}").ok_or(TemplateError::BadPlaceholder)?;
            found.push(parse_index(&after[..end])?);
            rest = &after[end + 2..];
        } else if tail.starts_with("}}") {
            return Err(TemplateError::BadPlaceholder);
        } else {
            // A single brace is plain text.
            rest = &tail[1..];
        }
    }
    Ok(found)
}

fn parse_index(digits: &str) -> Result<usize, TemplateError> {
    let plain = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'));
    if !plain {
        return Err(TemplateError::BadPlaceholder);
    }
    digits.parse().map_err(|_| TemplateError::BadPlaceholder)
}

/// Check that every placeholder has a variable and every variable a placeholder.
pub fn validate(def: &TemplateDef) -> Result<(), TemplateError> {
    let used = placeholders(def.body)?;
    if let Some(n) = used.iter().find(|n| **n < 1 || **n > def.variables.len()) {
        return Err(TemplateError::PlaceholderWithoutVariable(*n));
    }
    if let Some(n) = (1..=def.variables.len()).find(|n| !used.contains(n)) {
        return Err(TemplateError::VariableWithoutPlaceholder(n));
    }
    Ok(())
}

/// Fill the body with values, one per variable, in order. Values are inserted
/// as plain text and never re-read for placeholders.
pub fn render_body(def: &TemplateDef, values: &[&str]) -> Result<String, TemplateError> {
    validate(def)?;
    if values.len() != def.variables.len() {
        return Err(TemplateError::ParamCount {
            expected: def.variables.len(),
            got: values.len(),
        });
    }
    let mut out = String::with_capacity(def.body.len());
    let mut rest = def.body;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let end = after.find("}}").ok_or(TemplateError::BadPlaceholder)?;
        let n = parse_index(&after[..end])?;
        out.push_str(values.get(n.wrapping_sub(1)).copied().unwrap_or_default());
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Constants copied from the boards (ui-refs/html), not from TEMPLATES.
    // client/Main.html (the WhatsApp message) with the sample names.
    const BOARD_PREVIEW_SAMPLE: &str = "Hi Thabo. Your new website for Kasi Coals is ready, with your first week of posts. Have a look. Nothing to pay yet.";
    const BOARD_PREVIEW_BODY: &str = "Hi {{1}}. Your new website for {{2}} is ready, with your first week of posts. Have a look. Nothing to pay yet.";
    const BOARD_PREVIEW_BUTTON: &str = "See my website";
    // client/Notice.html (the WhatsApp notice).
    const BOARD_NEW_MESSAGE_SAMPLE: &str =
        "Lerato from Signal Story answered your question about Kasi Coals.";
    const BOARD_NEW_MESSAGE_BODY: &str =
        "{{1}} from Signal Story answered your question about {{2}}.";
    const BOARD_NEW_MESSAGE_BUTTON: &str = "Open my messages";
    // Phase 3 plan, ruling R5.
    const PLAN_LIVE_BODY: &str = "Your website for {{1}} is live.";
    const PLAN_LIVE_BUTTON: &str = "See my website";

    fn row(name: &str) -> &'static TemplateDef {
        template_by_name(name).expect("row exists")
    }

    #[test]
    fn five_rows_with_the_brief_names_and_categories() {
        let want = [
            (
                "ss_preview_ready",
                NoticeKind::PreviewReady,
                TemplateCategory::Utility,
            ),
            (
                "ss_new_message",
                NoticeKind::NewMessage,
                TemplateCategory::Utility,
            ),
            ("ss_receipt", NoticeKind::Receipt, TemplateCategory::Utility),
            (
                "ss_website_live",
                NoticeKind::WebsiteLive,
                TemplateCategory::Utility,
            ),
            (
                "ss_signin_code",
                NoticeKind::SignInCode,
                TemplateCategory::Authentication,
            ),
            (
                "ss_team_new_message",
                NoticeKind::EntrepreneurMessage,
                TemplateCategory::Utility,
            ),
        ];
        assert_eq!(TEMPLATES.len(), want.len());
        for (name, kind, category) in want {
            let def = row(name);
            assert_eq!(def.kind, kind, "{name}");
            assert_eq!(def.category, category, "{name}");
            assert_eq!(template_for(kind).map(|d| d.name), Some(name));
        }
    }

    #[test]
    fn bodies_and_buttons_equal_the_board_text() {
        let p = row("ss_preview_ready");
        assert_eq!(p.body, BOARD_PREVIEW_BODY);
        assert_eq!(p.button.map(|b| b.text), Some(BOARD_PREVIEW_BUTTON));
        assert_eq!(p.button.map(|b| b.kind), Some(ButtonKind::UrlToken));

        let m = row("ss_new_message");
        assert_eq!(m.body, BOARD_NEW_MESSAGE_BODY);
        assert_eq!(m.button.map(|b| b.text), Some(BOARD_NEW_MESSAGE_BUTTON));

        let l = row("ss_website_live");
        assert_eq!(l.body, PLAN_LIVE_BODY);
        assert_eq!(l.button.map(|b| b.text), Some(PLAN_LIVE_BUTTON));
    }

    #[test]
    fn the_entrepreneur_message_template_equals_the_whatsapp_board() {
        // entrepreneur/Utility (the WhatsApp reference), with its sample names.
        let m = row("ss_team_new_message");
        assert_eq!(m.kind, NoticeKind::EntrepreneurMessage);
        assert_eq!(
            render_body(m, &["Thabo", "Corner Bakery"]).as_deref(),
            Ok("You have a new message from Thabo at Signal Story about Corner Bakery.")
        );
        assert_eq!(m.button.map(|b| b.text), Some("Open my messages"));
        assert_eq!(m.button.map(|b| b.kind), Some(ButtonKind::UrlToken));
        assert_eq!(m.category, TemplateCategory::Utility);
    }

    #[test]
    fn rendering_the_board_samples_gives_the_board_sentences() {
        assert_eq!(
            render_body(row("ss_preview_ready"), &["Thabo", "Kasi Coals"]).as_deref(),
            Ok(BOARD_PREVIEW_SAMPLE)
        );
        assert_eq!(
            render_body(row("ss_new_message"), &["Lerato", "Kasi Coals"]).as_deref(),
            Ok(BOARD_NEW_MESSAGE_SAMPLE)
        );
        assert_eq!(
            render_body(row("ss_website_live"), &["Kasi Coals"]).as_deref(),
            Ok("Your website for Kasi Coals is live.")
        );
    }

    #[test]
    fn receipt_has_a_document_header_and_no_other_row_does() {
        for def in TEMPLATES {
            let want = if def.kind == NoticeKind::Receipt {
                HeaderKind::Document
            } else {
                HeaderKind::None
            };
            assert_eq!(def.header, want, "{}", def.name);
        }
    }

    #[test]
    fn the_sign_in_code_is_the_only_authentication_template() {
        for def in TEMPLATES {
            let want = if def.kind == NoticeKind::SignInCode {
                TemplateCategory::Authentication
            } else {
                TemplateCategory::Utility
            };
            assert_eq!(def.category, want, "{}", def.name);
        }
        let code = row("ss_signin_code");
        assert_eq!(code.variables, &["code"]);
        assert_eq!(code.button.map(|b| b.kind), Some(ButtonKind::CopyCode));
    }

    #[test]
    fn every_placeholder_has_a_variable_and_every_variable_a_placeholder() {
        for def in TEMPLATES {
            assert_eq!(validate(def), Ok(()), "{}", def.name);
            // Spelled out, not only through validate().
            let used = placeholders(def.body).expect("well formed");
            for n in 1..=def.variables.len() {
                assert!(used.contains(&n), "{} never uses {{{{{n}}}}}", def.name);
            }
            for n in &used {
                assert!(
                    *n >= 1 && *n <= def.variables.len(),
                    "{} uses {{{{{n}}}}} with no variable",
                    def.name
                );
            }
        }
    }

    #[test]
    fn variables_are_named_and_not_repeated() {
        for def in TEMPLATES {
            for (i, name) in def.variables.iter().enumerate() {
                assert!(!name.is_empty(), "{} variable {}", def.name, i + 1);
                assert!(
                    name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                    "{} variable {name}",
                    def.name
                );
                assert!(
                    !def.variables[..i].contains(name),
                    "{} repeats variable {name}",
                    def.name
                );
            }
        }
    }

    #[test]
    fn names_are_unique_snake_case_with_the_ss_prefix() {
        for (i, def) in TEMPLATES.iter().enumerate() {
            assert!(def.name.starts_with("ss_"), "{}", def.name);
            assert!(
                def.name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{}",
                def.name
            );
            assert!(
                TEMPLATES[..i].iter().all(|o| o.name != def.name),
                "{} is listed twice",
                def.name
            );
        }
    }

    #[test]
    fn limits_and_house_style_hold_for_every_row() {
        for def in TEMPLATES {
            assert!(
                def.body.chars().count() <= 1024,
                "{} body too long",
                def.name
            );
            assert_eq!(def.language, "en", "{}", def.name);
            for text in [Some(def.body), def.button.map(|b| b.text)]
                .into_iter()
                .flatten()
            {
                assert!(!text.contains('\u{2014}'), "{} has an em-dash", def.name);
                assert!(!text.contains('\n'), "{}", def.name);
            }
            if let Some(b) = def.button {
                assert!(b.text.chars().count() <= 25, "{} button too long", def.name);
            }
        }
    }

    #[test]
    fn lookup_finds_every_kind_and_name_and_nothing_else() {
        for kind in NoticeKind::ALL {
            let def = template_for(*kind).expect("every kind has a template");
            assert_eq!(def.kind, *kind);
            assert_eq!(template_by_name(def.name).map(|d| d.kind), Some(*kind));
        }
        assert!(template_by_name("ss_nope").is_none());
        assert!(template_by_name("").is_none());
    }

    // ---- the checker itself must be able to fail

    const BAD: TemplateDef = TemplateDef {
        name: "ss_bad",
        kind: NoticeKind::WebsiteLive,
        category: TemplateCategory::Utility,
        language: "en",
        header: HeaderKind::None,
        body: "Hi {{1}}.",
        variables: &["a"],
        button: None,
    };

    #[test]
    fn validate_refuses_a_placeholder_with_no_variable() {
        let def = TemplateDef {
            body: "Hi {{1}} and {{2}}.",
            ..BAD
        };
        assert_eq!(
            validate(&def),
            Err(TemplateError::PlaceholderWithoutVariable(2))
        );
        let def = TemplateDef {
            body: "Hi {{0}}.",
            ..BAD
        };
        assert_eq!(
            validate(&def),
            Err(TemplateError::PlaceholderWithoutVariable(0))
        );
    }

    #[test]
    fn validate_refuses_a_variable_with_no_placeholder() {
        let def = TemplateDef {
            variables: &["a", "b"],
            ..BAD
        };
        assert_eq!(
            validate(&def),
            Err(TemplateError::VariableWithoutPlaceholder(2))
        );
        let def = TemplateDef { body: "Hi.", ..BAD };
        assert_eq!(
            validate(&def),
            Err(TemplateError::VariableWithoutPlaceholder(1))
        );
        // A gap: {{1}} and {{3}} with two variables.
        let def = TemplateDef {
            body: "{{1}} then {{3}}.",
            variables: &["a", "b"],
            ..BAD
        };
        assert!(validate(&def).is_err());
    }

    #[test]
    fn validate_accepts_a_repeated_placeholder() {
        let def = TemplateDef {
            body: "{{1}} and {{1}} again.",
            ..BAD
        };
        assert_eq!(validate(&def), Ok(()));
    }

    #[test]
    fn placeholder_parser_table() {
        let ok: &[(&str, &[usize])] = &[
            ("", &[]),
            ("no placeholders", &[]),
            ("{{1}}", &[1]),
            ("a {{2}} b {{1}} c {{2}}", &[2, 1, 2]),
            ("{{12}}", &[12]),
            ("single { and } braces are text", &[]),
        ];
        for (body, want) in ok {
            assert_eq!(placeholders(body).as_deref(), Ok(*want), "{body:?}");
        }
        let bad = [
            "{{", "{{1", "{{1}", "{{}}", "{{ 1 }}", "{{x}}", "{{-1}}", "{{1}}}}", "}}", "{{01}}",
            "{{1 }}", "a }} b",
        ];
        for body in bad {
            assert_eq!(
                placeholders(body),
                Err(TemplateError::BadPlaceholder),
                "{body:?}"
            );
        }
    }

    #[test]
    fn render_checks_the_value_count() {
        let def = row("ss_preview_ready");
        assert_eq!(
            render_body(def, &["Thabo"]),
            Err(TemplateError::ParamCount {
                expected: 2,
                got: 1
            })
        );
        assert_eq!(
            render_body(def, &["a", "b", "c"]),
            Err(TemplateError::ParamCount {
                expected: 2,
                got: 3
            })
        );
    }

    #[test]
    fn render_never_re_reads_a_value_for_placeholders() {
        let out =
            render_body(row("ss_preview_ready"), &["{{2}}", "Kasi {{1}} Coals"]).expect("renders");
        assert!(out.starts_with("Hi {{2}}. Your new website for Kasi {{1}} Coals is ready"));
    }

    #[test]
    fn render_fills_a_repeated_placeholder_everywhere() {
        let def = TemplateDef {
            body: "{{1}} and {{1}} again.",
            ..BAD
        };
        assert_eq!(render_body(&def, &["x"]).as_deref(), Ok("x and x again."));
    }
}
