//! html and css content.
//!
//! The checker does not try to mirror a browser's parser. Bundles come from
//! our own Designer, so it accepts a strict subset of html and reports
//! everything outside the subset as a blocking finding (`html_not_allowed`):
//!
//! - valid UTF-8 only, no byte order mark, no control characters other than
//!   tab, line feed, carriage return and form feed;
//! - `<meta charset="utf-8">` as the first element of `<head>`, inside the
//!   first 1024 bytes, and no other charset declaration;
//! - no comments, CDATA, processing instructions or `<!` constructs, except one
//!   `<!doctype html>` at the start;
//! - none of plaintext, xmp, noembed, noframes, noscript, iframe, frame,
//!   frameset, object, embed, applet, base, math, template, textarea, form,
//!   input;
//! - `title` only inside `head`; `script` only as `<script src="..."></script>`
//!   with an empty body; no `<` inside a `style` or `title` body;
//! - `svg` with an allow-list of elements only;
//! - well-formed nesting: every end tag closes the innermost open element,
//!   nothing is left open, depth at most 256.
//!
//! Inside the subset the tokenizer below and a browser see the same document,
//! so a desync cannot hide anything. The tokenizer is linear in its input and
//! builds no tree. Tokens, url checks, attributes per tag, attribute value
//! length and nesting depth are capped; passing a cap stops the file with
//! `html_too_complex`.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;

use markup5ever::data::{C1_REPLACEMENTS, NAMED_ENTITIES};

use super::files::{nfc, Names};
use super::Sink;
use crate::{Bundle, BusinessFacts, Code, Limits};

const EM_DASH: char = '\u{2014}';
/// Most entries read from one `srcset`.
const SRCSET_CAP: usize = 200;
/// Most distinct tel or WhatsApp links kept for the facts check.
const SUMMARY_CAP: usize = 100;
/// Bytes at the start of a page in which `<meta charset>` must end.
const CHARSET_WINDOW: usize = 1024;

/// Elements the subset refuses.
const BANNED: &[&str] = &[
    "plaintext",
    "xmp",
    "noembed",
    "noframes",
    "noscript",
    "iframe",
    "frame",
    "frameset",
    "object",
    "embed",
    "applet",
    "base",
    "math",
    "template",
    "textarea",
    "form",
    "input",
];

/// The only elements allowed inside `<svg>`.
const SVG_ALLOWED: &[&str] = &[
    "svg",
    "g",
    "path",
    "circle",
    "rect",
    "line",
    "polyline",
    "polygon",
    "ellipse",
    "defs",
    "lineargradient",
    "radialgradient",
    "stop",
    "clippath",
    "mask",
    "symbol",
    "use",
];

/// Elements without content or end tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Tags that do not break words: no space is put between their text and the
/// text next to them.
const INLINE_TAGS: &[&str] = &[
    "a", "abbr", "b", "bdi", "bdo", "cite", "code", "data", "dfn", "em", "i", "kbd", "mark", "q",
    "s", "samp", "small", "span", "strong", "sub", "sup", "time", "u", "var",
];

/// What the pages said about contact details and the name. `facts::judge`
/// turns this into findings.
#[derive(Default)]
pub(crate) struct Summary {
    /// Distinct `tel:` links: file and the number as written (percent-decoded).
    pub(crate) tel: Vec<(String, String)>,
    /// More than [`SUMMARY_CAP`] distinct tel links were seen.
    pub(crate) tel_overflow: bool,
    /// Distinct WhatsApp links: file and the digits of its number, if any.
    pub(crate) whatsapp: Vec<(String, Option<String>)>,
    /// More than [`SUMMARY_CAP`] distinct WhatsApp links were seen.
    pub(crate) whatsapp_overflow: bool,
    /// The business name was found in the words of at least one page.
    pub(crate) name_found: bool,
}

/// How a reference is used, which decides what a remote or missing target means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// A link to another page or file: must exist, remote is fine.
    Nav,
    /// Code or styles: remote is `remote_script`.
    Script,
    /// A frame or embed: remote is `remote_script`.
    Frame,
    /// An image or media file: remote is `hotlinked_image`.
    Image,
    /// A form target: remote is `external_form`.
    Form,
    /// Anything else with an href: only the root-relative rule applies.
    Plain,
}

enum UrlKind {
    /// Empty, fragment-only or query-only: the page itself.
    SelfRef,
    /// Another scheme that is neither http nor a file (mailto, tel, data).
    Special,
    /// http(s), ftp, ws, file or `//host`.
    Remote,
    /// Starts with a single slash.
    RootRelative,
    /// A path inside the bundle (query and fragment removed).
    Relative(String),
}

/// Browsers drop tabs and newlines inside urls, trim leading control
/// characters and spaces, and read a backslash as a slash. Do the same, so
/// none of them can hide a scheme or a host.
fn clean_url(raw: &str) -> String {
    let no_breaks: String = raw
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    no_breaks
        .trim_matches(|c: char| c <= ' ')
        .replace('\\', "/")
}

fn classify(raw: &str) -> UrlKind {
    let url = clean_url(raw);
    if url.is_empty() || url.starts_with('#') || url.starts_with('?') {
        return UrlKind::SelfRef;
    }
    if url.starts_with("//") {
        return UrlKind::Remote;
    }
    if url.starts_with('/') {
        return UrlKind::RootRelative;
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
            let s = scheme.to_ascii_lowercase();
            return match s.as_str() {
                "http" | "https" | "ftp" | "ftps" | "ws" | "wss" | "file" => UrlKind::Remote,
                _ => UrlKind::Special,
            };
        }
    }
    let end = url.find(['?', '#']).unwrap_or(url.len());
    UrlKind::Relative(url[..end].to_string())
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
fn resolve(dir_nfc: &str, path: &str) -> Option<String> {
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
struct Ctx<'a> {
    file: &'a str,
    dir_nfc: String,
    names: &'a Names,
    sink: &'a mut Sink,
    /// Relative targets already judged (found or reported).
    judged: HashSet<String>,
    /// Tokens and url checks used so far in this file.
    used: &'a Cell<usize>,
    limit: usize,
    /// The budget ran out; the caller must stop.
    over: bool,
}

impl Ctx<'_> {
    /// Charge one check to the budget. False when it is spent.
    fn charge(&mut self) -> bool {
        let n = self.used.get() + 1;
        self.used.set(n);
        if n > self.limit {
            self.over = true;
            return false;
        }
        true
    }

    fn not_allowed(&mut self, detail: impl FnOnce() -> String) {
        let file = self.file;
        self.sink
            .push_lazy(Code::HtmlNotAllowed, Some(file), detail);
    }

    fn url(&mut self, raw: &str, role: Role, what: &str) {
        if !self.charge() {
            return;
        }
        let file = self.file;
        match classify(raw) {
            UrlKind::SelfRef | UrlKind::Special => {}
            UrlKind::RootRelative => {
                self.sink.push_lazy(Code::RootRelativeLink, Some(file), || {
                    format!("{what} starts with a single slash: {raw}")
                })
            }
            UrlKind::Remote => {
                let (code, why) = match role {
                    Role::Script | Role::Frame => {
                        (Code::RemoteScript, "loads code from another host")
                    }
                    Role::Image => (Code::HotlinkedImage, "loads a file from another host"),
                    Role::Form => (Code::ExternalForm, "posts to another host"),
                    Role::Nav | Role::Plain => return,
                };
                self.sink
                    .push_lazy(code, Some(file), || format!("{what} {why}: {raw}"));
            }
            UrlKind::Relative(path) => {
                if matches!(role, Role::Form | Role::Plain) || self.judged.contains(&path) {
                    return;
                }
                let found = resolve(&self.dir_nfc, &path).is_some_and(|p| self.names.has_key(&p));
                if !found {
                    self.sink.push_lazy(Code::BrokenLink, Some(file), || {
                        format!("{what} points at nothing in the bundle: {raw}")
                    });
                }
                self.judged.insert(path);
            }
        }
    }
}

fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Strict text decoding for html and css: valid UTF-8, no byte order mark, no
/// control characters except tab, line feed, carriage return and form feed.
/// A browser decides the encoding of a file by its first bytes, so anything
/// else could show the browser a different document than the checker reads.
fn read_text<'b>(ctx: &mut Ctx<'_>, bytes: &'b [u8], kind: &str) -> Option<&'b str> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        ctx.not_allowed(|| format!("{kind} is not valid UTF-8"));
        return None;
    };
    if text.starts_with('\u{feff}') {
        ctx.not_allowed(|| format!("{kind} starts with a byte order mark"));
        return None;
    }
    if let Some(c) = text
        .chars()
        .find(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
    {
        ctx.not_allowed(|| format!("{kind} has the control character U+{:04X}", c as u32));
        return None;
    }
    Some(text)
}

/// Scan every html and css file that has a safe name and was loaded.
pub(crate) fn scan_all(
    bundle: &Bundle,
    limits: &Limits,
    facts: &BusinessFacts,
    names: &Names,
    sink: &mut Sink,
) -> Summary {
    let mut summary = Summary::default();
    let wanted = normalize_name(&facts.name);
    let mut budget = limits.max_html_tokens_total;
    for (name, bytes) in bundle.files() {
        if !names.has(name)
            || u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limits.max_file_bytes
        {
            continue;
        }
        let ext = Limits::extension_of(name);
        if ext != "html" && ext != "css" {
            continue;
        }
        let used = Cell::new(0usize);
        let mut ctx = Ctx {
            file: name,
            dir_nfc: nfc(dir_of(name)).into_owned(),
            names,
            sink,
            judged: HashSet::new(),
            used: &used,
            limit: limits.max_html_tokens.min(budget),
            over: false,
        };
        if ext == "html" {
            scan_page(&mut ctx, bytes, &wanted, limits, budget, &mut summary);
        } else if let Some(text) = read_text(&mut ctx, bytes, "css file") {
            scan_css(&mut ctx, text);
            if ctx.over {
                let limit = ctx.limit;
                let file = ctx.file;
                ctx.sink.push(
                    Code::HtmlTooComplex,
                    Some(file),
                    &format!("more than {limit} url references in one file"),
                );
            }
        }
        budget = budget.saturating_sub(used.get());
    }
    summary
}

// ---------------------------------------------------------------------------
// The tokenizer
// ---------------------------------------------------------------------------

/// Hard caps for one file.
struct Caps {
    max_tokens: usize,
    max_attrs: usize,
    max_value: usize,
}

#[derive(Debug, PartialEq, Eq)]
enum Abort {
    Tokens,
    Attributes,
    Value,
    Depth,
}

struct Attr<'a> {
    name: Cow<'a, str>,
    value: Cow<'a, str>,
}

enum Event<'e> {
    /// Text between tags, character references not yet decoded.
    Text(&'e str),
    /// The text of a `script`, `style` or `title` element.
    RawText {
        tag: &'e str,
        text: &'e str,
    },
    Start {
        name: &'e str,
        attrs: &'e [Attr<'e>],
        self_closing: bool,
        /// Byte offsets of the `<` and of the end of the tag.
        at: usize,
        end: usize,
    },
    End {
        name: &'e str,
    },
    /// `<!doctype ...>`; `valid` only for `<!doctype html>`.
    Doctype {
        valid: bool,
    },
    /// Markup the subset does not allow, in plain words.
    Violation(&'static str),
}

fn is_ws(c: u8) -> bool {
    matches!(c, b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

fn lower(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|c| c.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

fn bump(tokens: &Cell<usize>, max: usize) -> Result<(), Abort> {
    let n = tokens.get() + 1;
    tokens.set(n);
    if n > max {
        Err(Abort::Tokens)
    } else {
        Ok(())
    }
}

/// Index after the `>` that ends a bogus comment or doctype, or the end.
fn bogus_end(b: &[u8], from: usize) -> usize {
    b.get(from..)
        .and_then(|rest| rest.iter().position(|&c| c == b'>'))
        .map_or(b.len(), |off| from + off + 1)
}

/// Index after the end of a comment whose body starts at `body`.
fn comment_end(b: &[u8], body: usize) -> usize {
    let n = b.len();
    if body >= n {
        return n;
    }
    if b[body] == b'>' {
        return body + 1;
    }
    if b[body..].starts_with(b"->") {
        return body + 2;
    }
    let mut k = body;
    while let Some(off) = b[k..].iter().position(|&c| c == b'-') {
        let p = k + off;
        if b[p..].starts_with(b"-->") {
            return p + 3;
        }
        if b[p..].starts_with(b"--!>") {
            return p + 4;
        }
        k = p + 1;
    }
    n
}

/// Index of the `<` of the first `</name` followed by a space, `/` or `>`, or
/// the end of the input.
fn raw_end(b: &[u8], from: usize, name: &[u8]) -> usize {
    let mut k = from;
    while let Some(off) = b.get(k..).and_then(|r| r.iter().position(|&c| c == b'<')) {
        let p = k + off;
        let after = p + 2 + name.len();
        if b.get(p + 1) == Some(&b'/')
            && b.len() > after
            && b[p + 2..after].eq_ignore_ascii_case(name)
            && (is_ws(b[after]) || b[after] == b'/' || b[after] == b'>')
        {
            return p;
        }
        k = p + 1;
    }
    b.len()
}

/// Parse a tag whose name starts at `name_start`. Fills `attrs`. Returns the
/// end of the name, the self-closing flag and the index after the tag, or
/// `None` when the input ends inside the tag.
fn parse_tag<'a>(
    src: &'a str,
    name_start: usize,
    attrs: &mut Vec<Attr<'a>>,
    caps: &Caps,
) -> Result<Option<(usize, bool, usize)>, Abort> {
    let b = src.as_bytes();
    let n = b.len();
    attrs.clear();
    let mut pos = name_start;
    while pos < n && !is_ws(b[pos]) && b[pos] != b'/' && b[pos] != b'>' {
        pos += 1;
    }
    let name_end = pos;
    let mut seen = 0usize;
    loop {
        while pos < n && is_ws(b[pos]) {
            pos += 1;
        }
        if pos >= n {
            return Ok(None);
        }
        match b[pos] {
            b'>' => return Ok(Some((name_end, false, pos + 1))),
            b'/' => {
                if b.get(pos + 1) == Some(&b'>') {
                    return Ok(Some((name_end, true, pos + 2)));
                }
                pos += 1;
                continue;
            }
            _ => {}
        }
        let ns = pos;
        if b[pos] == b'=' {
            pos += 1;
        }
        while pos < n && !is_ws(b[pos]) && !matches!(b[pos], b'/' | b'>' | b'=') {
            pos += 1;
        }
        let name = &src[ns..pos];
        while pos < n && is_ws(b[pos]) {
            pos += 1;
        }
        if pos >= n {
            return Ok(None);
        }
        let mut value = "";
        if b[pos] == b'=' {
            pos += 1;
            while pos < n && is_ws(b[pos]) {
                pos += 1;
            }
            if pos >= n {
                return Ok(None);
            }
            match b[pos] {
                q @ (b'"' | b'\'') => {
                    let vs = pos + 1;
                    match b[vs..].iter().position(|&c| c == q) {
                        None => return Ok(None),
                        Some(off) => {
                            value = &src[vs..vs + off];
                            pos = vs + off + 1;
                        }
                    }
                }
                b'>' => {}
                _ => {
                    let vs = pos;
                    while pos < n && !is_ws(b[pos]) && b[pos] != b'>' {
                        pos += 1;
                    }
                    value = &src[vs..pos];
                }
            }
        }
        seen += 1;
        if seen > caps.max_attrs {
            return Err(Abort::Attributes);
        }
        if value.len() > caps.max_value {
            return Err(Abort::Value);
        }
        let lname = lower(name);
        if !attrs.iter().any(|a| a.name == lname) {
            attrs.push(Attr {
                name: lname,
                value: decode_refs(value, true),
            });
        }
    }
}

/// Run the tokenizer over `src`, calling `on` for each event. `tokens` counts
/// every token made and is shared with the url checks.
fn tokenize<F: FnMut(Event<'_>) -> Result<(), Abort>>(
    src: &str,
    caps: &Caps,
    tokens: &Cell<usize>,
    mut on: F,
) -> Result<(), Abort> {
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    let mut attrs: Vec<Attr<'_>> = Vec::new();

    while i < n {
        // Text up to the next real `<`.
        let mut j = i;
        let found_markup = loop {
            match b[j..].iter().position(|&c| c == b'<') {
                None => {
                    j = n;
                    break false;
                }
                Some(off) => {
                    let p = j + off;
                    match b.get(p + 1) {
                        Some(c) if c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?') => {
                            j = p;
                            break true;
                        }
                        _ => j = p + 1,
                    }
                }
            }
        };
        if j > i {
            bump(tokens, caps.max_tokens)?;
            on(Event::Text(&src[i..j]))?;
        }
        if !found_markup {
            break;
        }
        i = j;
        match b[i + 1] {
            b'!' => {
                bump(tokens, caps.max_tokens)?;
                let rest = &b[i + 2..];
                if rest.len() >= 7 && rest[..7].eq_ignore_ascii_case(b"doctype") {
                    let end = bogus_end(b, i + 2);
                    let closed = end > i + 9 && b[end - 1] == b'>';
                    let valid = closed
                        && src[i + 9..end - 1]
                            .trim_matches(|c: char| c.is_ascii() && is_ws(c as u8))
                            .eq_ignore_ascii_case("html");
                    on(Event::Doctype { valid })?;
                    i = end;
                } else if rest.starts_with(b"--") {
                    on(Event::Violation("a comment"))?;
                    i = comment_end(b, i + 4);
                } else if rest.starts_with(b"[CDATA[") {
                    on(Event::Violation("a CDATA section"))?;
                    i = bogus_end(b, i + 2);
                } else {
                    on(Event::Violation("a markup declaration"))?;
                    i = bogus_end(b, i + 2);
                }
            }
            b'?' => {
                bump(tokens, caps.max_tokens)?;
                on(Event::Violation("a processing instruction"))?;
                i = bogus_end(b, i + 2);
            }
            b'/' => match b.get(i + 2) {
                None => {
                    on(Event::Violation("a tag cut off by the end of the file"))?;
                    i = n;
                }
                Some(c) if c.is_ascii_alphabetic() => {
                    bump(tokens, caps.max_tokens)?;
                    match parse_tag(src, i + 2, &mut attrs, caps)? {
                        None => {
                            on(Event::Violation("a tag cut off by the end of the file"))?;
                            i = n;
                        }
                        Some((name_end, _, end)) => {
                            let name = lower(&src[i + 2..name_end]);
                            on(Event::End { name: &name })?;
                            i = end;
                        }
                    }
                }
                Some(b'>') => {
                    bump(tokens, caps.max_tokens)?;
                    on(Event::Violation("an empty end tag"))?;
                    i += 3;
                }
                Some(_) => {
                    bump(tokens, caps.max_tokens)?;
                    on(Event::Violation("an invalid end tag"))?;
                    i = bogus_end(b, i + 2);
                }
            },
            _ => {
                bump(tokens, caps.max_tokens)?;
                match parse_tag(src, i + 1, &mut attrs, caps)? {
                    None => {
                        on(Event::Violation("a tag cut off by the end of the file"))?;
                        i = n;
                    }
                    Some((name_end, self_closing, end)) => {
                        let name = lower(&src[i + 1..name_end]);
                        on(Event::Start {
                            name: &name,
                            attrs: &attrs,
                            self_closing,
                            at: i,
                            end,
                        })?;
                        i = end;
                        if matches!(name.as_ref(), "script" | "style" | "title") {
                            let stop = raw_end(b, i, name.as_bytes());
                            if stop > i {
                                bump(tokens, caps.max_tokens)?;
                                on(Event::RawText {
                                    tag: &name,
                                    text: &src[i..stop],
                                })?;
                            }
                            i = stop;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Decode character references. In attribute values a reference without its
/// semicolon is left alone when `=` or a letter or digit follows, as browsers do.
fn decode_refs(s: &str, in_attr: bool) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut last = 0usize;
    let mut i = 0usize;
    while let Some(off) = b[i..].iter().position(|&c| c == b'&') {
        let amp = i + off;
        out.push_str(&s[last..amp]);
        match decode_one(s, amp, in_attr) {
            Some((c1, c2, next)) => {
                out.push(c1);
                if let Some(c2) = c2 {
                    out.push(c2);
                }
                i = next;
                last = next;
            }
            None => {
                out.push('&');
                i = amp + 1;
                last = amp + 1;
            }
        }
    }
    out.push_str(&s[last..]);
    Cow::Owned(out)
}

fn decode_one(s: &str, amp: usize, in_attr: bool) -> Option<(char, Option<char>, usize)> {
    let b = s.as_bytes();
    if b.get(amp + 1) == Some(&b'#') {
        let (radix, mut p) = match b.get(amp + 2) {
            Some(b'x' | b'X') => (16u32, amp + 3),
            _ => (10u32, amp + 2),
        };
        let digits_start = p;
        let mut v: u32 = 0;
        while let Some(d) = b.get(p).and_then(|&c| (c as char).to_digit(radix)) {
            v = v.saturating_mul(radix).saturating_add(d);
            p += 1;
        }
        if p == digits_start {
            return None;
        }
        if b.get(p) == Some(&b';') {
            p += 1;
        }
        let c = match v {
            0 => '\u{fffd}',
            0x80..=0x9f => C1_REPLACEMENTS[(v - 0x80) as usize]
                .or_else(|| char::from_u32(v))
                .unwrap_or('\u{fffd}'),
            _ => char::from_u32(v).unwrap_or('\u{fffd}'),
        };
        return Some((c, None, p));
    }
    let start = amp + 1;
    let mut end = start;
    while end < b.len() && end - start < 32 && b[end].is_ascii_alphanumeric() {
        end += 1;
    }
    if end == start {
        return None;
    }
    // Names without a semicolon are the old ones, six letters at most; a name
    // with a semicolon is looked up whole. So at most six lookups, not thirty.
    let run = end - start;
    let with_semicolon = usize::from(b.get(end) == Some(&b';'));
    let tries = std::iter::once(run + with_semicolon)
        .filter(|_| with_semicolon == 1)
        .chain((2..=run.min(6)).rev());
    for l in tries {
        let key = &s[start..start + l];
        let Some(&(c1, c2)) = NAMED_ENTITIES.get(key) else {
            continue;
        };
        if c1 == 0 {
            continue;
        }
        let next = start + l;
        if in_attr && !key.ends_with(';') {
            if let Some(&after) = b.get(next) {
                if after == b'=' || after.is_ascii_alphanumeric() {
                    return None;
                }
            }
        }
        let first = char::from_u32(c1)?;
        return Some((first, (c2 != 0).then(|| char::from_u32(c2)).flatten(), next));
    }
    None
}

// ---------------------------------------------------------------------------
// One page
// ---------------------------------------------------------------------------

/// What an attribute refers to, if it is one of the url-bearing attributes.
fn url_role(tag: &str, attr: &str, rel: &str) -> Option<Role> {
    Some(match attr {
        "href" | "xlink:href" => match tag {
            "a" | "area" => Role::Nav,
            "link" => link_role(rel),
            "script" => Role::Script,
            "image" | "use" | "feimage" => Role::Image,
            _ => Role::Plain,
        },
        "src" => match tag {
            "script" => Role::Script,
            "iframe" | "frame" | "embed" => Role::Frame,
            _ => Role::Image,
        },
        "srcset" | "imagesrcset" | "background" | "poster" | "lowsrc" | "icon" => Role::Image,
        "data" => Role::Frame,
        "action" | "formaction" => Role::Form,
        "ping" | "manifest" => Role::Script,
        "cite" | "longdesc" | "usemap" => Role::Nav,
        _ => return None,
    })
}

struct Page<'p, 'c> {
    ctx: &'p mut Ctx<'c>,
    summary: &'p mut Summary,
    max_depth: usize,
    visible: String,
    has_viewport: bool,
    missing_alt: usize,
    stack: Vec<String>,
    svg_depth: usize,
    head_depth: usize,
    /// A nesting error was reported; nothing more is judged about nesting.
    broken: bool,
    /// Text or an element has been seen, so a doctype is too late.
    started: bool,
    doctype_seen: bool,
    head_seen: bool,
    /// The next start tag is the first element in head.
    head_first_pending: bool,
    charset_ok: bool,
    charset_reported: bool,
    /// Offset of the accepted `<meta charset>`.
    charset_at: Option<usize>,
    seen_tel: HashSet<String>,
    seen_wa: HashSet<String>,
}

impl Page<'_, '_> {
    fn violation(&mut self, detail: impl FnOnce() -> String) {
        self.ctx.not_allowed(detail);
    }

    fn event(&mut self, ev: Event<'_>) -> Result<(), Abort> {
        match ev {
            Event::Text(t) => {
                if !self.started && t.bytes().any(|c| !is_ws(c)) {
                    self.started = true;
                }
                self.visible.push_str(&decode_refs(t, false));
            }
            Event::RawText { tag, text } => self.raw_text(tag, text),
            Event::Start {
                name,
                attrs,
                self_closing,
                at,
                end,
            } => self.start(name, attrs, self_closing, at, end)?,
            Event::End { name } => self.end(name),
            Event::Doctype { valid } => {
                if !valid {
                    self.violation(|| "only <!doctype html> is allowed".to_string());
                } else if self.started || self.doctype_seen {
                    self.violation(|| "<!doctype html> must come once, first".to_string());
                }
                self.doctype_seen = true;
            }
            Event::Violation(what) => {
                self.started = true;
                self.violation(|| format!("{what} is not allowed"));
            }
        }
        if self.ctx.over {
            return Err(Abort::Tokens);
        }
        Ok(())
    }

    fn raw_text(&mut self, tag: &str, text: &str) {
        match tag {
            "script" => {
                self.violation(|| "a script may not have a body, only a src".to_string());
            }
            "style" => {
                if text.contains('<') {
                    self.violation(|| "a style body may not contain <".to_string());
                }
                scan_css(self.ctx, text);
            }
            _ => {
                if text.contains('<') {
                    self.violation(|| "a title may not contain <".to_string());
                } else {
                    self.visible.push_str(&decode_refs(text, false));
                    self.visible.push(' ');
                }
            }
        }
    }

    fn gap(&mut self, tag: &str) {
        if !INLINE_TAGS.contains(&tag) {
            self.visible.push(' ');
        }
    }

    fn charset_rules(&mut self, tag: &str, attrs: &[Attr<'_>], at: usize, end: usize) {
        let attr = |wanted: &str| {
            attrs
                .iter()
                .find(|a| a.name == wanted)
                .map(|a| a.value.as_ref())
        };
        if self.head_first_pending {
            self.head_first_pending = false;
            let utf8 = attr("charset").is_some_and(is_utf8_label);
            if tag == "meta" && utf8 && end <= CHARSET_WINDOW {
                self.charset_ok = true;
                self.charset_at = Some(at);
            } else {
                self.charset_reported = true;
                self.violation(|| {
                    "the first element in <head> must be <meta charset=\"utf-8\"> inside the first 1024 bytes"
                        .to_string()
                });
            }
        }
        if tag == "head" && !self.head_seen {
            self.head_seen = true;
            self.head_first_pending = true;
        }
        if tag == "meta" {
            if attr("charset").is_some() && self.charset_at != Some(at) {
                self.violation(|| "a second or different charset declaration".to_string());
            }
            if attr("http-equiv").is_some_and(|v| v.trim().eq_ignore_ascii_case("content-type")) {
                let named = attr("content").and_then(charset_in_content_type);
                if named.is_some_and(|c| !c.eq_ignore_ascii_case("utf-8")) {
                    self.violation(|| {
                        "a content-type naming a charset other than utf-8".to_string()
                    });
                }
            }
        }
    }

    fn start(
        &mut self,
        tag: &str,
        attrs: &[Attr<'_>],
        self_closing: bool,
        at: usize,
        end: usize,
    ) -> Result<(), Abort> {
        self.gap(tag);
        self.started = true;
        self.charset_rules(tag, attrs, at, end);
        if BANNED.contains(&tag) {
            self.violation(|| format!("<{tag}> is not allowed"));
        }
        if self.svg_depth > 0 && !SVG_ALLOWED.contains(&tag) {
            self.violation(|| format!("<{tag}> is not allowed inside svg"));
        }
        if tag == "title" && self.head_depth == 0 {
            self.violation(|| "<title> is only allowed inside <head>".to_string());
        }
        let attr = |wanted: &str| {
            attrs
                .iter()
                .find(|a| a.name == wanted)
                .map(|a| a.value.as_ref())
        };
        match tag {
            "script" if attr("src").is_none_or(|s| s.trim().is_empty()) => {
                self.violation(|| "a script needs a src (no inline scripts)".to_string());
            }
            "img" if attr("alt").is_none() => self.missing_alt += 1,
            "meta" => {
                let meta_name = attr("name").unwrap_or("").to_ascii_lowercase();
                let content = attr("content").unwrap_or("");
                if meta_name == "viewport" {
                    let squeezed: String = content
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect::<String>()
                        .to_ascii_lowercase();
                    if squeezed.contains("width=device-width") {
                        self.has_viewport = true;
                    }
                } else if meta_name == "description" {
                    self.visible.push_str(content);
                    self.visible.push(' ');
                }
            }
            _ => {}
        }
        let rel = attr("rel").unwrap_or("");
        for a in attrs {
            let (name, value) = (a.name.as_ref(), a.value.as_ref());
            if name == "style" {
                scan_css(self.ctx, value);
                continue;
            }
            if matches!(name, "alt" | "title" | "placeholder") {
                self.visible.push_str(value);
                self.visible.push(' ');
                continue;
            }
            let Some(role) = url_role(tag, name, rel) else {
                continue;
            };
            self.note_contact(value);
            if tag == "use" && matches!(name, "href" | "xlink:href") && !is_local_id(value) {
                self.violation(|| "<use> must point at a local #id".to_string());
            }
            if matches!(name, "srcset" | "imagesrcset") {
                for entry in value.split(',').take(SRCSET_CAP) {
                    if let Some(first) = entry.split_whitespace().next() {
                        self.ctx.url(first, role, "srcset image");
                    }
                    if self.ctx.over {
                        break;
                    }
                }
            } else {
                self.ctx.url(value, role, "reference");
            }
            if self.ctx.over {
                break;
            }
        }
        self.push(tag, self_closing)
    }

    fn push(&mut self, tag: &str, self_closing: bool) -> Result<(), Abort> {
        if self.broken || VOID.contains(&tag) {
            return Ok(());
        }
        if self_closing && (tag == "svg" || self.svg_depth > 0) {
            return Ok(());
        }
        if self.stack.len() >= self.max_depth {
            return Err(Abort::Depth);
        }
        match tag {
            "svg" => self.svg_depth += 1,
            "head" => self.head_depth += 1,
            _ => {}
        }
        self.stack.push(tag.to_string());
        Ok(())
    }

    fn end(&mut self, name: &str) {
        self.gap(name);
        if VOID.contains(&name) {
            self.violation(|| format!("</{name}> ends an element that has no content"));
            return;
        }
        if self.broken {
            return;
        }
        match self.stack.last() {
            Some(top) if top == name => {
                self.stack.pop();
                match name {
                    "svg" => self.svg_depth = self.svg_depth.saturating_sub(1),
                    "head" => self.head_depth = self.head_depth.saturating_sub(1),
                    _ => {}
                }
            }
            Some(top) => {
                let top = top.clone();
                self.broken = true;
                self.violation(|| format!("</{name}> does not close the open <{top}>"));
            }
            None => {
                self.broken = true;
                self.violation(|| format!("</{name}> closes nothing"));
            }
        }
    }

    /// Record a tel: or WhatsApp link for `facts::judge`, once per file and
    /// number, at most [`SUMMARY_CAP`] in all.
    fn note_contact(&mut self, raw: &str) {
        let file = self.ctx.file;
        match contact_of(raw) {
            Contact::None => {}
            Contact::Tel(number) => {
                if self.seen_tel.contains(&number) {
                    return;
                }
                if self.summary.tel.len() >= SUMMARY_CAP {
                    self.summary.tel_overflow = true;
                } else {
                    self.seen_tel.insert(number.clone());
                    self.summary.tel.push((file.to_string(), number));
                }
            }
            Contact::WhatsApp(number) => {
                let key = number.clone().unwrap_or_default();
                if self.seen_wa.contains(&key) {
                    return;
                }
                if self.summary.whatsapp.len() >= SUMMARY_CAP {
                    self.summary.whatsapp_overflow = true;
                } else {
                    self.seen_wa.insert(key);
                    self.summary.whatsapp.push((file.to_string(), number));
                }
            }
        }
    }
}

fn is_utf8_label(v: &str) -> bool {
    v.trim_matches(|c: char| c.is_ascii() && is_ws(c as u8))
        .eq_ignore_ascii_case("utf-8")
}

/// The charset named in a content-type value such as `text/html; charset=x`.
fn charset_in_content_type(content: &str) -> Option<&str> {
    let lower = content.to_ascii_lowercase();
    let at = lower.find("charset")?;
    let rest = content[at + 7..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let rest = rest.trim_start_matches(['"', '\'']);
    let end = rest
        .find(|c: char| c == ';' || c == '"' || c == '\'' || c.is_ascii_whitespace())
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

fn is_local_id(v: &str) -> bool {
    let v = clean_url(v);
    v.len() > 1 && v.starts_with('#')
}

/// Scan one html page. Charges its tokens and url checks to `ctx.used`.
fn scan_page(
    ctx: &mut Ctx<'_>,
    bytes: &[u8],
    wanted: &str,
    limits: &Limits,
    budget: usize,
    summary: &mut Summary,
) {
    let Some(source) = read_text(ctx, bytes, "page") else {
        return;
    };
    let caps = Caps {
        max_tokens: ctx.limit,
        max_attrs: limits.max_tag_attributes,
        max_value: limits.max_attr_value_bytes,
    };
    let used = ctx.used;
    let mut page = Page {
        ctx,
        summary,
        max_depth: limits.max_html_depth,
        visible: String::new(),
        has_viewport: false,
        missing_alt: 0,
        stack: Vec::new(),
        svg_depth: 0,
        head_depth: 0,
        broken: false,
        started: false,
        doctype_seen: false,
        head_seen: false,
        head_first_pending: false,
        charset_ok: false,
        charset_reported: false,
        charset_at: None,
        seen_tel: HashSet::new(),
        seen_wa: HashSet::new(),
    };
    let outcome = tokenize(source, &caps, used, |ev| page.event(ev));
    if let Err(abort) = outcome {
        let detail = match abort {
            Abort::Tokens
                if caps.max_tokens < limits.max_html_tokens && budget < limits.max_html_tokens =>
            {
                format!(
                    "the html token budget of the whole bundle ({}) is used up",
                    limits.max_html_tokens_total
                )
            }
            Abort::Tokens => format!(
                "more than {} html tokens and url checks in one file",
                caps.max_tokens
            ),
            Abort::Attributes => format!("a tag has more than {} attributes", caps.max_attrs),
            Abort::Value => format!("an attribute value is longer than {} bytes", caps.max_value),
            Abort::Depth => format!("tags are nested more than {} deep", page.max_depth),
        };
        let file = page.ctx.file;
        page.ctx
            .sink
            .push(Code::HtmlTooComplex, Some(file), &detail);
        return;
    }
    if !page.broken {
        if let Some(open) = page.stack.last().cloned() {
            page.violation(|| format!("<{open}> is never closed"));
        }
    }
    if !page.doctype_seen {
        page.violation(|| "the page must start with <!doctype html>".to_string());
    }
    if !page.charset_ok && !page.charset_reported {
        page.violation(|| "no <meta charset=\"utf-8\"> as the first element in <head>".to_string());
    }

    let words = collapse_whitespace(&page.visible);
    page.visible = String::new();
    let file = page.ctx.file;
    if !page.has_viewport {
        page.ctx.sink.push(
            Code::MissingViewport,
            Some(file),
            "no viewport meta tag with width=device-width",
        );
    }
    for found in placeholders(&words) {
        page.ctx.sink.push(
            Code::PlaceholderText,
            Some(file),
            &format!("placeholder text left in the page: {found}"),
        );
    }
    let dashes = words.matches(EM_DASH).count();
    if dashes > 0 {
        page.ctx.sink.push(
            Code::EmDash,
            Some(file),
            &format!("{dashes} em-dash characters in the words"),
        );
    }
    if page.missing_alt > 0 {
        page.ctx.sink.push(
            Code::MissingAlt,
            Some(file),
            &format!("{} images without an alt attribute", page.missing_alt),
        );
    }
    if !wanted.is_empty() && normalize_name(&words).contains(wanted) {
        page.summary.name_found = true;
    }
}

fn link_role(rel: &str) -> Role {
    let mut role = Role::Plain;
    for token in rel.split_whitespace() {
        match token.to_ascii_lowercase().as_str() {
            "stylesheet" | "preload" | "modulepreload" | "prefetch" | "prerender" => {
                return Role::Script;
            }
            "icon" | "apple-touch-icon" | "apple-touch-icon-precomposed" | "mask-icon" => {
                role = Role::Image;
            }
            _ => {}
        }
    }
    role
}

enum Contact {
    None,
    Tel(String),
    WhatsApp(Option<String>),
}

/// Is this url a tel: or WhatsApp link, and which number does it carry?
fn contact_of(raw: &str) -> Contact {
    let url = clean_url(raw);
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("tel:") {
        return Contact::Tel(percent_decode(&url[4..]));
    }
    if lower.starts_with("whatsapp:") {
        return Contact::WhatsApp(phone_param(&lower));
    }
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("//"));
    let Some(rest) = after_scheme else {
        return Contact::None;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..host_end];
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    let path = &rest[host_end..];
    if host == "wa.me" {
        let first = path
            .trim_start_matches('/')
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        let plain = first.trim_start_matches('+');
        let number = (!plain.is_empty() && plain.bytes().all(|b| b.is_ascii_digit()))
            .then(|| plain.to_string());
        Contact::WhatsApp(number)
    } else if host == "whatsapp.com" || host.ends_with(".whatsapp.com") {
        Contact::WhatsApp(phone_param(path))
    } else {
        Contact::None
    }
}

fn phone_param(s: &str) -> Option<String> {
    let i = s.find("phone=")?;
    let n: String = s[i + 6..]
        .chars()
        .skip_while(|c| *c == '+')
        .take_while(char::is_ascii_digit)
        .collect();
    (!n.is_empty()).then_some(n)
}

fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Lower case, curly quotes made straight, whitespace collapsed. One pass,
/// one allocation.
pub(crate) fn normalize_name(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pending_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        match c {
            '\u{2018}' | '\u{2019}' | '\u{00b4}' => out.push('\''),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Placeholder text a person would never mean to ship: lorem ipsum, a
/// bracketed ALL CAPS token such as `[COMPANY NAME]`, and `{{ tokens }}`.
/// At most five, each once. One forward pass: every byte is looked at a bounded
/// number of times.
pub(crate) fn placeholders(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut add = |make: &dyn Fn() -> String| {
        if out.len() < 5 {
            let s = make();
            if !out.contains(&s) {
                out.push(s);
            }
        }
    };
    // Where the first still-open `{{` began.
    let mut mustache: Option<usize> = None;
    let mut lorem = false;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'[' => {
                let mut j = i + 1;
                let limit = (i + 42).min(b.len());
                let mut caps = 0;
                while j < limit {
                    match b[j] {
                        b']' => break,
                        c if c.is_ascii_uppercase() => caps += 1,
                        c if c.is_ascii_digit() || matches!(c, b' ' | b'_' | b'-' | b'&') => {}
                        _ => {
                            j = limit;
                            break;
                        }
                    }
                    j += 1;
                }
                if j < limit && b[j] == b']' && caps >= 3 {
                    add(&|| String::from_utf8_lossy(&b[i..=j]).into_owned());
                }
            }
            b'{' if b.get(i + 1) == Some(&b'{') && mustache.is_none_or(|open| i - open > 80) => {
                mustache = Some(i);
            }
            b'}' if b.get(i + 1) == Some(&b'}') => {
                if let Some(open) = mustache.take() {
                    if i > open + 2 && i - open <= 80 {
                        add(&|| String::from_utf8_lossy(&b[open..i + 2]).into_owned());
                    }
                }
            }
            b'l' | b'L'
                if !lorem
                    && b.len() >= i + 11
                    && b[i..i + 11].eq_ignore_ascii_case(b"lorem ipsum") =>
            {
                lorem = true;
                add(&|| "lorem ipsum".to_string());
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Index of the first `needle` (ASCII, lower case) at or after `from`, ignoring
/// ASCII case. No copy of the text is made.
fn find_ci(text: &str, from: usize, needle: &str) -> Option<usize> {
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

/// Urls inside a stylesheet, `<style>` block or `style` attribute.
fn scan_css(ctx: &mut Ctx<'_>, css: &str) {
    let text = strip_css_comments(css);
    let text: &str = &text;

    let mut pos = 0;
    while let Some(at) = find_ci(text, pos, "url(") {
        if ctx.over {
            return;
        }
        let start = at + 4;
        let Some(len) = text[start..].find(')') else {
            break;
        };
        let inner = text[start..start + len]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        let before = text[..at].trim_end().as_bytes();
        let role =
            if before.len() >= 7 && before[before.len() - 7..].eq_ignore_ascii_case(b"@import") {
                Role::Script
            } else {
                Role::Image
            };
        ctx.url(inner, role, "css url");
        pos = start + len + 1;
    }

    let mut pos = 0;
    while let Some(at) = find_ci(text, pos, "@import") {
        if ctx.over {
            return;
        }
        let start = at + 7;
        let rest = text[start..].trim_start();
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
        if let Some(q) = quote {
            if let Some(end) = rest[1..].find(q) {
                ctx.url(&rest[1..1 + end], Role::Script, "css import");
            }
        }
        pos = start;
    }
}

/// The text with `/* ... */` comments removed. Borrowed when there are none.
fn strip_css_comments(css: &str) -> Cow<'_, str> {
    if !css.contains("/*") {
        return Cow::Borrowed(css);
    }
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(end) => rest = &rest[i + 2 + end + 2..],
            None => return Cow::Owned(out),
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_events(src: &str, caps: &Caps) -> Result<Vec<String>, Abort> {
        let mut out = Vec::new();
        let tokens = Cell::new(0);
        tokenize(src, caps, &tokens, |ev| {
            match ev {
                Event::Text(t) => out.push(format!("T:{t}")),
                Event::RawText { tag, text } => out.push(format!("R:{tag}:{text}")),
                Event::Start { name, attrs, .. } => {
                    let a: Vec<String> = attrs
                        .iter()
                        .map(|a| format!("{}={}", a.name, a.value))
                        .collect();
                    out.push(format!("S:{name}[{}]", a.join(",")));
                }
                Event::End { name } => out.push(format!("E:{name}")),
                Event::Doctype { valid } => out.push(format!("D:{valid}")),
                Event::Violation(w) => out.push(format!("V:{w}")),
            }
            Ok(())
        })?;
        Ok(out)
    }

    fn events(src: &str) -> Vec<String> {
        let caps = Caps {
            max_tokens: 100_000,
            max_attrs: 100,
            max_value: 1 << 20,
        };
        run_events(src, &caps).unwrap()
    }

    #[test]
    fn tags_and_attributes() {
        assert_eq!(
            events("<A HREF='x&amp;y' Class=b  data-x><br/>hi</A>"),
            vec!["S:a[href=x&y,class=b,data-x=]", "S:br[]", "T:hi", "E:a"]
        );
        assert_eq!(events("<a href=a href=b>"), vec!["S:a[href=a]"]);
        assert_eq!(events("<a =x=1>"), vec!["S:a[=x=1]"]);
        assert_eq!(events("a < b <3 "), vec!["T:a < b <3 "]);
    }

    #[test]
    fn everything_but_a_doctype_in_bang_form_is_a_violation() {
        assert_eq!(events("<!doctype html>"), vec!["D:true"]);
        assert_eq!(events("<!DOCTYPE  HTML >"), vec!["D:true"]);
        assert_eq!(events("<!DOCTYPE html PUBLIC 'x'>"), vec!["D:false"]);
        assert_eq!(events("<!doctype html"), vec!["D:false"]);
        assert_eq!(events("<!-->x"), vec!["V:a comment", "T:x"]);
        assert_eq!(events("<!--->x"), vec!["V:a comment", "T:x"]);
        assert_eq!(events("<!-- a --!>x"), vec!["V:a comment", "T:x"]);
        assert_eq!(events("<!-- a -- > b -->x"), vec!["V:a comment", "T:x"]);
        assert_eq!(
            events("<?php x ?>y"),
            vec!["V:a processing instruction", "T:y"]
        );
        assert_eq!(events("<![CDATA[ a ]]>y"), vec!["V:a CDATA section", "T:y"]);
        assert_eq!(events("<!x>y"), vec!["V:a markup declaration", "T:y"]);
        assert_eq!(events("</>y"), vec!["V:an empty end tag", "T:y"]);
        assert_eq!(events("</ a>y"), vec!["V:an invalid end tag", "T:y"]);
    }

    #[test]
    fn tags_cut_by_the_end_of_input_are_violations() {
        assert_eq!(
            events("a<b href='x"),
            vec!["T:a", "V:a tag cut off by the end of the file"]
        );
        assert_eq!(
            events("a<b href="),
            vec!["T:a", "V:a tag cut off by the end of the file"]
        );
        assert_eq!(
            events("a</"),
            vec!["T:a", "V:a tag cut off by the end of the file"]
        );
    }

    #[test]
    fn quotes_inside_names_are_part_of_the_name() {
        assert_eq!(events("<a x'><b>"), vec!["S:a[x'=]", "S:b[]"]);
        assert_eq!(events("<a x=\"1\"y='2'>"), vec!["S:a[x=1,y=2]"]);
    }

    #[test]
    fn script_style_and_title_are_always_raw() {
        assert_eq!(
            events("<script>if (a<b) x('<div>')</script><p>"),
            vec![
                "S:script[]",
                "R:script:if (a<b) x('<div>')",
                "E:script",
                "S:p[]"
            ]
        );
        assert_eq!(
            events("<STYLE>a{}</Style >"),
            vec!["S:style[]", "R:style:a{}", "E:style"]
        );
        assert_eq!(
            events("<title><!--</title><img>"),
            vec!["S:title[]", "R:title:<!--", "E:title", "S:img[]"]
        );
        // Inside svg too: the checker never guesses foreign content.
        assert_eq!(
            events("<svg><script><a></script></svg>"),
            vec!["S:svg[]", "S:script[]", "R:script:<a>", "E:script", "E:svg"]
        );
        assert_eq!(
            events("<script>x</scriptx>y"),
            vec!["S:script[]", "R:script:x</scriptx>y"]
        );
    }

    #[test]
    fn caps_stop_the_run() {
        let caps = Caps {
            max_tokens: 3,
            max_attrs: 2,
            max_value: 4,
        };
        let run = |s: &str| run_events(s, &caps).map(|_| ());
        assert_eq!(run("<a><b><c><d>"), Err(Abort::Tokens));
        assert_eq!(run("<a x y z>"), Err(Abort::Attributes));
        assert_eq!(run("<a x y y y>"), Err(Abort::Attributes));
        assert_eq!(run("<a x='12345'>"), Err(Abort::Value));
        assert_eq!(run("<a x='1234'>"), Ok(()));
    }

    #[test]
    fn references_are_decoded_like_a_browser() {
        assert_eq!(decode_refs("a&amp;b&#47;&#x2F;&sol;&lt", false), "a&b///<");
        assert_eq!(
            decode_refs("&notit; &copy=1 &copy;", false),
            "\u{ac}it; \u{a9}=1 \u{a9}"
        );
        assert_eq!(
            decode_refs("&copy=1 &copyx &copy;", true),
            "&copy=1 &copyx \u{a9}"
        );
        assert_eq!(
            decode_refs("&#0; &#x110000; &#128;", false),
            "\u{fffd} \u{fffd} \u{20ac}"
        );
        assert_eq!(decode_refs("& &# &#x; &zzzz;", false), "& &# &#x; &zzzz;");
        assert_eq!(
            decode_refs("java&Tab;script&colon;x", true),
            "java\tscript:x"
        );
    }

    #[test]
    fn placeholders_found() {
        assert_eq!(
            placeholders("Hi [COMPANY NAME] and LOREM  ipsum"),
            vec!["[COMPANY NAME]"]
        );
        assert_eq!(placeholders("Lorem ipsum"), vec!["lorem ipsum"]);
        assert_eq!(placeholders("call {{ phone }} now"), vec!["{{ phone }}"]);
        assert!(placeholders("a [b] c [OK] d [x1] {{}}").is_empty());
        assert!(placeholders(&"{{".repeat(100_000)).is_empty());
        assert_eq!(placeholders("{{ a {{ b }} c"), vec!["{{ a {{ b }}"]);
        assert!(placeholders(&format!("{{{{{}}}}}", "x".repeat(100))).is_empty());
    }

    #[test]
    fn urls_are_classified() {
        assert!(matches!(classify("/a"), UrlKind::RootRelative));
        assert!(matches!(classify("//a"), UrlKind::Remote));
        assert!(matches!(classify("\\\\a"), UrlKind::Remote));
        assert!(matches!(classify("/\\a"), UrlKind::Remote));
        assert!(matches!(classify(" java\tscript:x"), UrlKind::Special));
        assert!(matches!(classify("HTTPS://a"), UrlKind::Remote));
        assert!(matches!(classify("#top"), UrlKind::SelfRef));
        assert!(matches!(classify("a/b.html?x#y"), UrlKind::Relative(p) if p == "a/b.html"));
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
    fn content_type_charsets() {
        assert_eq!(
            charset_in_content_type("text/html; charset=ISO-8859-1"),
            Some("ISO-8859-1")
        );
        assert_eq!(
            charset_in_content_type("text/html;charset = 'utf-8'"),
            Some("utf-8")
        );
        assert_eq!(charset_in_content_type("text/html"), None);
    }
}

/// Memory and speed proof for the hostile shapes the review found. The peak
/// allocator tracks the whole process, so run these under nextest (one process
/// per test) for exact numbers; under plain `cargo test` other tests only make
/// the numbers larger.
#[cfg(test)]
mod hostile {
    use std::time::Instant;

    use peak_alloc::PeakAlloc;

    use super::*;
    use crate::{check, Bundle, BusinessFacts};

    #[global_allocator]
    static ALLOC: PeakAlloc = PeakAlloc;

    const MAX_FILE: usize = 8 * 1024 * 1024;

    fn facts() -> BusinessFacts {
        BusinessFacts {
            name: "Sunrise Tyres".into(),
            phone_e164: "+27825550142".into(),
            whatsapp_e164: None,
            address: None,
        }
    }

    /// Check a bundle holding one page of exactly `MAX_FILE` bytes made by
    /// repeating `head` + `unit`. Returns (seconds, peak extra bytes, report).
    fn run(page: String) -> (f64, i64, crate::Report) {
        run_pages(vec![("index.html".to_string(), page)])
    }

    /// Check a bundle of several pages. Returns (seconds, peak extra bytes, report).
    fn run_pages(pages: Vec<(String, String)>) -> (f64, i64, crate::Report) {
        let mut b = Bundle::new();
        for (name, page) in pages {
            b.insert(&name, page.into_bytes());
        }
        ALLOC.reset_peak_usage();
        let base = ALLOC.current_usage();
        let started = Instant::now();
        let r = check(&b, &facts(), &Limits::default());
        let took = started.elapsed().as_secs_f64();
        let peak = ALLOC.peak_usage().saturating_sub(base) as i64;
        (took, peak, r)
    }

    fn shape(head: &str, unit: &str) -> String {
        let mut s = String::with_capacity(MAX_FILE);
        s.push_str(head);
        while s.len() + unit.len() <= MAX_FILE {
            s.push_str(unit);
        }
        s
    }

    /// Time limit in the brief: 1 s in release. Debug builds get 60 s.
    fn time_bound() -> f64 {
        if cfg!(debug_assertions) {
            60.0
        } else {
            1.0
        }
    }

    /// Memory bound for valid UTF-8: the page text and one normalised copy are
    /// the largest structures, each at most the size of the file. 3 x the file
    /// size (24 MiB for the 8 MiB maximum).
    const MEMORY_BOUND: i64 = 3 * MAX_FILE as i64;
    /// Bytes that are not UTF-8 each become a 3 byte replacement character, so
    /// the text can be three times the file. 9 x the file size (72 MiB).
    const MEMORY_BOUND_INVALID_UTF8: i64 = 9 * MAX_FILE as i64;

    fn assert_bounded(name: &str, page: String) {
        let size = page.len();
        let (took, peak, r) = run(page);
        println!(
            "SHAPE {name}: {size} bytes, {took:.3}s, peak extra {} KiB, html_too_complex={}",
            peak / 1024,
            r.has(Code::HtmlTooComplex)
        );
        assert!(took < time_bound(), "{name}: {took}s");
        assert!(peak < MEMORY_BOUND, "{name}: peak {peak} bytes");
    }

    #[test]
    fn review_shapes_at_the_maximum_file_size() {
        // Each shape from the review that made the old parser hang or balloon.
        assert_bounded("div self-closing", shape("", "<div/>"));
        assert_bounded("div with stray end tag", shape("", "<div></span>"));
        assert_bounded("empty comment then divs", shape("<!-->", "<div>"));
        assert_bounded("quote in attribute name", shape("<a x'>", "<div>"));
        assert_bounded("svg title then divs", shape("<svg><title>", "<div>"));
        let mut head = String::from("<p>");
        for _ in 0..199 {
            head.push_str("<b a=\"N\">");
        }
        assert_bounded("199 unclosed b then p x", shape(&head, "<p>x"));
        // And the shapes that stay under the token cap, so the whole 8 MiB is read.
        assert_bounded("one big text run", shape("", "word "));
        assert_bounded(
            "one big comment",
            format!("<!--{}-->", "x".repeat(MAX_FILE - 10)),
        );
        assert_bounded(
            "entity soup",
            shape("", "&aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
        );
        assert_bounded(
            "raw script",
            format!("<script>{}</script>", "<a ".repeat(MAX_FILE / 3 - 6)),
        );
        assert_bounded(
            "unterminated tag",
            format!("<a b='{}", "x".repeat(MAX_FILE - 10)),
        );
        assert_bounded(
            "many attributes",
            format!("<a {}>", "q ".repeat(MAX_FILE / 2 - 4)),
        );
        assert_bounded("many distinct attributes", {
            let mut s = String::from("<a ");
            let mut i = 0u32;
            while s.len() < MAX_FILE - 12 {
                s.push_str(&format!("n{i} "));
                i += 1;
            }
            s.push('>');
            s
        });
        assert_bounded("many tiny tags", shape("", "<b></b>"));
        assert_bounded("tag soup", shape("", "<a<b<c<d "));
    }

    #[test]
    fn invalid_utf8_stays_inside_its_own_bound() {
        let mut bytes = vec![0xffu8; MAX_FILE];
        bytes[..3].copy_from_slice(b"abc");
        let mut b = Bundle::new();
        b.insert("index.html", bytes);
        ALLOC.reset_peak_usage();
        let base = ALLOC.current_usage();
        let started = Instant::now();
        let _ = check(&b, &facts(), &Limits::default());
        let took = started.elapsed().as_secs_f64();
        let peak = ALLOC.peak_usage().saturating_sub(base) as i64;
        println!(
            "SHAPE invalid utf-8: {MAX_FILE} bytes, {took:.3}s, peak extra {} KiB",
            peak / 1024
        );
        assert!(took < time_bound(), "{took}s");
        assert!(peak < MEMORY_BOUND_INVALID_UTF8, "peak {peak}");
    }

    #[test]
    fn the_caps_name_what_they_stopped() {
        let (_, _, r) = run(shape("", "<div/>"));
        assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
        let (_, _, r) = run(format!("<a {}>", "q ".repeat(1000)));
        assert!(r
            .findings
            .iter()
            .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("attributes")));
        let (_, _, r) = run(format!("<a x='{}'>", "v".repeat(2 * 1024 * 1024)));
        assert!(r
            .findings
            .iter()
            .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("value")));
    }

    #[test]
    fn a_normal_page_is_far_inside_the_caps() {
        let page = shape(
            "<meta name=viewport content='width=device-width'>Sunrise Tyres ",
            "<div class=a><p>x <b>y</b></p></div>\n",
        );
        let page = page[..60_000.min(page.len())].to_string();
        let (_, _, r) = run(page);
        assert!(!r.has(Code::HtmlTooComplex));
    }

    /// The memory bound for a bundle of several pages: the bundle itself plus
    /// two copies of the biggest page.
    fn bundle_bound(pages: usize) -> i64 {
        (pages as i64 + 2) * MAX_FILE as i64
    }

    #[test]
    fn re_review_cpu_cases() {
        // 6 pages of the most links the token cap lets through, in an NFD folder.
        let folder = "cafe\u{301}";
        let mut pages = Vec::new();
        for n in 0..6 {
            pages.push((
                format!("{folder}/p{n}.html"),
                "<a href=x></a>".repeat(299_000 / 2),
            ));
        }
        let (took, peak, r) = run_pages(pages);
        println!(
            "SHAPE 6 pages of 299k links, NFD folder: {took:.3}s, peak extra {} KiB, findings {}",
            peak / 1024,
            r.findings.len()
        );
        assert!(took < time_bound(), "{took}s");
        assert!(peak < bundle_bound(1), "peak {peak}");

        // The same, just under the cap, so every link is really judged.
        let pages: Vec<_> = (0..6)
            .map(|n| {
                (
                    format!("{folder}/p{n}.html"),
                    "<a href=x></a>".repeat(99_000),
                )
            })
            .collect();
        let (took, peak, r) = run_pages(pages);
        println!(
            "SHAPE 6 pages of 99k links under the cap, NFD folder: {took:.3}s, peak extra {} KiB, too_complex={}",
            peak / 1024,
            r.has(Code::HtmlTooComplex)
        );
        assert!(took < time_bound(), "{took}s");
        assert!(peak < bundle_bound(1), "peak {peak}");

        // 8 MiB srcset, and one that fits the value cap with 500k tiny entries.
        let big = format!("<img srcset=\"{}\">", "a,".repeat(MAX_FILE / 2 - 20));
        let (took, peak, r) = run(big);
        println!(
            "SHAPE 8 MiB srcset: {took:.3}s, peak extra {} KiB, too_complex={}",
            peak / 1024,
            r.has(Code::HtmlTooComplex)
        );
        assert!(took < time_bound(), "{took}s");
        assert!(peak < MEMORY_BOUND, "peak {peak}");
        let fits = format!("<img srcset=\"{}\">", "a,".repeat(500_000));
        let (took, peak, _) = run(fits);
        println!(
            "SHAPE 1 MiB srcset: {took:.3}s, peak extra {} KiB",
            peak / 1024
        );
        assert!(took < time_bound(), "{took}s");
        assert!(peak < MEMORY_BOUND, "peak {peak}");

        // 3 pages of 8 MiB of placeholders.
        for unit in ["{{", "{{ x }} ", "[AB"] {
            let pages: Vec<(String, String)> = (0..3)
                .map(|n| (format!("p{n}.html"), shape("<p>", unit)))
                .collect();
            let (took, peak, _) = run_pages(pages);
            println!(
                "SHAPE 3 x 8 MiB of {unit:?}: {took:.3}s, peak extra {} KiB",
                peak / 1024
            );
            assert!(took < time_bound() * 3.0, "{unit}: {took}s");
            assert!(peak < bundle_bound(3), "{unit}: peak {peak}");
        }
    }

    #[test]
    fn deep_and_wide_subset_shapes() {
        assert_bounded("deep nesting", shape("", "<div>"));
        assert_bounded("end tags only", shape("", "</div>"));
        assert_bounded("many urls in one style", {
            format!(
                "<style>{}</style>",
                "a{background:url(x)}".repeat(MAX_FILE / 20 - 1)
            )
        });
        assert_bounded(
            "many urls in style attrs",
            shape("", "<i style=url(x)></i>"),
        );
    }
}
