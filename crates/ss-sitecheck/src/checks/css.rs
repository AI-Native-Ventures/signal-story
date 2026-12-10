//! The css rules that judge what a declaration costs, beyond the character
//! and url rules of `urls`.
//!
//! Rulings R87 and R90b. Every style element, style attribute and css file
//! goes through [`Ctx::stylesheet`]:
//!
//! - at most [`allow::CSS_BUNDLE_BYTES`] of css in the whole bundle (text over
//!   the cap is not read at all);
//! - every declaration's property is on the allow list (a superset cut of the
//!   text at every `{`, `;` and `}`, so no string can hide a declaration);
//! - a second walk with exact css tokenising (strings end at their quote or a
//!   newline; there are no comments and no escapes, because the character rules
//!   refuse them; `(` and `[` must balance and hold no `;`, `{` or `}`)
//!   judges at-rules and the values that set the cost: `font-family`, `font`,
//!   `content`, `box-shadow`, `text-shadow`, `transition`, `transition-property`
//!   and everything inside `@keyframes`.
//!
//! The cost of a value is its size and its count, so each rule is one
//! comparison on text the walk has already cut out.

use std::collections::HashSet;

use super::urls::{find_ci, Ctx};
use crate::allow;
use crate::Code;

/// State that lives for the whole bundle: the css it has read so far, the
/// font families and `@font-face` rules it names.
#[derive(Default)]
pub(super) struct Shared {
    css_bytes: usize,
    families: HashSet<String>,
    font_faces: usize,
    css_reported: bool,
    families_reported: bool,
    faces_reported: bool,
}

/// Family names and keywords that cost nothing: no font is looked up.
const GENERIC_FAMILIES: &[&str] = &[
    "serif",
    "sans-serif",
    "monospace",
    "cursive",
    "fantasy",
    "system-ui",
    "ui-serif",
    "ui-sans-serif",
    "ui-monospace",
    "ui-rounded",
    "emoji",
    "math",
    "fangsong",
    "inherit",
    "initial",
    "unset",
    "revert",
    "revert-layer",
    "caption",
    "icon",
    "menu",
    "message-box",
    "small-caption",
    "status-bar",
];

/// Keywords that can be the size in a `font` shorthand.
const SIZE_WORDS: &[&str] = &[
    "xx-small",
    "x-small",
    "small",
    "medium",
    "large",
    "x-large",
    "xx-large",
    "xxx-large",
    "smaller",
    "larger",
];

/// Heads of the elements a page never shows. A rule that names one of them
/// may not set `display`.
const HEAD_ELEMENTS: &[&str] = &["head", "title", "meta", "link", "style", "script"];

/// Words that can sit in a `transition` item but are not its property.
const TRANSITION_WORDS: &[&str] = &[
    "ease",
    "ease-in",
    "ease-out",
    "ease-in-out",
    "linear",
    "step-start",
    "step-end",
    "normal",
    "allow-discrete",
];

/// Colour functions: the only functions that may sit in a shadow value.
const COLOR_FUNCTIONS: &[&str] = &[
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
];

fn trim_css(s: &str) -> &str {
    s.trim_matches([' ', '\n'])
}

/// A value without a trailing `!important`.
fn strip_important(value: &str) -> &str {
    let t = trim_css(value);
    if let Some(i) = t.rfind('!') {
        if trim_css(&t[i + 1..]).eq_ignore_ascii_case("important") {
            return trim_css(&t[..i]);
        }
    }
    t
}

/// Cut `value` at the bytes `is_sep` accepts, outside strings and brackets.
/// Empty pieces are dropped.
fn split_top(value: &str, is_sep: impl Fn(u8) -> bool) -> Vec<&str> {
    let b = value.as_bytes();
    let mut out = Vec::new();
    let (mut quote, mut depth, mut from) = (0u8, 0usize, 0usize);
    for (k, &c) in b.iter().enumerate() {
        if quote != 0 {
            if c == quote || c == b'\n' {
                quote = 0;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => quote = c,
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            _ if depth == 0 && is_sep(c) => {
                let piece = trim_css(&value[from..k]);
                if !piece.is_empty() {
                    out.push(piece);
                }
                from = k + 1;
            }
            _ => {}
        }
    }
    let piece = trim_css(&value[from..]);
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

fn is_space(c: u8) -> bool {
    c == b' ' || c == b'\n'
}

/// A family name as it is counted: its exact spelling without the surrounding
/// quotes. Case and inner spaces are kept, so spelling variants each count
/// (a browser keeps them apart in its font cache).
fn family_key(name: &str) -> String {
    let t = trim_css(name);
    match t.as_bytes() {
        [q @ (b'"' | b'\''), .., last] if q == last && t.len() >= 2 => {
            t[1..t.len() - 1].to_string()
        }
        _ => t.to_string(),
    }
}

/// Is the name a generic keyword in its plain form: unquoted and lower case?
/// Only then is it free.
fn is_plain_generic(name: &str) -> bool {
    GENERIC_FAMILIES.contains(&trim_css(name))
}

/// Is the token the size of a `font` shorthand: a length or percentage (an
/// angle is the slant of `oblique`), a size keyword, or a size function, with
/// an optional `/line-height` stuck to it?
fn is_font_size(token: &str) -> bool {
    let head = token.split('/').next().unwrap_or(token);
    let lower = head.to_ascii_lowercase();
    if SIZE_WORDS.contains(&lower.as_str()) {
        return true;
    }
    if ["calc(", "clamp(", "min(", "max("]
        .iter()
        .any(|f| lower.starts_with(f))
    {
        return true;
    }
    split_number(head).is_some_and(|(_, unit)| {
        !unit.is_empty()
            && !matches!(
                unit.to_ascii_lowercase().as_str(),
                "deg" | "rad" | "grad" | "turn"
            )
    })
}

/// The family part of the first item of a `font` shorthand: everything after
/// the size and its optional line height, whatever the words are (the family
/// of `12px bold small Foo` is `bold small Foo`). An item with no size
/// (`inherit`, `menu`) is all family.
fn shorthand_family(first: &str) -> String {
    let tokens = split_top(first, is_space);
    let Some(size) = tokens.iter().position(|t| is_font_size(t)) else {
        return tokens.join(" ");
    };
    let mut from = size + 1;
    if tokens[size].ends_with('/') {
        from += 1;
    } else if tokens.get(from).is_some_and(|t| *t == "/") {
        from += 2;
    } else if tokens.get(from).is_some_and(|t| t.starts_with('/')) {
        from += 1;
    }
    tokens.get(from..).unwrap_or_default().join(" ")
}

/// Is the token a number with a unit, as the start of a css length or time?
fn starts_numeric(t: &str) -> bool {
    match t.as_bytes() {
        [c, ..] if c.is_ascii_digit() || matches!(c, b'.' | b'+') => true,
        [b'-', d, ..] => d.is_ascii_digit() || *d == b'.',
        _ => false,
    }
}

/// Split a css length into its number and unit: `12.5px` gives (12.5, "px").
fn split_number(t: &str) -> Option<(f64, &str)> {
    let b = t.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let whole = digits(i);
    i += whole;
    let mut frac = 0;
    if b.get(i) == Some(&b'.') {
        frac = digits(i + 1);
        if frac > 0 {
            i += 1 + frac;
        }
    }
    if whole + frac == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let exp = digits(i + 1 + sign);
        if exp > 0 {
            i += 1 + sign + exp;
        }
    }
    let number = t[..i].parse::<f64>().ok()?;
    Some((number, &t[i..]))
}

/// A css length in px: absolute units are converted, `em` and `rem` count 16 px,
/// a bare 0 is 0. Everything else (`%`, `vw`, `ch`, `calc(`...) is `None`.
fn length_px(token: &str) -> Option<f64> {
    let (n, unit) = split_number(token)?;
    let factor = match unit.to_ascii_lowercase().as_str() {
        "" if n == 0.0 => 1.0,
        "px" => 1.0,
        "em" | "rem" | "pc" => 16.0,
        "pt" => 96.0 / 72.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        _ => return None,
    };
    Some(n * factor)
}

/// What the innermost open rule block says about its declarations.
#[derive(Clone, Copy, Default)]
struct Block {
    /// Inside an `@keyframes` block.
    keyframes: bool,
    /// The rule's selector names head, title, meta, link, style or script.
    head_display: bool,
}

/// Does a selector list name one of [`HEAD_ELEMENTS`] as a type selector
/// (`title`, `head > meta`, `a, link`, `:is(style)`; not `.title`, `#head`,
/// `a:link` or `[title]`)?
fn names_head_element(prelude: &str) -> bool {
    let b = prelude.as_bytes();
    let (mut quote, mut bracket, mut i) = (0u8, 0usize, 0usize);
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote || c == b'\n' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' | b'\'' => quote = c,
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            _ if bracket == 0 && c.is_ascii_alphabetic() => {
                let len = b[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(**c, b'-' | b'_'))
                    .count();
                let starts_compound = i == 0
                    || matches!(
                        b[i - 1],
                        b' ' | b'\n' | b',' | b'>' | b'+' | b'~' | b'(' | b'|'
                    );
                if starts_compound
                    && HEAD_ELEMENTS.contains(&prelude[i..i + len].to_ascii_lowercase().as_str())
                {
                    return true;
                }
                i += len;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn is_keyframes_prelude(prelude: &str) -> bool {
    let t = trim_css(prelude);
    t.strip_prefix('@').is_some_and(|rest| {
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        matches!(
            name.to_ascii_lowercase().as_str(),
            "keyframes" | "-webkit-keyframes"
        )
    })
}

impl Ctx<'_> {
    /// A blocking `html_too_complex` finding with a detail built lazily.
    pub(super) fn too_complex(&mut self, detail: impl FnOnce() -> String) {
        let file = self.file;
        self.sink
            .push_lazy(Code::HtmlTooComplex, Some(file), detail);
    }

    /// Judge a whole stylesheet or declaration list (a style element, a style
    /// attribute or a css file): the bundle size cap, the character and url
    /// rules of [`Ctx::css`], the property allow-list, then the walk.
    pub(super) fn stylesheet(&mut self, text: &str) {
        self.css_seen = self.css_seen.saturating_add(text.len());
        self.shared.css_bytes = self.shared.css_bytes.saturating_add(text.len());
        if self.shared.css_bytes > allow::CSS_BUNDLE_BYTES {
            if !self.shared.css_reported {
                self.shared.css_reported = true;
                self.too_complex(|| {
                    format!(
                        "the bundle holds more than {} bytes of css (style elements, style attributes and css files together); the rest is not read",
                        allow::CSS_BUNDLE_BYTES
                    )
                });
            }
            return;
        }
        self.css(text);
        if self.over {
            return;
        }
        self.css_properties(text);
        if self.over {
            return;
        }
        self.css_walk(text);
    }

    /// Every declaration's property must be on the list.
    ///
    /// The text is cut at every `{`, `;` and `}`, with no notion of strings:
    /// the cut points include every one a browser uses, so a declaration the
    /// browser sees always starts a piece, and a string that holds a `;` only
    /// makes the checker look at more pieces, never fewer.
    fn css_properties(&mut self, text: &str) {
        let mut piece = 0;
        for (k, &c) in text.as_bytes().iter().enumerate() {
            if matches!(c, b'{' | b';' | b'}') {
                if c != b'{' {
                    self.css_declaration(&text[piece..k]);
                    if self.over {
                        return;
                    }
                }
                piece = k + 1;
            }
        }
        self.css_declaration(&text[piece..]);
    }

    /// One piece of css that ended in `;` or `}` or at the end of the text.
    fn css_declaration(&mut self, piece: &str) {
        let piece = trim_css(piece);
        let Some(colon) = piece.find(':') else {
            return;
        };
        if !self.charge() {
            return;
        }
        let name = piece[..colon].trim_end_matches([' ', '\n']);
        if !allow::css_property_allowed(name) {
            self.not_allowed(|| {
                if allow::css_property_never(name) {
                    format!("the css property {name} is never allowed (it makes the browser do too much work)")
                } else {
                    format!("the css property {name} is not on the allowed list")
                }
            });
        }
    }

    /// Walk the css with exact tokenising: at-rules, brackets, and the value
    /// rules. Stops at the first bracket error.
    fn css_walk(&mut self, text: &str) {
        let b = text.as_bytes();
        let mut quote = 0u8;
        let mut closers: Vec<u8> = Vec::new();
        let mut blocks: Vec<Block> = Vec::new();
        let mut piece = 0;
        let mut k = 0;
        while k < b.len() {
            let c = b[k];
            k += 1;
            if quote != 0 {
                if c == quote || c == b'\n' {
                    quote = 0;
                }
                continue;
            }
            match c {
                b'"' | b'\'' => quote = c,
                b'@' => {
                    let len = b[k..]
                        .iter()
                        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'-')
                        .count();
                    let name = text[k..k + len].to_ascii_lowercase();
                    k += len;
                    self.at_rule(&name);
                }
                b'(' | b'[' => {
                    if closers.len() >= allow::CSS_NESTING {
                        self.not_allowed(|| "css brackets are nested too deep".to_string());
                        return;
                    }
                    closers.push(if c == b'(' { b')' } else { b']' });
                }
                b')' | b']' => {
                    let matched = closers.pop() == Some(c);
                    if !matched {
                        self.not_allowed(|| "css has a ) or ] with no match".to_string());
                        return;
                    }
                }
                b'{' | b'}' | b';' => {
                    if !closers.is_empty() {
                        self.not_allowed(|| {
                            "css may not hold a ; or a brace inside ( ) or [ ]".to_string()
                        });
                        return;
                    }
                    let here = blocks.last().copied().unwrap_or_default();
                    match c {
                        b';' => self.css_value(&text[piece..k - 1], here),
                        b'{' => {
                            if blocks.len() >= allow::CSS_NESTING {
                                self.not_allowed(|| "css rules are nested too deep".to_string());
                                return;
                            }
                            let prelude = &text[piece..k - 1];
                            blocks.push(Block {
                                keyframes: here.keyframes || is_keyframes_prelude(prelude),
                                head_display: here.head_display || names_head_element(prelude),
                            });
                        }
                        _ => {
                            self.css_value(&text[piece..k - 1], here);
                            blocks.pop();
                        }
                    }
                    piece = k;
                }
                _ => {}
            }
        }
        if !closers.is_empty() {
            self.not_allowed(|| "css has a ( or [ that is never closed".to_string());
            return;
        }
        let here = blocks.last().copied().unwrap_or_default();
        self.css_value(&text[piece..], here);
    }

    /// An at-rule name (without the `@`, lower case).
    fn at_rule(&mut self, name: &str) {
        if !allow::CSS_AT_RULES.contains(&name) {
            self.not_allowed(|| format!("the css rule @{name} is not allowed"));
        } else if name == "font-face" {
            self.shared.font_faces += 1;
            if self.shared.font_faces > allow::CSS_FONT_FACES_PER_BUNDLE
                && !self.shared.faces_reported
            {
                self.shared.faces_reported = true;
                self.too_complex(|| {
                    format!(
                        "the bundle has more than {} @font-face rules",
                        allow::CSS_FONT_FACES_PER_BUNDLE
                    )
                });
            }
        }
    }

    /// One declaration, as cut by the walk, in the innermost rule block.
    fn css_value(&mut self, piece: &str, block: Block) {
        let piece = trim_css(piece);
        let Some(colon) = piece.find(':') else {
            return;
        };
        let name = piece[..colon].trim_end_matches([' ', '\n']);
        let value = strip_important(&piece[colon + 1..]);
        let lname = name.to_ascii_lowercase();
        if block.keyframes && lname != "transform" && lname != "opacity" {
            self.not_allowed(|| {
                format!("@keyframes may only animate transform and opacity, not {name}")
            });
            return;
        }
        if !allow::css_property_allowed(name) {
            return;
        }
        if block.head_display && lname == "display" {
            self.not_allowed(|| {
                "display may not be set on head, title, meta, link, style or script".to_string()
            });
        }
        match lname.as_str() {
            "font-family" => self.font_family(&lname, value, false),
            "font" => self.font_family(&lname, value, true),
            "content" => {
                if find_ci(value, 0, "var(").is_some() {
                    self.not_allowed(|| "content may not use var()".to_string());
                } else if find_ci(value, 0, "attr(").is_some() {
                    self.not_allowed(|| "content may not use attr()".to_string());
                } else if value.len() > allow::CSS_CONTENT_BYTES {
                    self.too_complex(|| {
                        format!(
                            "a content value is longer than {} bytes",
                            allow::CSS_CONTENT_BYTES
                        )
                    });
                }
            }
            "box-shadow" | "text-shadow" => self.shadow(&lname, value),
            "transition-property" => self.transition_property(value),
            "transition" => self.transition(value),
            _ => {}
        }
    }

    /// `font-family`, or the `font` shorthand: at most 8 names and 200 bytes,
    /// no `var()`, and the bundle names at most 16 distinct families.
    fn font_family(&mut self, property: &str, value: &str, shorthand: bool) {
        if find_ci(value, 0, "var(").is_some() {
            self.not_allowed(|| format!("{property} may not use var()"));
            return;
        }
        if value.len() > allow::CSS_FONT_FAMILY_BYTES {
            self.too_complex(|| {
                format!(
                    "a {property} value is longer than {} bytes",
                    allow::CSS_FONT_FAMILY_BYTES
                )
            });
            return;
        }
        let names = split_top(value, |c| c == b',');
        if names.len() > allow::CSS_FONT_FAMILY_NAMES {
            self.too_complex(|| {
                format!(
                    "a {property} value has more than {} names",
                    allow::CSS_FONT_FAMILY_NAMES
                )
            });
            return;
        }
        for (n, name) in names.iter().enumerate() {
            let spelled = if shorthand && n == 0 {
                shorthand_family(name)
            } else {
                (*name).to_string()
            };
            if !is_plain_generic(&spelled) {
                self.add_family(family_key(&spelled));
            }
        }
    }

    fn add_family(&mut self, key: String) {
        if key.is_empty() {
            return;
        }
        let limit = allow::CSS_FAMILIES_PER_BUNDLE;
        if self.shared.families.len() > limit {
            return;
        }
        self.shared.families.insert(key);
        if self.shared.families.len() > limit && !self.shared.families_reported {
            self.shared.families_reported = true;
            self.too_complex(|| format!("the bundle names more than {limit} font families"));
        }
    }

    /// `box-shadow` and `text-shadow`: at most 4 layers, no `var()`, blur and
    /// spread at most 64 px, in a unit that can be converted.
    fn shadow(&mut self, property: &str, value: &str) {
        if find_ci(value, 0, "var(").is_some() {
            self.not_allowed(|| format!("{property} may not use var()"));
            return;
        }
        let layers = split_top(value, |c| c == b',');
        if layers.len() > allow::CSS_SHADOW_LAYERS {
            self.not_allowed(|| {
                format!(
                    "{property} may have at most {} layers",
                    allow::CSS_SHADOW_LAYERS
                )
            });
            return;
        }
        for layer in layers {
            let mut lengths = Vec::new();
            for token in split_top(layer, is_space) {
                if let Some(open) = token.find('(') {
                    if !COLOR_FUNCTIONS.contains(&token[..open].to_ascii_lowercase().as_str()) {
                        self.not_allowed(|| {
                            format!("{property} may only hold plain lengths and colours: {token}")
                        });
                        return;
                    }
                } else if starts_numeric(token) {
                    lengths.push(token);
                }
            }
            // offset-x, offset-y, blur, spread.
            for (n, token) in lengths.iter().enumerate().skip(2) {
                let Some(px) = length_px(token) else {
                    self.not_allowed(|| {
                        format!("{property} blur and spread must be in px, em, rem or an absolute unit: {token}")
                    });
                    return;
                };
                if px.abs() > allow::CSS_SHADOW_PX {
                    let what = if n == 2 { "blur" } else { "spread" };
                    self.too_complex(|| {
                        format!(
                            "{property} {what} is more than {} px: {token}",
                            allow::CSS_SHADOW_PX
                        )
                    });
                    return;
                }
            }
        }
    }

    /// `transition-property`: only `transform`, `opacity` or `none`.
    fn transition_property(&mut self, value: &str) {
        for item in split_top(value, |c| c == b',') {
            if !allow::CSS_TRANSITION_PROPERTIES.contains(&item.to_ascii_lowercase().as_str()) {
                self.not_allowed(|| {
                    format!("transition-property may only name transform, opacity or a colour, not {item}")
                });
                return;
            }
        }
    }

    /// The `transition` shorthand: each item's property is `transform`,
    /// `opacity` or `none`; an item with no property means `all`.
    fn transition(&mut self, value: &str) {
        for item in split_top(value, |c| c == b',') {
            let property = split_top(item, is_space).into_iter().find(|t| {
                !(starts_numeric(t)
                    || t.contains('(')
                    || TRANSITION_WORDS.contains(&t.to_ascii_lowercase().as_str()))
            });
            let ok = property.is_some_and(|p| {
                allow::CSS_TRANSITION_PROPERTIES.contains(&p.to_ascii_lowercase().as_str())
            });
            if !ok {
                self.not_allowed(|| {
                    format!(
                        "a transition may only name transform, opacity or a colour (no property means all): {item}"
                    )
                });
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_lengths() {
        assert_eq!(length_px("64px"), Some(64.0));
        assert_eq!(length_px("4rem"), Some(64.0));
        assert_eq!(length_px("0"), Some(0.0));
        assert_eq!(length_px("1e1px"), Some(10.0));
        assert_eq!(length_px("-2.5em"), Some(-40.0));
        assert_eq!(length_px("1em"), Some(16.0));
        assert!(length_px("2in").is_some_and(|p| (p - 192.0).abs() < 1e-9));
        assert_eq!(length_px("5"), None);
        assert_eq!(length_px("5vw"), None);
        assert_eq!(length_px("5%"), None);
        assert_eq!(length_px("px"), None);
        assert_eq!(split_number("1e"), Some((1.0, "e")));
        assert_eq!(split_number(".5px"), Some((0.5, "px")));
    }

    #[test]
    fn splitting_respects_strings_and_brackets() {
        assert_eq!(
            split_top("a, \"b,c\", rgba(1,2,3), d", |c| c == b','),
            vec!["a", "\"b,c\"", "rgba(1,2,3)", "d"]
        );
        assert_eq!(
            split_top("0 0 1px rgba(0, 0, 0, .1)", is_space),
            vec!["0", "0", "1px", "rgba(0, 0, 0, .1)"]
        );
    }

    #[test]
    fn shorthand_keeps_everything_after_the_size() {
        assert_eq!(
            shorthand_family("italic bold 12px/1.5 Open Sans"),
            "Open Sans"
        );
        assert_eq!(shorthand_family("600 16px/1.4 \"Inter\""), "\"Inter\"");
        assert_eq!(shorthand_family("16px -apple-system"), "-apple-system");
        assert_eq!(shorthand_family("12px bold small Foo"), "bold small Foo");
        assert_eq!(shorthand_family("12px / 1.5 Foo"), "Foo");
        assert_eq!(shorthand_family("12px /1.5 Foo"), "Foo");
        assert_eq!(shorthand_family("12px/ 1.5 Foo"), "Foo");
        assert_eq!(shorthand_family("small bold Foo"), "bold Foo");
        assert_eq!(shorthand_family("oblique 10deg 12px Foo"), "Foo");
        assert_eq!(
            shorthand_family("italic small-caps 700 large/1.2 Foo"),
            "Foo"
        );
        assert_eq!(shorthand_family("inherit"), "inherit");
        assert_eq!(shorthand_family("clamp(1rem,2vw,3rem)/1.5 Foo"), "Foo");
    }

    #[test]
    fn head_elements_are_found_by_type_selector_only() {
        for yes in [
            "title",
            "head,title",
            "HEAD",
            "html > head",
            "a, link",
            ":is(style)",
            "head title",
            "a\ntitle",
            "title::before",
            "meta[name]",
        ] {
            assert!(names_head_element(yes), "{yes}");
        }
        for no in [
            ".title",
            "#head",
            "a:link",
            "[title]",
            "a[title]",
            "header",
            "a[href=\"title\"]",
            ".link,.meta",
            "@media (min-width:1px)",
            ".styled",
            "p.script",
            "x-link",
        ] {
            assert!(!names_head_element(no), "{no}");
        }
        assert_eq!(family_key("  \"Open   Sans\" "), "Open   Sans");
        assert_eq!(family_key("'Open Sans'"), "Open Sans");
        assert_eq!(family_key("Open Sans"), "Open Sans");
        assert!(is_plain_generic(" serif "));
        assert!(!is_plain_generic("\"serif\""));
        assert!(!is_plain_generic("Serif"));
        assert!(!is_plain_generic("SANS-SERIF"));
    }
}
