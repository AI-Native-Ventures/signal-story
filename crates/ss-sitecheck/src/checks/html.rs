//! html content.
//!
//! The checker does not try to mirror a browser's parser, and it does not try
//! to judge whatever a page might hold. Bundles come from our own Designer, so
//! it accepts a strict allow-list and reports everything outside it as a
//! blocking finding (`html_not_allowed`, with a plain detail). Rulings R59 and
//! R61:
//!
//! - valid UTF-8 only, no byte order mark, no control characters other than
//!   tab, line feed, carriage return and form feed;
//! - `<!doctype html>`, then `<html>`, `<head>` and `<body>`, each explicit
//!   and closed; `<meta charset="utf-8">` as the first element of `<head>`
//!   inside the first 1024 bytes, and no other charset declaration;
//! - no comments, CDATA, processing instructions or other `<!` constructs;
//! - no JavaScript at all: no `<script>`, no `on*` attribute, no `javascript:`
//!   or `data:` url;
//! - none of plaintext, xmp, noembed, noframes, noscript, iframe, frame,
//!   frameset, object, embed, applet, base, math, template, textarea, form,
//!   input; `title` only inside `head`; no `<` inside a `style` or `title`
//!   body;
//! - `svg` with an allow-list of elements and attributes only;
//! - `<meta http-equiv>` only as a utf-8 content-type; `<link>` only as a
//!   local stylesheet, icon or apple-touch-icon; exactly one viewport meta
//!   with the one accepted content;
//! - every url is judged by `urls`: resources are local files, links are local
//!   or one of the targets derived from the business facts;
//! - well-formed nesting: every end tag closes the innermost open element,
//!   nothing is left open, depth at most 256.
//!
//! Inside the subset the tokenizer below and a browser see the same document,
//! so a desync cannot hide anything. The tokenizer is linear in its input and
//! builds no tree. Tokens, url checks, attributes per tag, attribute value
//! length, srcset entries and nesting depth are capped; passing a cap stops the
//! file with `html_too_complex`.

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;

use markup5ever::data::{C1_REPLACEMENTS, NAMED_ENTITIES};

use super::css::Shared;
use super::files::{nfc, Names};
use super::images::{self, FileUses};
use super::urls::{Ctx, Kind, Links};
use super::Sink;
use crate::allow;
use crate::{Bundle, BusinessFacts, Code, Limits};

const EM_DASH: char = '\u{2014}';
/// Most entries one `srcset` may hold.
const SRCSET_CAP: usize = 200;
/// Bytes at the start of a page in which `<meta charset>` must end.
const CHARSET_WINDOW: usize = 1024;
/// Longest `<h1>` text kept for the business name check.
const H1_CAP: usize = 4096;
/// Most svg elements a whole page (or svg file) may hold, all its svgs together.
const SVG_ELEMENT_CAP: usize = 2_000;
/// Deepest nesting inside one svg document, counted from its `<svg>`.
const SVG_DEPTH_CAP: usize = 64;
/// Most `url(#id)` references a whole page may hold, all its svgs together.
const SVG_REFERENCE_CAP: usize = 200;
/// Most elements inside masks, clipPaths, patterns, markers and filters, all
/// of them on the page together.
const SVG_CONTAINER_CAP: usize = 200;
/// Svg elements that other elements draw through by reference.
const SVG_CONTAINERS: &[&str] = &["mask", "clippath", "pattern", "marker", "filter"];

/// The only elements allowed directly inside `<head>`.
const HEAD_ALLOWED: &[&str] = &["meta", "title", "link", "style"];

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
    /// A link exactly equal to the business tel link was seen.
    pub(crate) tel_found: bool,
    /// A link exactly equal to the business WhatsApp link was seen.
    pub(crate) wa_found: bool,
    /// `index.html` was read.
    pub(crate) index_seen: bool,
    /// The business name is in the `<title>` of the index page.
    pub(crate) title_has_name: bool,
    /// The business name is in the text of a visible `<h1>` of the index page.
    pub(crate) h1_has_name: bool,
}

fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Strict text decoding for html, svg and css: valid UTF-8, no byte order
/// mark, no control characters except tab, line feed, carriage return and form
/// feed. A browser decides the encoding of a file by its first bytes, so
/// anything else could show the browser a different document than the checker
/// reads.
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

/// Which kind of markup file is being read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A page.
    Html,
    /// A stand-alone `.svg` file.
    SvgFile,
}

/// Scan every html, svg and css file that has a safe name and was loaded.
pub(crate) fn scan_all(
    bundle: &Bundle,
    limits: &Limits,
    facts: &BusinessFacts,
    names: &Names,
    sink: &mut Sink,
) -> Summary {
    let mut summary = Summary::default();
    let wanted = normalize_name(&facts.name);
    let links = Links::from_facts(facts);
    let mut budget = limits.max_html_tokens_total;
    let mut shared = Shared::default();
    let mut uses: Vec<FileUses> = Vec::new();
    for (name, bytes) in bundle.files() {
        if !names.has(name)
            || u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limits.max_file_bytes
        {
            continue;
        }
        let ext = Limits::extension_of(name);
        if !matches!(ext.as_str(), "html" | "css" | "svg") {
            continue;
        }
        let used = Cell::new(0usize);
        let mut ctx = Ctx {
            file: name,
            dir_nfc: nfc(dir_of(name)).into_owned(),
            names,
            links: &links,
            sink,
            judged: HashSet::new(),
            used: &used,
            limit: limits.max_html_tokens.min(budget),
            over: false,
            tel_found: false,
            wa_found: false,
            shared: &mut shared,
            image_uses: std::collections::HashMap::new(),
            linked_css: Vec::new(),
            css_seen: 0,
        };
        if ext == "css" {
            if let Some(text) = read_text(&mut ctx, bytes, "css file") {
                ctx.stylesheet(text);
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
        } else {
            let mode = if ext == "svg" {
                Mode::SvgFile
            } else {
                Mode::Html
            };
            let job = Job {
                wanted: &wanted,
                limits,
                budget,
                mode,
                is_index: name == "index.html",
            };
            scan_page(&mut ctx, bytes, &job, &mut summary);
        }
        summary.tel_found |= ctx.tel_found;
        summary.wa_found |= ctx.wa_found;
        uses.push(FileUses {
            name: name.clone(),
            dir_nfc: std::mem::take(&mut ctx.dir_nfc),
            is_css: ext == "css",
            images: std::mem::take(&mut ctx.image_uses),
            linked_css: std::mem::take(&mut ctx.linked_css),
            css_bytes: ctx.css_seen,
        });
        budget = budget.saturating_sub(used.get());
    }
    images::judge(bundle, names, &uses, sink);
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
    Srcset,
    Elements,
    Text,
    SvgElements,
    SvgDepth,
    SvgReferences,
    SvgChildren,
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
/// Slots in the attribute-name table (a power of two).
const NAME_SLOTS: usize = 256;
/// A tag gets the table from this many attributes on.
const NAME_TABLE_FROM: usize = 8;
/// The table holds entries as `u8`, so it is used only when no tag may have
/// more attributes than this (and the table is never more than 80 percent full).
const NAME_TABLE_MAX: usize = 200;

/// What the table says about a name.
enum Probe {
    /// The name is already in the tag.
    Taken,
    /// Not there; this is the slot it belongs in.
    Free(usize),
}

/// An open-addressing table from attribute-name hash to `index + 1` in the
/// attribute list.
struct NameTable;

/// The value stored for the attribute that will have index `index`.
fn slot_value(index: usize) -> u8 {
    u8::try_from(index + 1).unwrap_or(u8::MAX)
}

impl NameTable {
    fn hash(name: &str) -> usize {
        let mut h: u32 = 0x811c_9dc5;
        for &b in name.as_bytes() {
            h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
        (h as usize) & (NAME_SLOTS - 1)
    }

    fn probe(table: &[u8; NAME_SLOTS], attrs: &[Attr<'_>], name: &str) -> Probe {
        let mut at = Self::hash(name);
        loop {
            let entry = usize::from(table[at]);
            if entry == 0 {
                return Probe::Free(at);
            }
            if attrs.get(entry - 1).is_some_and(|a| a.name == name) {
                return Probe::Taken;
            }
            at = (at + 1) & (NAME_SLOTS - 1);
        }
    }

    fn build(attrs: &[Attr<'_>]) -> [u8; NAME_SLOTS] {
        let mut table = [0u8; NAME_SLOTS];
        for (i, a) in attrs.iter().enumerate() {
            let mut at = Self::hash(&a.name);
            while table[at] != 0 {
                at = (at + 1) & (NAME_SLOTS - 1);
            }
            table[at] = slot_value(i);
        }
        table
    }
}

fn parse_tag<'a>(
    src: &'a str,
    name_start: usize,
    attrs: &mut Vec<Attr<'a>>,
    caps: &Caps,
) -> Result<Option<(usize, bool, usize)>, Abort> {
    let b = src.as_bytes();
    let n = b.len();
    attrs.clear();
    let mut names: Option<[u8; NAME_SLOTS]> = None;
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
        // The first repeat of a name wins. A tag with few attributes is
        // checked by a scan; one with many gets a small table, so the check is
        // linear in the attributes of a tag.
        let fresh = match names.as_mut() {
            Some(table) => match NameTable::probe(table, attrs, &lname) {
                Probe::Taken => false,
                Probe::Free(slot) => {
                    table[slot] = slot_value(attrs.len());
                    true
                }
            },
            None => !attrs.iter().any(|a| a.name == lname),
        };
        if fresh {
            attrs.push(Attr {
                name: lname,
                value: decode_refs(value, true),
            });
            if names.is_none() && attrs.len() >= NAME_TABLE_FROM && caps.max_attrs <= NAME_TABLE_MAX
            {
                names = Some(NameTable::build(attrs));
            }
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

/// What `scan_page` needs to know about the file besides its bytes.
struct Job<'a> {
    /// The business name, normalised.
    wanted: &'a str,
    limits: &'a Limits,
    /// Tokens left in the whole bundle when this file started.
    budget: usize,
    mode: Mode,
    /// This is `index.html`.
    is_index: bool,
}

/// What the innermost open element is, as far as structure goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Parent {
    None,
    Html,
    Head,
    Other,
}

/// One open element.
struct Open {
    name: String,
    /// It, or an element around it, is hidden.
    hidden: bool,
}

struct Page<'p, 'c> {
    ctx: &'p mut Ctx<'c>,
    summary: &'p mut Summary,
    mode: Mode,
    is_index: bool,
    wanted: &'p str,
    max_depth: usize,
    visible: String,
    missing_alt: usize,
    stack: Vec<Open>,
    svg_depth: usize,
    /// Stack length where the outermost open `<svg>` started.
    svg_base: usize,
    /// Elements seen on the page.
    elements: usize,
    /// Bytes of visible text seen on the page (white space not counted).
    text_bytes: usize,
    /// Svg elements seen on the page, in every svg.
    svg_elements: usize,
    /// Open clipPath and mask elements.
    mask_depth: usize,
    /// `url(#id)` references seen on the page, in every svg.
    svg_references: usize,
    /// `<link rel=stylesheet>` elements seen.
    stylesheet_links: usize,
    /// Open mask, clipPath, pattern, marker and filter elements.
    container_depth: usize,
    /// Elements seen inside those, on the whole page.
    container_children: usize,
    head_depth: usize,
    /// Open elements that are hidden.
    hidden_depth: usize,
    /// A nesting error was reported; nothing more is judged about nesting.
    broken: bool,
    /// Text or an element has been seen, so a doctype is too late.
    started: bool,
    doctype_seen: bool,
    html_seen: bool,
    html_closed: bool,
    head_seen: bool,
    body_seen: bool,
    /// An svg file has had its root element.
    root_seen: bool,
    /// The next start tag is the first element in head.
    head_first_pending: bool,
    charset_ok: bool,
    charset_reported: bool,
    /// Offset of the accepted `<meta charset>`.
    charset_at: Option<usize>,
    viewport_metas: usize,
    viewport_ok: bool,
    /// Stack depth of the visible `<h1>` being read.
    h1_open: Option<usize>,
    h1_text: String,
    h1_has_name: bool,
    title_has_name: bool,
}

/// Is the element hidden by its own attributes? Class-based hiding is not
/// seen; the admin preview approval is the backstop for that.
fn is_hidden(attrs: &[Attr<'_>]) -> bool {
    attrs.iter().any(|a| match a.name.as_ref() {
        "hidden" => true,
        "aria-hidden" => a.value.trim().eq_ignore_ascii_case("true"),
        "style" => {
            // A comment or a backslash can hide a property from a reader of the
            // text, so such a style counts as hiding: the name is then not seen.
            if a.value.contains("/*") || a.value.contains('\\') {
                return true;
            }
            let squeezed: String = a
                .value
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_ascii_lowercase();
            squeezed.contains("display:none") || squeezed.contains("visibility:hidden")
        }
        _ => false,
    })
}

/// Attributes that hold words, not urls.
fn is_text_attribute(name: &str) -> bool {
    matches!(
        name,
        "alt" | "title" | "content" | "placeholder" | "label" | "summary" | "abbr" | "value"
    ) || name.starts_with("aria-")
        || name.starts_with("data-")
}

/// Does the value start like a script or data url, whatever is hidden in it?
fn starts_with_bad_scheme(value: &str) -> bool {
    // The first 11 characters that are neither control characters nor spaces,
    // lower-cased, in a fixed buffer (no allocation: this runs per attribute).
    let mut head = [0u8; 11];
    let mut n = 0usize;
    for c in value.chars().filter(|c| !c.is_control() && *c != ' ') {
        if n == head.len() {
            break;
        }
        // A non-ascii character cannot be part of any of the three schemes.
        head[n] = u8::try_from(c).map_or(0, |b| b.to_ascii_lowercase());
        n += 1;
    }
    let head = &head[..n];
    head.starts_with(b"javascript:") || head.starts_with(b"data:") || head.starts_with(b"vbscript:")
}

impl Page<'_, '_> {
    fn violation(&mut self, detail: impl FnOnce() -> String) {
        self.ctx.not_allowed(detail);
    }

    fn parent(&self) -> Option<&str> {
        self.stack.last().map(|o| o.name.as_str())
    }

    fn parent_kind(&self) -> Parent {
        match self.parent() {
            None => Parent::None,
            Some("html") => Parent::Html,
            Some("head") => Parent::Head,
            Some(_) => Parent::Other,
        }
    }

    fn event(&mut self, ev: Event<'_>) -> Result<(), Abort> {
        match ev {
            Event::Text(t) => self.text(t)?,
            Event::RawText { tag, text } => self.raw_text(tag, text)?,
            Event::Start {
                name,
                attrs,
                self_closing,
                at,
                end,
            } => self.start(name, attrs, self_closing, at, end)?,
            Event::End { name } => self.end(name),
            Event::Doctype { valid } => {
                if self.mode == Mode::SvgFile {
                    self.violation(|| "a doctype is not allowed in an svg file".to_string());
                } else if !valid {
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

    fn text(&mut self, t: &str) -> Result<(), Abort> {
        if t.bytes().any(|c| !is_ws(c)) {
            self.started = true;
            match self.parent_kind() {
                Parent::None => {
                    self.violation(|| "text outside the root element".to_string());
                }
                Parent::Html | Parent::Head => {
                    self.violation(|| "text must be inside <body>".to_string());
                }
                Parent::Other => {}
            }
        }
        if self.mode == Mode::Html {
            let decoded = decode_refs(t, false);
            self.visible.push_str(&decoded);
            if self.h1_open.is_some() && self.hidden_depth == 0 && self.h1_text.len() < H1_CAP {
                self.h1_text.push_str(&decoded);
            }
            self.count_text(&decoded)
        } else {
            self.count_text(t)
        }
    }

    /// Count the visible text of the page (white space is free) against the
    /// cap. Text nodes, `<title>` and the text of the alt, title, aria-label,
    /// aria-description, placeholder and value attributes all count, because
    /// all of them can be shown.
    fn count_text(&mut self, text: &str) -> Result<(), Abort> {
        let counted = text.bytes().filter(|c| !is_ws(*c)).count();
        self.text_bytes = self.text_bytes.saturating_add(counted);
        if self.text_bytes > allow::PAGE_TEXT_BYTES {
            return Err(Abort::Text);
        }
        Ok(())
    }

    fn raw_text(&mut self, tag: &str, text: &str) -> Result<(), Abort> {
        match tag {
            // The element itself was refused when it started.
            "script" => {}
            "style" => {
                if text.contains('<') {
                    self.violation(|| "a style body may not contain <".to_string());
                }
                self.ctx.stylesheet(text);
            }
            _ => {
                if text.contains('<') {
                    self.violation(|| "a title may not contain <".to_string());
                } else if self.mode == Mode::Html {
                    let decoded = decode_refs(text, false);
                    self.count_text(&decoded)?;
                    self.visible.push_str(&decoded);
                    self.visible.push(' ');
                    if self.is_index
                        && self.head_depth > 0
                        && !self.wanted.is_empty()
                        && normalize_name(&decoded).contains(self.wanted)
                    {
                        self.title_has_name = true;
                    }
                }
            }
        }
        Ok(())
    }

    fn gap(&mut self, tag: &str) {
        if self.mode == Mode::Html && !INLINE_TAGS.contains(&tag) {
            self.visible.push(' ');
            if self.h1_open.is_some() && self.h1_text.len() < H1_CAP {
                self.h1_text.push(' ');
            }
        }
    }

    /// Where an element may sit: `html` then `head` then `body`, each once.
    fn structure(&mut self, tag: &str) {
        if self.broken {
            return;
        }
        if self.mode == Mode::SvgFile {
            if self.stack.is_empty() && (tag != "svg" || self.root_seen) {
                self.violation(|| "an svg file must hold one <svg> and nothing else".to_string());
            }
            self.root_seen = true;
            return;
        }
        match (self.parent_kind(), tag) {
            (Parent::None, "html") => {
                if self.html_seen {
                    self.violation(|| "a second <html> element".to_string());
                }
                self.html_seen = true;
            }
            (Parent::None, _) => {
                self.violation(|| "the first element must be <html>".to_string());
            }
            (Parent::Html, "head") => {
                if self.head_seen || self.body_seen {
                    self.violation(|| "<head> must be the first element in <html>".to_string());
                }
                self.head_seen = true;
            }
            (Parent::Html, "body") => {
                if !self.head_seen {
                    self.violation(|| "the page has no <head>".to_string());
                }
                if self.body_seen {
                    self.violation(|| "a second <body> element".to_string());
                }
                self.body_seen = true;
            }
            (Parent::Html, other) => {
                self.violation(|| format!("<{other}> must be inside <head> or <body>"));
            }
            (Parent::Head, t) if !HEAD_ALLOWED.contains(&t) => {
                self.violation(|| format!("<{t}> is not allowed inside <head>"));
            }
            (_, "html" | "head" | "body") => {
                self.violation(|| format!("<{tag}> is in the wrong place"));
            }
            _ => {}
        }
    }

    fn charset_rules(
        &mut self,
        tag: &str,
        attrs: &[Attr<'_>],
        at: usize,
        end: usize,
        head_starts: bool,
    ) {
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
        if head_starts {
            self.head_first_pending = true;
        }
        if tag == "meta" && attr("charset").is_some() && self.charset_at != Some(at) {
            if self.charset_ok {
                self.violation(|| "a second charset declaration".to_string());
            } else if self.head_depth == 0 {
                self.violation(|| "<meta charset> must be inside <head>".to_string());
            }
        }
    }

    fn meta(&mut self, attrs: &[Attr<'_>]) {
        let attr = |wanted: &str| {
            attrs
                .iter()
                .find(|a| a.name == wanted)
                .map(|a| a.value.as_ref())
        };
        if self.head_depth == 0 {
            self.violation(|| "<meta> is only allowed inside <head>".to_string());
        }
        if let Some(v) = attr("http-equiv") {
            let v = v.trim().to_ascii_lowercase();
            if v == "content-type" {
                let utf8 = attr("content")
                    .and_then(charset_in_content_type)
                    .is_some_and(|c| c.eq_ignore_ascii_case("utf-8"));
                if !utf8 {
                    self.violation(|| "a content-type meta must name charset=utf-8".to_string());
                }
            } else {
                self.violation(|| format!("<meta http-equiv=\"{v}\"> is not allowed"));
            }
        }
        let name = attr("name").map(|n| n.trim().to_ascii_lowercase());
        let content = attr("content").unwrap_or("");
        match name.as_deref() {
            Some("viewport") => {
                self.viewport_metas += 1;
                if viewport_is_exact(content) {
                    self.viewport_ok = true;
                }
            }
            Some("description") => {
                self.visible.push_str(content);
                self.visible.push(' ');
            }
            _ => {}
        }
    }

    fn link_tag(&mut self, attrs: &[Attr<'_>]) {
        let attr = |wanted: &str| {
            attrs
                .iter()
                .find(|a| a.name == wanted)
                .map(|a| a.value.as_ref())
        };
        let rel = attr("rel").map(|r| r.trim().to_ascii_lowercase());
        let kind = match rel.as_deref() {
            Some("stylesheet") => Kind::Code,
            Some("icon" | "apple-touch-icon") => Kind::Image,
            _ => {
                self.violation(|| {
                    "<link> rel must be exactly stylesheet, icon or apple-touch-icon".to_string()
                });
                return;
            }
        };
        match attr("href") {
            Some(href) => {
                self.ctx.resource(href, kind, "link", false);
                if rel.as_deref() == Some("stylesheet") {
                    if !names_a_css_file(href) {
                        self.violation(|| {
                            format!("a stylesheet link may only name a .css file, not {href}")
                        });
                    }
                    if href.contains(['?', '#']) {
                        self.violation(|| {
                            format!("a stylesheet link may not carry a query string or fragment: {href}")
                        });
                    }
                    self.stylesheet_links += 1;
                    if self.stylesheet_links == allow::PAGE_STYLESHEET_LINKS + 1 {
                        self.ctx.too_complex(|| {
                            format!(
                                "a page may link at most {} stylesheets",
                                allow::PAGE_STYLESHEET_LINKS
                            )
                        });
                    }
                }
            }
            None => self.violation(|| "a <link> needs a local href".to_string()),
        }
    }

    fn srcset(&mut self, value: &str) -> Result<(), Abort> {
        if value.split(',').count() > SRCSET_CAP {
            return Err(Abort::Srcset);
        }
        for entry in value.split(',') {
            if let Some(first) = entry.split_whitespace().next() {
                self.ctx.resource(first, Kind::Image, "srcset image", false);
            }
            if self.ctx.over {
                break;
            }
        }
        Ok(())
    }

    /// Judge one attribute.
    fn attribute(&mut self, tag: &str, extra: &[&str], a: &Attr<'_>) -> Result<(), Abort> {
        let (name, value) = (a.name.as_ref(), a.value.as_ref());
        if name.starts_with("on") {
            self.violation(|| {
                format!("the {name} attribute is not allowed, pages run no JavaScript")
            });
            return Ok(());
        }
        let in_svg = self.svg_depth > 0 || tag == "svg" || self.mode == Mode::SvgFile;
        if in_svg && name.contains(':') {
            let ok = match name {
                "xml:lang" | "xml:space" => true,
                "xmlns:xlink" => value == "http://www.w3.org/1999/xlink",
                _ => false,
            };
            if !ok {
                self.violation(|| format!("the {name} attribute is not allowed in svg"));
            }
        }
        if in_svg && name == "xmlns" && value != "http://www.w3.org/2000/svg" {
            self.violation(|| "xmlns must be the svg namespace".to_string());
        }
        if !allow::attribute_allowed_in(extra, name, in_svg) {
            self.violation(|| {
                if allow::attribute_refused(name) {
                    format!("the {name} attribute is not allowed")
                } else {
                    format!("<{tag}> may not carry the {name} attribute")
                }
            });
        }
        if self.mask_depth > 0
            && !matches!(name, "fill" | "stroke")
            && super::urls::find_ci(value, 0, "url(").is_some()
        {
            self.violation(|| {
                format!(
                    "the {name} attribute inside a clipPath or mask may not point at another url"
                )
            });
        }
        if matches!(
            name,
            "alt" | "title" | "aria-label" | "aria-description" | "placeholder" | "value"
        ) {
            self.count_text(value)?;
        }
        match name {
            "style" => {
                if matches!(tag, "head" | "title" | "meta" | "link" | "style" | "script") {
                    self.violation(|| format!("<{tag}> may not carry a style attribute"));
                }
                self.ctx.stylesheet(value);
            }
            "alt" | "title" | "placeholder" | "aria-label" => {
                if self.mode == Mode::Html {
                    self.visible.push_str(value);
                    self.visible.push(' ');
                }
            }
            "ping" | "srcdoc" => {
                self.violation(|| format!("the {name} attribute is not allowed"));
            }
            "srcset" | "imagesrcset" => self.srcset(value)?,
            "href" | "xlink:href" => match tag {
                "a" | "area" => self.ctx.link(value),
                // Handled with the rel of the link.
                "link" => {}
                "script" => self.ctx.resource(value, Kind::Code, "href", false),
                "image" | "feimage" => self.ctx.resource(value, Kind::Image, "href", false),
                _ => self.ctx.resource(value, Kind::Other, "href", true),
            },
            "src" => {
                let kind = if matches!(tag, "script" | "iframe" | "frame" | "embed") {
                    Kind::Code
                } else {
                    Kind::Image
                };
                self.ctx.resource(value, kind, "src", false);
            }
            "poster" | "background" | "lowsrc" | "dynsrc" | "icon" => {
                self.ctx.resource(value, Kind::Image, name, false);
            }
            "data" | "manifest" | "codebase" | "archive" | "classid" | "profile" => {
                self.ctx.resource(value, Kind::Code, name, false);
            }
            "action" | "formaction" => self.ctx.resource(value, Kind::Form, name, false),
            "cite" | "longdesc" | "usemap" => self.ctx.resource(value, Kind::Other, name, true),
            _ => {
                if super::urls::find_ci(value, 0, "url(").is_some()
                    || super::urls::find_ci(value, 0, "image-set(").is_some()
                {
                    // In svg, a paint or reference attribute may name one local
                    // `#id`; anything else is judged as css, which allows no `#`.
                    if in_svg
                        && matches!(name, "fill" | "stroke" | "clip-path" | "mask")
                        && is_local_reference(value)
                    {
                        self.svg_references += 1;
                        if self.svg_references > SVG_REFERENCE_CAP {
                            return Err(Abort::SvgReferences);
                        }
                    } else {
                        self.ctx.css(value);
                    }
                } else if !is_text_attribute(name) && starts_with_bad_scheme(value) {
                    self.violation(|| format!("the {name} attribute holds a script or data url"));
                }
            }
        }
        Ok(())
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
        self.elements += 1;
        if self.elements > allow::PAGE_ELEMENTS {
            return Err(Abort::Elements);
        }
        let head_starts = tag == "head" && !self.head_seen;
        self.structure(tag);
        if self.mode == Mode::Html {
            self.charset_rules(tag, attrs, at, end, head_starts);
        }
        if tag == "script" {
            self.violation(|| "<script> is not allowed, pages run no JavaScript".to_string());
        } else if allow::BANNED_ELEMENTS.contains(&tag) {
            self.violation(|| format!("<{tag}> is not allowed"));
        } else if self.svg_depth == 0 && tag != "svg" && !allow::HTML_ELEMENTS.contains(&tag) {
            self.violation(|| format!("<{tag}> is not an element Designer may use"));
        }
        if tag == "svg" && self.svg_depth == 0 {
            self.svg_base = self.stack.len();
        }
        if self.svg_depth > 0 || tag == "svg" {
            self.svg_elements += 1;
            if self.svg_elements > SVG_ELEMENT_CAP {
                return Err(Abort::SvgElements);
            }
            if self.container_depth > 0 {
                self.container_children += 1;
                if self.container_children > SVG_CONTAINER_CAP {
                    return Err(Abort::SvgChildren);
                }
            }
            if !allow::SVG_ELEMENTS.contains(&tag) {
                self.violation(|| format!("<{tag}> is not allowed inside svg"));
            }
        }
        if tag == "title" && self.head_depth == 0 {
            self.violation(|| "<title> is only allowed inside <head>".to_string());
        }
        match tag {
            "img" if !attrs.iter().any(|a| a.name == "alt") => self.missing_alt += 1,
            "meta" => self.meta(attrs),
            "link" => self.link_tag(attrs),
            _ => {}
        }
        let extra = allow::element_attributes(tag);
        for a in attrs {
            self.attribute(tag, extra, a)?;
            if self.ctx.over {
                break;
            }
        }
        let hidden = is_hidden(attrs);
        self.push(tag, self_closing, hidden)
    }

    fn push(&mut self, tag: &str, self_closing: bool, hidden: bool) -> Result<(), Abort> {
        if self.broken || VOID.contains(&tag) {
            return Ok(());
        }
        if self_closing && (tag == "svg" || self.svg_depth > 0) {
            return Ok(());
        }
        if self.stack.len() >= self.max_depth {
            return Err(Abort::Depth);
        }
        if self.svg_depth > 0 && self.stack.len().saturating_sub(self.svg_base) >= SVG_DEPTH_CAP {
            return Err(Abort::SvgDepth);
        }
        match tag {
            "svg" => self.svg_depth += 1,
            name if self.svg_depth > 0 && SVG_CONTAINERS.contains(&name) => {
                self.container_depth += 1;
                if matches!(name, "clippath" | "mask") {
                    self.mask_depth += 1;
                }
            }
            "head" => self.head_depth += 1,
            _ => {}
        }
        let hidden = hidden || self.hidden_depth > 0;
        if hidden {
            self.hidden_depth += 1;
        }
        self.stack.push(Open {
            name: tag.to_string(),
            hidden,
        });
        if tag == "h1" && !hidden && self.h1_open.is_none() {
            self.h1_open = Some(self.stack.len());
        }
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
        let Some(top) = self.stack.last() else {
            self.broken = true;
            self.violation(|| format!("</{name}> closes nothing"));
            return;
        };
        if top.name != name {
            let top = top.name.clone();
            self.broken = true;
            self.violation(|| format!("</{name}> does not close the open <{top}>"));
            return;
        }
        let depth = self.stack.len();
        if let Some(open) = self.stack.pop() {
            if open.hidden {
                self.hidden_depth = self.hidden_depth.saturating_sub(1);
            }
        }
        match name {
            "svg" => self.svg_depth = self.svg_depth.saturating_sub(1),
            name if self.svg_depth > 0 && SVG_CONTAINERS.contains(&name) => {
                self.container_depth = self.container_depth.saturating_sub(1);
                if matches!(name, "clippath" | "mask") {
                    self.mask_depth = self.mask_depth.saturating_sub(1);
                }
            }
            "head" => self.head_depth = self.head_depth.saturating_sub(1),
            "html" => self.html_closed = true,
            "h1" if self.h1_open == Some(depth) => {
                self.h1_open = None;
                if !self.wanted.is_empty() && normalize_name(&self.h1_text).contains(self.wanted) {
                    self.h1_has_name = true;
                }
                self.h1_text.clear();
            }
            _ => {}
        }
    }
}

/// Does a link target name a file whose extension is `css` (any case), not
/// counting a query or fragment?
fn names_a_css_file(href: &str) -> bool {
    let path = href.split(['?', '#']).next().unwrap_or(href);
    Limits::extension_of(path) == "css"
}

/// Is `value` exactly one `url(#id)` (letters, digits, `_` and `-` in the id),
/// optionally followed by one plain fallback word such as `red` or `#fff`?
fn is_local_reference(value: &str) -> bool {
    let t = value.trim_matches(|c| matches!(c, ' ' | '\n'));
    let Some(rest) = t.strip_prefix("url(#") else {
        return false;
    };
    let Some(close) = rest.find(')') else {
        return false;
    };
    let id = &rest[..close];
    !id.is_empty()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        && rest[close + 1..]
            .trim()
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'#')
}

/// Is `content` exactly the two pairs `width=device-width` and
/// `initial-scale=1`, in that order? Pieces are split on commas and on `=` and
/// trimmed at their ends only; spaces inside a word are never removed.
fn viewport_is_exact(content: &str) -> bool {
    fn trim(s: &str) -> &str {
        s.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c'))
    }
    fn pair(piece: &str) -> Option<(&str, &str)> {
        piece
            .split_once('=')
            .map(|(key, value)| (trim(key), trim(value)))
    }
    let mut pieces = content.split(',');
    let (Some(first), Some(second), None) = (pieces.next(), pieces.next(), pieces.next()) else {
        return false;
    };
    pair(first) == Some(("width", "device-width")) && pair(second) == Some(("initial-scale", "1"))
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

/// Scan one html page or svg file. Charges its tokens and url checks to
/// `ctx.used`.
fn scan_page(ctx: &mut Ctx<'_>, bytes: &[u8], job: &Job<'_>, summary: &mut Summary) {
    let kind = if job.mode == Mode::SvgFile {
        "svg file"
    } else {
        "page"
    };
    let Some(source) = read_text(ctx, bytes, kind) else {
        return;
    };
    let limits = job.limits;
    let caps = Caps {
        max_tokens: ctx.limit,
        max_attrs: limits.max_tag_attributes,
        max_value: limits.max_attr_value_bytes,
    };
    let used = ctx.used;
    let mut page = Page {
        ctx,
        summary,
        mode: job.mode,
        is_index: job.is_index,
        wanted: job.wanted,
        max_depth: limits.max_html_depth,
        visible: String::new(),
        missing_alt: 0,
        stack: Vec::new(),
        svg_depth: 0,
        head_depth: 0,
        hidden_depth: 0,
        broken: false,
        svg_base: 0,
        elements: 0,
        text_bytes: 0,
        svg_elements: 0,
        mask_depth: 0,
        svg_references: 0,
        stylesheet_links: 0,
        container_depth: 0,
        container_children: 0,
        started: false,
        doctype_seen: false,
        html_seen: false,
        html_closed: false,
        head_seen: false,
        body_seen: false,
        root_seen: false,
        head_first_pending: false,
        charset_ok: false,
        charset_reported: false,
        charset_at: None,
        viewport_metas: 0,
        viewport_ok: false,
        h1_open: None,
        h1_text: String::new(),
        h1_has_name: false,
        title_has_name: false,
    };
    let outcome = tokenize(source, &caps, used, |ev| page.event(ev));
    if let Err(abort) = outcome {
        let detail = match abort {
            Abort::Tokens
                if caps.max_tokens < limits.max_html_tokens
                    && job.budget < limits.max_html_tokens =>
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
            Abort::Srcset => format!("a srcset has more than {SRCSET_CAP} entries"),
            Abort::Elements => format!("the page has more than {} elements", allow::PAGE_ELEMENTS),
            Abort::Text => format!(
                "the page has more than {} bytes of visible text",
                allow::PAGE_TEXT_BYTES
            ),
            Abort::SvgElements => {
                format!("the page has more than {SVG_ELEMENT_CAP} svg elements")
            }
            Abort::SvgDepth => format!("an svg is nested more than {SVG_DEPTH_CAP} deep"),
            Abort::SvgReferences => {
                format!("the page has more than {SVG_REFERENCE_CAP} svg url(#id) references")
            }
            Abort::SvgChildren => format!(
                "the masks, clipPaths, patterns, markers and filters of the page hold more than {SVG_CONTAINER_CAP} elements"
            ),
        };
        let file = page.ctx.file;
        page.ctx
            .sink
            .push(Code::HtmlTooComplex, Some(file), &detail);
        return;
    }
    if !page.broken {
        if let Some(open) = page.parent().map(str::to_string) {
            page.violation(|| format!("<{open}> is never closed"));
        }
    }
    if page.mode == Mode::SvgFile {
        if !page.root_seen {
            page.violation(|| "an svg file must hold an <svg> element".to_string());
        }
        return;
    }
    if !page.doctype_seen {
        page.violation(|| "the page must start with <!doctype html>".to_string());
    }
    if !page.html_seen {
        page.violation(|| "the page has no <html> element".to_string());
    }
    if page.html_seen && !page.head_seen {
        page.violation(|| "the page has no <head>".to_string());
    }
    if page.html_seen && !page.body_seen {
        page.violation(|| "the page has no <body>".to_string());
    }
    if !page.charset_ok && !page.charset_reported {
        page.violation(|| "no <meta charset=\"utf-8\"> as the first element in <head>".to_string());
    }

    let words = collapse_whitespace(&page.visible);
    page.visible = String::new();
    let file = page.ctx.file;
    if page.viewport_metas == 0 || !page.viewport_ok {
        page.ctx.sink.push(
            Code::MissingViewport,
            Some(file),
            "no viewport meta tag with content exactly width=device-width, initial-scale=1",
        );
    }
    if page.viewport_metas > 1 {
        page.violation(|| "more than one viewport meta tag".to_string());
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
    if page.is_index {
        page.summary.index_seen = true;
        page.summary.title_has_name = page.title_has_name;
        page.summary.h1_has_name = page.h1_has_name;
    }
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

    /// Measures how long a call took. Wall time on a busy machine says little, so
    /// where `ps` can report this process's CPU time (macOS and Linux) the CPU
    /// seconds are used; elsewhere, wall seconds. Run under nextest (one process
    /// per test) so that other tests do not add to the CPU time.
    struct Clock {
        wall: Instant,
        cpu: Option<f64>,
    }

    impl Clock {
        fn start() -> Self {
            Self {
                wall: Instant::now(),
                cpu: cpu_seconds(),
            }
        }

        fn elapsed(&self) -> f64 {
            match (self.cpu, cpu_seconds()) {
                (Some(before), Some(after)) => (after - before).max(0.0),
                _ => self.wall.elapsed().as_secs_f64(),
            }
        }
    }

    /// CPU seconds this process has used, from `ps -o time=` (`[[d-]h:]m:ss.ss`).
    fn cpu_seconds() -> Option<f64> {
        let out = std::process::Command::new("ps")
            .args(["-o", "time=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        let text = std::str::from_utf8(&out.stdout).ok()?.trim().to_string();
        let (days, rest) = match text.split_once('-') {
            Some((d, r)) => (d.parse::<f64>().ok()?, r.to_string()),
            None => (0.0, text),
        };
        let mut secs = 0.0;
        for part in rest.split(':') {
            secs = secs * 60.0 + part.parse::<f64>().ok()?;
        }
        Some(days * 86_400.0 + secs)
    }

    #[global_allocator]
    static ALLOC: PeakAlloc = PeakAlloc;

    const MAX_FILE: usize = 8 * 1024 * 1024;

    fn facts() -> BusinessFacts {
        BusinessFacts {
            name: "Sunrise Tyres".into(),
            phone_e164: "+27825550142".into(),
            whatsapp_e164: None,
            address: None,
            email: None,
            facebook_url: None,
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
        let started = Clock::start();
        let r = check(&b, &facts(), &Limits::default());
        let took = started.elapsed();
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
        let started = Clock::start();
        let _ = check(&b, &facts(), &Limits::default());
        let took = started.elapsed();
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

    #[test]
    fn round_six_shapes() {
        let style =
            |unit: &str| format!("<style>{}</style>", unit.repeat(MAX_FILE / unit.len() - 2));
        assert_bounded("css of open url(", style("url("));
        assert_bounded("css of nested url(", style("url(url(url(url("));
        assert_bounded("css of open image-set(", style("image-set("));
        assert_bounded("css of image-set entries", style("image-set(url(x) 1x,"));
        assert_bounded("css of local urls", style("a{background:url(x.png)}"));
        assert_bounded("css of invisible characters", style("\u{200b}"));
        assert_bounded("css of tabs", style("\t"));
        assert_bounded(
            "svg of references",
            shape(
                "<svg><mask id=\"m\"><circle/></mask>",
                "<rect mask=\"url(#m)\"/>",
            ),
        );
        assert_bounded(
            "svg of one huge mask",
            shape("<svg><mask id=\"m\">", "<circle/>"),
        );
        assert_bounded("svg of masks", shape("<svg>", "<mask><circle/></mask>"));
    }

    #[test]
    fn round_four_shapes() {
        let unknown = format!(
            "<p {}></p>",
            (0..100)
                .map(|i| format!("x{i}=\"\""))
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert_bounded("100 unknown attributes per tag", shape("", &unknown));
        let urls = format!(
            "<p {}></p>",
            (0..100)
                .map(|i| format!("data-{i}=\"url(x)\""))
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert_bounded("100 url attributes per tag", shape("", &urls));
        assert_bounded("svg of use elements", shape("<svg>", "<use href=\"#a\"/>"));
        assert_bounded("svg of groups", shape("<svg>", "<g></g>"));
        assert_bounded("svg of deep groups", shape("<svg>", "<g>"));
        assert_bounded(
            "masks that name masks",
            shape("<svg><mask>", "<rect mask=\"url(#m)\"/>"),
        );
        assert_bounded(
            "slashes in css",
            format!("<style>{}</style>", "//".repeat(MAX_FILE / 2 - 20)),
        );
        assert_bounded(
            "comment markers in css strings",
            format!(
                "<style>{}</style>",
                "a{content:'/*'}".repeat(MAX_FILE / 15 - 2)
            ),
        );
        assert_bounded(
            "viewport metas",
            shape(
                "",
                "<meta name=viewport content=\"width=device-width , initial-scale=1\">",
            ),
        );
    }
}
