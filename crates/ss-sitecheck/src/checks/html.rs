//! html and css content. Each page is parsed once; one walk over the tree
//! collects links, text and contact facts. Stylesheets, `<style>` blocks and
//! `style` attributes go through the same url rules.

use std::collections::HashSet;

use scraper::{Html, Node};

use super::files::Names;
use super::Sink;
use crate::{Bundle, BusinessFacts, Code, Limits};

const EM_DASH: char = '\u{2014}';
/// Most entries read from one `srcset`.
const SRCSET_CAP: usize = 200;

/// What the pages said about contact details and the name. `facts::judge`
/// turns this into findings.
#[derive(Default)]
pub(crate) struct Summary {
    /// Every `tel:` link: file and the digits of its number.
    pub(crate) tel: Vec<(String, String)>,
    /// Every WhatsApp link: file and the digits of its number, when it has one.
    pub(crate) whatsapp: Vec<(String, Option<String>)>,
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
    /// Anything else with an href or src: only the root-relative rule applies.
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

/// Resolve a relative path against the folder of the file that holds it.
/// `None` when it climbs out of the bundle.
fn resolve(dir: &str, path: &str) -> Option<String> {
    let decoded = percent_decode(path);
    let is_dir = decoded.is_empty()
        || decoded.ends_with('/')
        || decoded == "."
        || decoded == ".."
        || decoded.ends_with("/.")
        || decoded.ends_with("/..");
    let mut stack: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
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

struct Ctx<'a, 'b> {
    file: &'a str,
    dir: &'a str,
    exists: &'a HashSet<&'b str>,
    sink: &'a mut Sink,
}

impl Ctx<'_, '_> {
    fn url(&mut self, raw: &str, role: Role, what: &str) {
        match classify(raw) {
            UrlKind::SelfRef | UrlKind::Special => {}
            UrlKind::RootRelative => self.sink.push(
                Code::RootRelativeLink,
                Some(self.file),
                &format!("{what} starts with a single slash: {raw}"),
            ),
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
                    .push(code, Some(self.file), &format!("{what} {why}: {raw}"));
            }
            UrlKind::Relative(path) => {
                if matches!(role, Role::Form | Role::Plain) {
                    return;
                }
                let found =
                    resolve(self.dir, &path).is_some_and(|p| self.exists.contains(p.as_str()));
                if !found {
                    self.sink.push(
                        Code::BrokenLink,
                        Some(self.file),
                        &format!("{what} points at nothing in the bundle: {raw}"),
                    );
                }
            }
        }
    }
}

fn dir_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(d, _)| d)
}

/// Scan every html and css file that has a safe name and was loaded.
pub(crate) fn scan_all(
    bundle: &Bundle,
    limits: &Limits,
    facts: &BusinessFacts,
    names: &Names<'_>,
    sink: &mut Sink,
) -> Summary {
    let mut summary = Summary::default();
    let wanted = normalize_name(&facts.name);
    for (name, bytes) in bundle.files() {
        if !names.exists.contains(name.as_str())
            || u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limits.max_file_bytes
        {
            continue;
        }
        let mut ctx = Ctx {
            file: name,
            dir: dir_of(name),
            exists: &names.exists,
            sink,
        };
        match Limits::extension_of(name).as_str() {
            "html" => scan_page(
                &mut ctx,
                bytes,
                &wanted,
                limits.max_html_depth,
                &mut summary,
            ),
            "css" => scan_css(&mut ctx, &String::from_utf8_lossy(bytes)),
            _ => {}
        }
    }
    summary
}

fn scan_page(
    ctx: &mut Ctx<'_, '_>,
    bytes: &[u8],
    wanted: &str,
    max_depth: usize,
    summary: &mut Summary,
) {
    if nesting_exceeds(bytes, max_depth) {
        ctx.sink.push(
            Code::HtmlTooDeep,
            Some(ctx.file),
            &format!("tags are nested more than {max_depth} deep, so the page was not read"),
        );
        return;
    }
    let source = String::from_utf8_lossy(bytes);
    let doc = Html::parse_document(&source);
    let mut visible = String::new();
    let mut has_viewport = false;
    let mut missing_alt = 0usize;

    for node in doc.tree.nodes() {
        match node.value() {
            Node::Text(text) => {
                let parent = node
                    .parent()
                    .and_then(|p| p.value().as_element())
                    .map(|e| e.name());
                match parent {
                    Some("script") => {}
                    Some("style") => scan_css(ctx, &text.text),
                    _ => {
                        visible.push_str(&text.text);
                        visible.push(' ');
                    }
                }
            }
            Node::Element(el) => {
                let tag = el.name();
                if tag == "img" && el.attr("alt").is_none() {
                    missing_alt += 1;
                }
                if tag == "meta" {
                    let meta_name = el.attr("name").unwrap_or("").to_ascii_lowercase();
                    let content = el.attr("content").unwrap_or("");
                    if meta_name == "viewport" {
                        let squeezed: String = content
                            .chars()
                            .filter(|c| !c.is_whitespace())
                            .collect::<String>()
                            .to_ascii_lowercase();
                        if squeezed.contains("width=device-width") {
                            has_viewport = true;
                        }
                    } else if meta_name == "description" {
                        visible.push_str(content);
                        visible.push(' ');
                    }
                }
                for (attr, value) in el.attrs() {
                    match (tag, attr) {
                        (_, "style") => scan_css(ctx, value),
                        (_, "alt" | "title" | "placeholder") => {
                            visible.push_str(value);
                            visible.push(' ');
                        }
                        ("a" | "area", "href") => {
                            ctx.url(value, Role::Nav, "link");
                            note_contact(ctx.file, value, summary);
                        }
                        ("link", "href") => {
                            let role = link_role(el.attr("rel").unwrap_or(""));
                            ctx.url(value, role, "link tag");
                        }
                        ("script", "src") => ctx.url(value, Role::Script, "script"),
                        ("iframe" | "frame" | "embed", "src") | ("object", "data") => {
                            ctx.url(value, Role::Frame, "embedded frame");
                        }
                        ("img" | "source" | "video" | "audio" | "track" | "input", "src")
                        | ("video", "poster") => ctx.url(value, Role::Image, "media file"),
                        ("img" | "source", "srcset") => {
                            for entry in value.split(',').take(SRCSET_CAP) {
                                if let Some(first) = entry.split_whitespace().next() {
                                    ctx.url(first, Role::Image, "srcset image");
                                }
                            }
                        }
                        ("form", "action") | (_, "formaction") => {
                            ctx.url(value, Role::Form, "form");
                        }
                        (_, "href" | "src" | "action" | "data" | "poster") => {
                            ctx.url(value, Role::Plain, "reference");
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    let words = collapse_whitespace(&visible);
    if !has_viewport {
        ctx.sink.push(
            Code::MissingViewport,
            Some(ctx.file),
            "no viewport meta tag with width=device-width",
        );
    }
    for found in placeholders(&words) {
        ctx.sink.push(
            Code::PlaceholderText,
            Some(ctx.file),
            &format!("placeholder text left in the page: {found}"),
        );
    }
    let dashes = words.matches(EM_DASH).count();
    if dashes > 0 {
        ctx.sink.push(
            Code::EmDash,
            Some(ctx.file),
            &format!("{dashes} em-dash characters in the words"),
        );
    }
    if missing_alt > 0 {
        ctx.sink.push(
            Code::MissingAlt,
            Some(ctx.file),
            &format!("{missing_alt} images without an alt attribute"),
        );
    }
    if !wanted.is_empty() && normalize_name(&words).contains(wanted) {
        summary.name_found = true;
    }
}

/// Tags that never nest, or whose end tag a browser supplies on its own.
const FLAT_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr", "p", "li", "dt", "dd", "tr", "td", "th", "thead", "tbody", "tfoot", "option",
    "optgroup", "colgroup", "html", "head", "body",
];

/// A cheap, single-pass estimate of how deep the tags nest, made before the
/// real parse. True when it passes `max`. Stray end tags never go below zero;
/// script, style, comments and quoted attribute values are skipped.
fn nesting_exceeds(b: &[u8], max: usize) -> bool {
    let n = b.len();
    let mut i = 0;
    let mut depth = 0usize;
    while i < n {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let Some(&next) = b.get(i + 1) else { break };
        if b[i + 1..].starts_with(b"!--") {
            i = find(b, i + 4, b"-->", false).map_or(n, |e| e + 3);
            continue;
        }
        if next == b'!' || next == b'?' {
            i = find(b, i + 2, b">", false).map_or(n, |e| e + 1);
            continue;
        }
        let closing = next == b'/';
        let name_start = i + 1 + usize::from(closing);
        let mut name_end = name_start;
        while name_end < n && (b[name_end].is_ascii_alphanumeric() || b[name_end] == b'-') {
            name_end += 1;
        }
        if name_end == name_start {
            i += 1;
            continue;
        }
        let name = String::from_utf8_lossy(&b[name_start..name_end]).to_ascii_lowercase();
        // Find the end of the tag, skipping quoted values.
        let mut j = name_end;
        let mut quote = 0u8;
        while j < n {
            let c = b[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        let self_closing = j > 0 && b.get(j - 1) == Some(&b'/');
        i = (j + 1).min(n);
        if closing {
            if !FLAT_TAGS.contains(&name.as_str()) {
                depth = depth.saturating_sub(1);
            }
            continue;
        }
        if matches!(name.as_str(), "script" | "style" | "textarea" | "title") {
            let end_tag = format!("</{name}");
            i = find(b, i, end_tag.as_bytes(), true).unwrap_or(n);
            continue;
        }
        if self_closing || FLAT_TAGS.contains(&name.as_str()) {
            continue;
        }
        depth += 1;
        if depth > max {
            return true;
        }
    }
    false
}

fn find(hay: &[u8], from: usize, needle: &[u8], ignore_case: bool) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| {
            if ignore_case {
                w.eq_ignore_ascii_case(needle)
            } else {
                w == needle
            }
        })
        .map(|p| p + from)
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

/// Record a tel: or WhatsApp link for `facts::judge`.
fn note_contact(file: &str, raw: &str, summary: &mut Summary) {
    let url = clean_url(raw);
    let lower = url.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("tel:") {
        summary
            .tel
            .push((file.to_string(), digits(&percent_decode(rest))));
        return;
    }
    if lower.starts_with("whatsapp:") {
        summary
            .whatsapp
            .push((file.to_string(), phone_param(&lower)));
        return;
    }
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("//"));
    let Some(rest) = after_scheme else { return };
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
        summary.whatsapp.push((file.to_string(), number));
    } else if host == "whatsapp.com" || host.ends_with(".whatsapp.com") {
        summary.whatsapp.push((file.to_string(), phone_param(path)));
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

pub(crate) fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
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

/// Lower case, curly quotes made straight, whitespace collapsed.
pub(crate) fn normalize_name(s: &str) -> String {
    let lowered: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{00b4}' => '\'',
            c => c,
        })
        .collect();
    collapse_whitespace(&lowered)
}

/// Placeholder text a person would never mean to ship: lorem ipsum, a
/// bracketed ALL CAPS token such as `[COMPANY NAME]`, and `{{ tokens }}`.
/// At most five, each once.
pub(crate) fn placeholders(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: String| {
        if out.len() < 5 && !out.contains(&s) {
            out.push(s);
        }
    };
    if b.windows(11)
        .any(|w| w.eq_ignore_ascii_case(b"lorem ipsum"))
    {
        add("lorem ipsum".to_string());
    }
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'[' {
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
                add(String::from_utf8_lossy(&b[i..=j]).into_owned());
            }
        } else if b[i] == b'{' && b.get(i + 1) == Some(&b'{') {
            let limit = (i + 82).min(b.len());
            let mut j = i + 2;
            while j + 1 < limit {
                if b[j] == b'}' && b[j + 1] == b'}' {
                    if j > i + 2 {
                        add(String::from_utf8_lossy(&b[i..j + 2]).into_owned());
                    }
                    break;
                }
                j += 1;
            }
        }
        i += 1;
    }
    out
}

/// Urls inside a stylesheet, `<style>` block or `style` attribute.
fn scan_css(ctx: &mut Ctx<'_, '_>, css: &str) {
    let text = strip_css_comments(css);
    let lower = text.to_ascii_lowercase();

    let mut pos = 0;
    while let Some(i) = lower[pos..].find("url(") {
        let at = pos + i;
        let start = at + 4;
        let Some(len) = text[start..].find(')') else {
            break;
        };
        let inner = text[start..start + len]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .trim();
        let role = if lower[..at].trim_end().ends_with("@import") {
            Role::Script
        } else {
            Role::Image
        };
        ctx.url(inner, role, "css url");
        pos = start + len + 1;
    }

    let mut pos = 0;
    while let Some(i) = lower[pos..].find("@import") {
        let start = pos + i + 7;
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

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(end) => rest = &rest[i + 2 + end + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_found() {
        assert_eq!(
            placeholders("Hi [COMPANY NAME] and LOREM  ipsum"),
            vec!["[COMPANY NAME]"]
        );
        assert_eq!(placeholders("Lorem ipsum"), vec!["lorem ipsum"]);
        assert_eq!(placeholders("call {{ phone }} now"), vec!["{{ phone }}"]);
        assert!(placeholders("a [b] c [OK] d [x1] {{}}").is_empty());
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
    fn nesting_estimate() {
        assert!(nesting_exceeds("<div>".repeat(300).as_bytes(), 200));
        assert!(!nesting_exceeds("<div></div>".repeat(5000).as_bytes(), 200));
        assert!(!nesting_exceeds("<p>x".repeat(5000).as_bytes(), 200));
        assert!(!nesting_exceeds("<li>x".repeat(5000).as_bytes(), 200));
        assert!(!nesting_exceeds(
            "<br><img src=a><br/>".repeat(5000).as_bytes(),
            200
        ));
        assert!(!nesting_exceeds(
            "<!-- <div><div><div> -->".repeat(500).as_bytes(),
            3
        ));
        assert!(!nesting_exceeds(
            b"<script>if (a<b) {document.write('<div><div><div><div>')}</script>",
            2
        ));
        assert!(!nesting_exceeds(b"<a title=\"<div><div><div>\">x</a>", 2));
        assert!(!nesting_exceeds("</div>".repeat(5000).as_bytes(), 2));
        assert!(nesting_exceeds("<DIV>".repeat(10).as_bytes(), 5));
    }

    #[test]
    fn resolve_handles_dots_and_directories() {
        assert_eq!(resolve("", "a/../b.html").as_deref(), Some("b.html"));
        assert_eq!(resolve("x", "../b.html").as_deref(), Some("b.html"));
        assert_eq!(resolve("x", "../../b.html"), None);
        assert_eq!(resolve("", "sub/").as_deref(), Some("sub/index.html"));
        assert_eq!(resolve("", "./").as_deref(), Some("index.html"));
        assert_eq!(resolve("", "a%20b.html").as_deref(), Some("a b.html"));
    }
}
