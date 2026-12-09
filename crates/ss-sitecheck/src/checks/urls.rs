//! Urls, links and css. Everything in here is an allow-list that fails closed
//! (ruling R61): a url is accepted only in the few shapes named below, and
//! anything else is a blocking finding.
//!
//! - A resource (image, stylesheet, media, svg reference, css `url()`) must be
//!   a local path to a file in the bundle: no scheme, no colon anywhere, no
//!   leading `//` or backslash, no hidden characters. `#id` is accepted only
//!   where a same-document reference is meant (svg `use`, `usemap`, css
//!   `url(#id)`).
//! - A link (`a href`, `area href`) is a local path, a `#id`, or one of the
//!   few external targets derived from the business facts: the tel link, the
//!   wa.me link, the mailto link and the Facebook page. The raw attribute must
//!   equal the canonical serialization of the url (WHATWG rules, `url` crate).
//! - Css may hold no backslash and no `@import`; every `url()`, `src()` and
//!   `image-set()` target is a local resource; a quoted string holding a colon
//!   or starting with `//` blocks.

use std::cell::Cell;
use std::collections::HashSet;

use url::Url;

use super::facts::phone_key;
use super::files::{nfc, Names};
use super::Sink;
use crate::allow;
use crate::{BusinessFacts, Code, Limits};

/// What a resource url is for; decides which code a remote host gets.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// An image or media file: remote is `hotlinked_image`.
    Image,
    /// Styles, code, frames, data: remote is `remote_script`.
    Code,
    /// A form target: remote is `external_form`.
    Form,
    /// Anything else: remote is just not allowed.
    Other,
}

/// The external link targets a page may use: the only ones that equal a
/// target derived from the business facts.
pub(super) struct Links {
    /// Canonical serializations of every allowed external target.
    set: HashSet<String>,
    /// The tel link of the business phone.
    pub(super) tel: Option<String>,
    /// The wa.me link of the WhatsApp number.
    pub(super) wa: Option<String>,
    /// The wa.me link with the one allowed greeting, `Hi <business name>`.
    wa_greeting: Option<String>,
    /// Phone number keys, to tell a wrong spelling from a wrong number.
    phone_key: String,
    wa_key: Option<String>,
}

/// The canonical form of `raw`, when it is a url at all.
fn canonical(raw: &str) -> Option<String> {
    Url::parse(raw).ok().map(String::from)
}

/// Percent-encode every byte that is not an unreserved character
/// (`A-Z a-z 0-9 - _ . ~`), so a space is `%20` and `+`, `&`, `#` never pass.
fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Links {
    /// Work out the allowed external targets from the facts.
    pub(super) fn from_facts(facts: &BusinessFacts) -> Self {
        let mut set = HashSet::new();
        let phone = facts.phone_e164.trim();
        let tel = (!phone.is_empty())
            .then(|| canonical(&format!("tel:{phone}")))
            .flatten();
        let wa_digits = facts
            .whatsapp_e164
            .as_deref()
            .map(|n| n.trim().trim_start_matches('+'))
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let wa = wa_digits.and_then(|n| canonical(&format!("https://wa.me/{n}")));
        let name = facts.name.trim();
        let wa_greeting = wa_digits.filter(|_| !name.is_empty()).and_then(|n| {
            let text = encode_component(&format!("Hi {name}"));
            canonical(&format!("https://wa.me/{n}?text={text}"))
        });
        let mailto = facts
            .email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .and_then(|e| canonical(&format!("mailto:{e}")));
        let facebook = facts
            .facebook_url
            .as_deref()
            .map(str::trim)
            .and_then(|u| Url::parse(u).ok())
            .filter(|u| u.scheme() == "https")
            .map(String::from);
        for link in [&tel, &wa, &wa_greeting, &mailto, &facebook]
            .into_iter()
            .flatten()
        {
            set.insert(link.clone());
        }
        Self {
            set,
            tel,
            wa,
            wa_greeting,
            phone_key: phone_key(phone),
            wa_key: facts.whatsapp_e164.as_deref().map(phone_key),
        }
    }
}

/// Browsers drop tabs and newlines inside urls, trim leading and trailing
/// control characters and spaces, and read a backslash as a slash. Do the
/// same, so none of them can hide a scheme or a host.
pub(super) fn clean_url(raw: &str) -> String {
    let no_breaks: String = raw
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    no_breaks
        .trim_matches(|c: char| c <= ' ')
        .replace('\\', "/")
}

/// Does the raw value hold anything a browser would rewrite before reading it?
fn has_hidden_characters(raw: &str) -> bool {
    raw.contains('\\')
        || raw.chars().any(char::is_control)
        || raw.starts_with(' ')
        || raw.ends_with(' ')
}

/// What a resource url turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Res {
    /// `#id`.
    Fragment,
    /// Another host: `//host`, http, https, ftp, ws, file.
    Remote,
    /// A single leading slash.
    RootRelative,
    /// Refused, with the reason in plain words.
    Bad(&'static str),
    /// A path inside the bundle (query and fragment removed).
    Path(String),
}

/// Sort a cleaned (no hidden characters) url into a [`Res`].
pub(super) fn classify_resource(url: &str) -> Res {
    if url.is_empty() {
        return Res::Bad("is empty");
    }
    if url.starts_with("//") {
        return Res::Remote;
    }
    if url.starts_with('/') {
        return Res::RootRelative;
    }
    if let Some(colon) = url.find(':') {
        let scheme = &url[..colon];
        let is_scheme = scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if is_scheme {
            return match scheme.to_ascii_lowercase().as_str() {
                "http" | "https" | "ftp" | "ftps" | "ws" | "wss" | "file" => Res::Remote,
                "javascript" | "data" | "vbscript" | "blob" | "about" => {
                    Res::Bad("uses a script or data scheme")
                }
                _ => Res::Bad("uses a scheme, only local files are allowed"),
            };
        }
        return Res::Bad("has a colon, only local files are allowed");
    }
    if url.starts_with('#') {
        return Res::Fragment;
    }
    let end = url.find(['?', '#']).unwrap_or(url.len());
    if end == 0 {
        return Res::Bad("has no file name");
    }
    Res::Path(url[..end].to_string())
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolve a relative path against the folder of the file that holds it, which
/// is already in NFC form. Only the link's own text is normalised. The result is
/// an NFC name ready for a lookup; `None` when it climbs out of the bundle.
pub(super) fn resolve(dir_nfc: &str, path: &str) -> Option<String> {
    let decoded = percent_decode(path);
    let decoded = nfc(&decoded);
    let is_dir = decoded.is_empty()
        || decoded.ends_with('/')
        || decoded == "."
        || decoded == ".."
        || decoded.ends_with("/.")
        || decoded.ends_with("/..");
    let mut stack: Vec<&str> = dir_nfc.split('/').filter(|s| !s.is_empty()).collect();
    for seg in decoded.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            s => stack.push(s),
        }
    }
    if is_dir {
        stack.push("index.html");
    }
    Some(stack.join("/"))
}

/// Per-file state for url checks: where the file is, which names exist, what
/// has been judged, and the shared budget every check is charged to.
pub(super) struct Ctx<'a> {
    pub(super) file: &'a str,
    pub(super) dir_nfc: String,
    pub(super) names: &'a Names,
    pub(super) links: &'a Links,
    pub(super) sink: &'a mut Sink,
    /// Relative targets already judged (found or reported).
    pub(super) judged: HashSet<String>,
    /// Tokens and url checks used so far in this file.
    pub(super) used: &'a Cell<usize>,
    pub(super) limit: usize,
    /// The budget ran out; the caller must stop.
    pub(super) over: bool,
    /// An allowed tel link was seen.
    pub(super) tel_found: bool,
    /// An allowed WhatsApp link was seen.
    pub(super) wa_found: bool,
}

impl Ctx<'_> {
    /// Charge one check to the budget. False when it is spent.
    pub(super) fn charge(&mut self) -> bool {
        let n = self.used.get() + 1;
        self.used.set(n);
        if n > self.limit {
            self.over = true;
            return false;
        }
        true
    }

    /// A blocking finding of the subset, with a plain detail built only when
    /// the code still has room.
    pub(super) fn not_allowed(&mut self, detail: impl FnOnce() -> String) {
        let file = self.file;
        self.sink
            .push_lazy(Code::HtmlNotAllowed, Some(file), detail);
    }

    /// Judge a resource url. `allow_fragment` is true where a same-document
    /// `#id` is meant.
    pub(super) fn resource(&mut self, raw: &str, kind: Kind, what: &str, allow_fragment: bool) {
        if !self.charge() {
            return;
        }
        let file = self.file;
        if has_hidden_characters(raw) {
            self.not_allowed(|| {
                format!("{what} has hidden characters, spaces around it or a backslash: {raw}")
            });
        }
        let cleaned = clean_url(raw);
        match classify_resource(&cleaned) {
            Res::Fragment => {
                if !allow_fragment {
                    self.not_allowed(|| format!("{what} must point at a file, not an #id: {raw}"));
                }
            }
            Res::Remote => {
                let (code, why) = match kind {
                    Kind::Image => (Code::HotlinkedImage, "loads a file from another host"),
                    Kind::Code => (Code::RemoteScript, "loads code or styles from another host"),
                    Kind::Form => (Code::ExternalForm, "posts to another host"),
                    Kind::Other => (Code::HtmlNotAllowed, "points at another host"),
                };
                self.sink
                    .push_lazy(code, Some(file), || format!("{what} {why}: {raw}"));
            }
            Res::RootRelative => self.sink.push_lazy(Code::RootRelativeLink, Some(file), || {
                format!("{what} starts with a single slash: {raw}")
            }),
            Res::Bad(why) => self.not_allowed(|| format!("{what} {why}: {raw}")),
            Res::Path(path) => self.exists(&path, raw, what),
        }
    }

    /// Does a relative path name a file in the bundle?
    fn exists(&mut self, path: &str, raw: &str, what: &str) {
        let file = self.file;
        if self.judged.contains(path) {
            return;
        }
        if Limits::extension_of(path) == "json" {
            self.not_allowed(|| {
                format!("{what} points at a json file, which is not allowed: {raw}")
            });
        }
        let found = resolve(&self.dir_nfc, path).is_some_and(|p| self.names.has_key(&p));
        if !found {
            self.sink.push_lazy(Code::BrokenLink, Some(file), || {
                format!("{what} points at nothing in the bundle: {raw}")
            });
        }
        self.judged.insert(path.to_string());
    }

    /// Judge the `href` of an `a` or `area`: a local path, an `#id`, or one of
    /// the external targets derived from the facts, written exactly.
    pub(super) fn link(&mut self, raw: &str) {
        if !self.charge() {
            return;
        }
        let file = self.file;
        if raw.starts_with('#') {
            if has_hidden_characters(raw) || raw.contains(':') {
                self.not_allowed(|| format!("link has a colon or hidden characters: {raw}"));
            }
            return;
        }
        match Url::parse(raw) {
            Ok(url) => {
                if self.links.tel.as_deref() == Some(raw) {
                    self.tel_found = true;
                } else if self.links.wa.as_deref() == Some(raw)
                    || self.links.wa_greeting.as_deref() == Some(raw)
                {
                    self.wa_found = true;
                } else if !self.links.set.contains(raw) {
                    self.refused_link(raw, &url);
                }
            }
            Err(url::ParseError::RelativeUrlWithoutBase) => {
                if has_hidden_characters(raw) {
                    self.not_allowed(|| {
                        format!(
                            "link has hidden characters, spaces around it or a backslash: {raw}"
                        )
                    });
                }
                match classify_resource(&clean_url(raw)) {
                    Res::Path(path) => self.exists(&path, raw, "link"),
                    Res::RootRelative => {
                        self.sink.push_lazy(Code::RootRelativeLink, Some(file), || {
                            format!("link starts with a single slash: {raw}")
                        });
                    }
                    Res::Remote => self.not_allowed(|| {
                        format!("link points at another host, which is not allowed: {raw}")
                    }),
                    Res::Fragment => {}
                    Res::Bad(why) => self.not_allowed(|| format!("link {why}: {raw}")),
                }
            }
            Err(_) => self.not_allowed(|| format!("link is not a valid url: {raw}")),
        }
    }

    /// An absolute link that is not one of the allowed targets.
    fn refused_link(&mut self, raw: &str, url: &Url) {
        let file = self.file;
        let host = url
            .host_str()
            .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
            .unwrap_or_default();
        let whatsapp = url.scheme() == "whatsapp"
            || host == "wa.me"
            || host == "wa.link"
            || host == "whatsapp.com"
            || host.ends_with(".whatsapp.com")
            || host.ends_with(".wa.me");
        if url.scheme() == "tel" {
            let same = !self.links.phone_key.is_empty()
                && phone_key(&percent_decode(url.path())) == self.links.phone_key;
            let right = self.links.tel.clone().unwrap_or_default();
            if same {
                self.not_allowed(|| format!("write the phone link exactly as {right}, not {raw}"));
            } else {
                self.sink.push_lazy(Code::PhoneMismatch, Some(file), || {
                    format!("tel link {raw} is not the business number ({right})")
                });
            }
        } else if whatsapp {
            let right = self.links.wa.clone().unwrap_or_default();
            let greeting = self.links.wa_greeting.clone();
            let digits: String = url
                .path()
                .trim_start_matches('/')
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let same = host == "wa.me"
                && !digits.is_empty()
                && self.links.wa_key.as_deref() == Some(phone_key(&digits).as_str());
            if same {
                self.not_allowed(|| match &greeting {
                    Some(g) => {
                        format!("write the WhatsApp link exactly as {right} or {g}, not {raw}")
                    }
                    None => format!("write the WhatsApp link exactly as {right}, not {raw}"),
                });
            } else {
                self.sink.push_lazy(Code::PhoneMismatch, Some(file), || {
                    format!("WhatsApp link {raw} is not the business link ({right})")
                });
            }
        } else {
            self.not_allowed(|| {
                format!(
                    "link {raw} is not allowed: only the business phone, WhatsApp, email and Facebook page may be linked"
                )
            });
        }
    }

    /// Judge a whole stylesheet or declaration list (a style element, a
    /// style attribute or a css file): the character and url rules of
    /// [`Ctx::css`], then the property allow-list of `allow`.
    pub(super) fn stylesheet(&mut self, text: &str) {
        self.css(text);
        if !self.over {
            self.css_properties(text);
        }
    }

    /// Every at-rule must be on the list, and every declaration's property too.
    ///
    /// The text is cut at every `{`, `;` and `}`, with no notion of strings:
    /// the cut points include every one a browser uses, so a declaration the
    /// browser sees always starts a piece, and a string that holds a `;` only
    /// makes the checker look at more pieces, never fewer.
    fn css_properties(&mut self, text: &str) {
        let b = text.as_bytes();
        let mut from = 0;
        while let Some(off) = b[from..].iter().position(|&c| c == b'@') {
            if !self.charge() {
                return;
            }
            let start = from + off + 1;
            let len = b[start..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'-')
                .count();
            let name = text[start..start + len].to_ascii_lowercase();
            if !allow::CSS_AT_RULES.contains(&name.as_str()) {
                self.not_allowed(|| format!("the css rule @{name} is not allowed"));
            }
            from = start + len;
        }
        let mut piece = 0;
        for (k, &c) in b.iter().enumerate() {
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
        let piece = piece.trim_matches(|c| matches!(c, ' ' | '\n'));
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
            return;
        }
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "box-shadow" | "text-shadow"
        ) {
            let value = &piece[colon + 1..];
            if find_ci(value, 0, "var(").is_some() {
                self.not_allowed(|| format!("{name} may not use var()"));
            } else if shadow_layers(value) > allow::CSS_SHADOW_LAYERS {
                self.not_allowed(|| {
                    format!(
                        "{name} may have at most {} layers",
                        allow::CSS_SHADOW_LAYERS
                    )
                });
            }
        }
    }

    /// Judge css text (a style attribute, a style body, a css file, or any
    /// attribute holding `url(`).
    ///
    /// A character-level allow-list on the raw text, with no comment or string
    /// state deciding anything: only printable ASCII, spaces and newlines; no
    /// backslash, no `/*`, no `//`, no `@import`. Every `url(`, `src(`,
    /// `image(` and `image-set(` found anywhere in the text (a plain substring
    /// scan, so nothing can hide one) must name a local file written as
    /// `^\s*(["']?)(\.?/)?[A-Za-z0-9_\-./]+\1\s*$`.
    pub(super) fn css(&mut self, css: &str) {
        if let Some(c) = css_bad_char(css) {
            self.not_allowed(|| {
                format!(
                    "css may only hold printable ASCII, spaces and newlines, and no backslash (found U+{:04X})",
                    u32::from(c)
                )
            });
        }
        if css.contains("/*") {
            self.not_allowed(|| "css comments are not allowed".to_string());
        }
        // Keep scanning after these: a remote url is then named by its own code.
        if css.contains("//") {
            self.not_allowed(|| "css may not contain //".to_string());
        }
        if find_ci(css, 0, "@import").is_some() {
            self.not_allowed(|| "@import is not allowed in css".to_string());
        }
        for function in ["url(", "src(", "image("] {
            self.css_arguments(css, function);
            if self.over {
                return;
            }
        }
        self.css_image_sets(css);
    }

    /// Judge the argument of every `function` call in `text`.
    fn css_arguments(&mut self, text: &str, function: &str) {
        let b = text.as_bytes();
        let mut from = 0;
        while let Some(at) = find_ci(text, from, function) {
            if !self.charge() {
                return;
            }
            let start = at + function.len();
            from = start;
            let window = &b[start..b.len().min(start + CSS_ARGUMENT_CAP)];
            let Some(len) = window.iter().position(|&c| c == b')') else {
                self.not_allowed(|| format!("a css {function} is never closed or is too long"));
                continue;
            };
            match text.get(start..start + len) {
                Some(argument) => self.css_target(argument),
                None => self.not_allowed(|| format!("a css {function} holds odd characters")),
            }
        }
    }

    /// Judge one `url(` argument, or one quoted `image-set(` target.
    fn css_target(&mut self, argument: &str) {
        match local_css_path(argument) {
            Some(path) => self.resource(path, Kind::Image, "css url", false),
            None => {
                self.not_allowed(|| {
                    format!("a css url may only name a local file like assets/logo.png: {argument}")
                });
                // Also name a remote target by its own code.
                let loose = argument.trim_matches(|c| matches!(c, ' ' | '\n' | '"' | '\''));
                self.resource(loose, Kind::Image, "css url", false);
            }
        }
    }

    /// Judge every `image-set(`: each entry is a quoted local file or a
    /// `url(` (judged on its own) and at most one `1x` style resolution.
    fn css_image_sets(&mut self, text: &str) {
        const NAME: &str = "image-set(";
        let b = text.as_bytes();
        let mut from = 0;
        while let Some(at) = find_ci(text, from, NAME) {
            if !self.charge() {
                return;
            }
            let start = at + NAME.len();
            from = start;
            let end = b.len().min(start + CSS_IMAGE_SET_CAP);
            let mut depth = 1usize;
            let mut close = None;
            for (k, &c) in b[start..end].iter().enumerate() {
                match c {
                    b'(' => depth += 1,
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(start + k);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let body = close.and_then(|c| text.get(start..c));
            let Some(body) = body else {
                self.not_allowed(|| "a css image-set( is never closed or is too long".to_string());
                continue;
            };
            for entry in body.split(',') {
                self.css_image_set_entry(entry);
                if self.over {
                    return;
                }
            }
        }
    }

    fn css_image_set_entry(&mut self, entry: &str) {
        let t = entry.trim_matches(|c| matches!(c, ' ' | '\n'));
        let rest = match t.as_bytes().first() {
            Some(&q @ (b'"' | b'\'')) => match t[1..].find(char::from(q)) {
                Some(close) => {
                    self.css_target(&t[..close + 2]);
                    &t[close + 2..]
                }
                None => {
                    self.not_allowed(|| "a css string in image-set( is never closed".to_string());
                    return;
                }
            },
            // The url( inside is judged by the scan for url( on its own.
            _ if find_ci(t, 0, "url(") == Some(0) => t.find(')').map_or("", |c| &t[c + 1..]),
            _ => {
                self.not_allowed(|| format!("an image-set( entry must be a local file: {t}"));
                return;
            }
        };
        let mut tokens = rest.split_whitespace();
        let resolution_ok = |tok: &str| {
            tok.strip_suffix('x').is_some_and(|n| {
                !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit() || c == b'.')
            })
        };
        let ok = match (tokens.next(), tokens.next()) {
            (None, _) => true,
            (Some(tok), None) => resolution_ok(tok),
            _ => false,
        };
        if !ok {
            self.not_allowed(|| {
                format!("an image-set( entry may only add a resolution like 2x: {t}")
            });
        }
    }
}

/// Layers in a shadow value: its top-level comma-separated parts.
fn shadow_layers(value: &str) -> usize {
    let mut depth = 0usize;
    let mut layers = 1usize;
    for c in value.bytes() {
        match c {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => layers += 1,
            _ => {}
        }
    }
    layers
}

/// Longest `url(` argument that is looked at.
const CSS_ARGUMENT_CAP: usize = 512;
/// Longest `image-set(` body that is looked at.
const CSS_IMAGE_SET_CAP: usize = 512;

/// The first character css may not hold: anything but printable ASCII, a space
/// or a newline, and a backslash.
fn css_bad_char(css: &str) -> Option<char> {
    let at = css
        .bytes()
        .position(|b| !(b == b'\n' || (0x20..0x7f).contains(&b)) || b == b'\\')?;
    css[at..].chars().next()
}

/// The path named by a `url(` argument, when it is exactly
/// `^\s*(["']?)(\.?/)?[A-Za-z0-9_\-./]+\1\s*$` (the optional leading `./` or
/// `/` is part of the character class) with no `//`.
fn local_css_path(argument: &str) -> Option<&str> {
    let t = argument.trim_matches(|c| matches!(c, ' ' | '\n'));
    let inner = match t.as_bytes().first() {
        Some(&q @ (b'"' | b'\'')) => {
            if t.len() >= 2 && t.as_bytes()[t.len() - 1] == q {
                &t[1..t.len() - 1]
            } else {
                return None;
            }
        }
        _ => t,
    };
    let plain = !inner.is_empty()
        && inner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'/'));
    (plain && !inner.contains("//")).then_some(inner)
}

/// Index of the first `needle` (ASCII, lower case) at or after `from`, ignoring
/// ASCII case. No copy of the text is made.
pub(super) fn find_ci(text: &str, from: usize, needle: &str) -> Option<usize> {
    let h = text.as_bytes();
    let n = needle.as_bytes();
    let first = n[0];
    let mut k = from;
    while k + n.len() <= h.len() {
        let off = h[k..=h.len() - n.len()]
            .iter()
            .position(|c| c.to_ascii_lowercase() == first)?;
        let at = k + off;
        if h[at..at + n.len()].eq_ignore_ascii_case(n) {
            return Some(at);
        }
        k = at + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_are_classified() {
        assert_eq!(classify_resource("/a"), Res::RootRelative);
        assert_eq!(classify_resource("//a"), Res::Remote);
        assert_eq!(classify_resource("/ /a"), Res::RootRelative);
        assert_eq!(classify_resource("HTTPS://a"), Res::Remote);
        assert_eq!(classify_resource("#top"), Res::Fragment);
        assert_eq!(classify_resource(""), Res::Bad("is empty"));
        assert!(matches!(classify_resource("data:x"), Res::Bad(_)));
        assert!(matches!(classify_resource("javascript:x"), Res::Bad(_)));
        assert!(matches!(classify_resource("a/b:c.png"), Res::Bad(_)));
        assert!(matches!(classify_resource("?x"), Res::Bad(_)));
        assert_eq!(
            classify_resource("a/b.html?x#y"),
            Res::Path("a/b.html".into())
        );
        assert!(has_hidden_characters("a\tb"));
        assert!(has_hidden_characters(" a"));
        assert!(has_hidden_characters("a\\b"));
        assert!(!has_hidden_characters("a b.png"));
        // After cleaning, a backslash host is a remote host.
        assert_eq!(classify_resource(&clean_url("\\\\a")), Res::Remote);
        assert_eq!(classify_resource(&clean_url("/\\a")), Res::Remote);
    }

    #[test]
    fn resolve_handles_dots_and_directories() {
        assert_eq!(resolve("", "a/../b.html").as_deref(), Some("b.html"));
        assert_eq!(resolve("x", "../b.html").as_deref(), Some("b.html"));
        assert_eq!(resolve("x", "../../b.html"), None);
        assert_eq!(resolve("", "sub/").as_deref(), Some("sub/index.html"));
        assert_eq!(resolve("", "./").as_deref(), Some("index.html"));
        assert_eq!(resolve("", "a%20b.html").as_deref(), Some("a b.html"));
        assert_eq!(
            resolve("", "cafe\u{301}.png").as_deref(),
            Some("caf\u{e9}.png")
        );
    }

    #[test]
    fn css_targets_follow_the_pattern() {
        for ok in [
            "assets/logo.png",
            " 'assets/logo.png' ",
            "\"./a.png\"",
            "/a.png",
            "a_b-c.d/e.png",
            "\n a.png \n",
        ] {
            assert!(local_css_path(ok).is_some(), "{ok:?}");
        }
        for bad in [
            "",
            " ",
            "''",
            "'a.png",
            "a.png'",
            "'a.png\"",
            "a b.png",
            "a//b.png",
            "//a.png",
            "http://a",
            "a:b",
            "a.png?x",
            "a.png#x",
            "a%20b.png",
            "\"a.png\" 1x",
            "a\tb.png",
            "#frag",
            "data:x",
            "'a.png'x",
        ] {
            assert!(local_css_path(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn css_characters_are_printable_ascii() {
        assert_eq!(css_bad_char("a{b:c}\n x"), None);
        assert_eq!(css_bad_char("a\tb"), Some('\t'));
        assert_eq!(css_bad_char("a\\b"), Some('\\'));
        assert_eq!(css_bad_char("a\u{200b}b"), Some('\u{200b}'));
        assert_eq!(css_bad_char("a\u{a0}b"), Some('\u{a0}'));
        assert_eq!(css_bad_char("a\rb"), Some('\r'));
        assert_eq!(css_bad_char("a\u{7f}b"), Some('\u{7f}'));
    }
}
