//! Hard limits and the one path-safety rule every name in a bundle must pass.

/// File extensions a bundle may contain (lower case, no dot).
pub const ALLOWED_EXTENSIONS: &[&str] = &[
    "html", "css", "js", "json", "svg", "png", "jpg", "jpeg", "webp", "avif", "gif", "woff2",
    "txt", "xml", "ico",
];

/// Extensions that count as images for the `large_image` warning.
pub(crate) const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "avif", "gif"];

const MB: u64 = 1024 * 1024;

/// Everything `check` will not go beyond. Every bound is applied before any
/// per-file work, so a hostile bundle costs at most one pass over its names.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Most entries a bundle may hold.
    pub max_files: usize,
    /// Most bytes (declared sizes included) across the whole bundle.
    pub max_total_bytes: u64,
    /// Most bytes in one file.
    pub max_file_bytes: u64,
    /// Images over this size get a `large_image` warning.
    pub large_image_bytes: u64,
    /// Most bytes `manifest.json` may have before it is refused unparsed.
    pub max_manifest_bytes: u64,
    /// Longest entry name, in bytes.
    pub max_path_len: usize,
    /// Most `/` separated segments in an entry name.
    pub max_path_depth: usize,
    /// Most tokens (tags, comments, text runs) one html file may hold.
    pub max_html_tokens: usize,
    /// Most html tokens across the whole bundle.
    pub max_html_tokens_total: usize,
    /// Deepest nesting of open elements in one html file.
    pub max_html_depth: usize,
    /// Most attributes one tag may carry (repeats included).
    pub max_tag_attributes: usize,
    /// Longest attribute value, in bytes.
    pub max_attr_value_bytes: usize,
    /// Allowed extensions, lower case, no dot.
    pub allowed_extensions: &'static [&'static str],
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_files: 2_000,
            max_total_bytes: 25 * MB,
            max_file_bytes: 8 * MB,
            large_image_bytes: MB + MB / 2,
            max_manifest_bytes: MB,
            max_path_len: 260,
            max_path_depth: 16,
            max_html_tokens: 300_000,
            max_html_tokens_total: 2_000_000,
            max_html_depth: 256,
            max_tag_attributes: 100,
            max_attr_value_bytes: 1024 * 1024,
            allowed_extensions: ALLOWED_EXTENSIONS,
        }
    }
}

const RESERVED_DEVICE_NAMES: &[&str] = &[
    "con",
    "prn",
    "aux",
    "nul",
    "conin$",
    "conout$",
    "com1",
    "com2",
    "com3",
    "com4",
    "com5",
    "com6",
    "com7",
    "com8",
    "com9",
    "com\u{b9}",
    "com\u{b2}",
    "com\u{b3}",
    "lpt1",
    "lpt2",
    "lpt3",
    "lpt4",
    "lpt5",
    "lpt6",
    "lpt7",
    "lpt8",
    "lpt9",
    "lpt\u{b9}",
    "lpt\u{b2}",
    "lpt\u{b3}",
];

/// Characters Windows refuses in a file name.
const WINDOWS_RESERVED_CHARS: &[char] = &['<', '>', '"', '|', '?', '*'];

/// Invisible or direction-changing characters that are not control characters
/// but would hide or reorder a name on screen.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}'
            | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
    )
}

impl Limits {
    /// Why `name` is not a safe relative path inside a bundle, or `None` when it
    /// is safe. The answer is a short stable word used in finding details.
    ///
    /// Rejected: empty, over-long or over-deep names, absolute paths, backslashes,
    /// colons (drive letters and streams), control, invisible and bidi
    /// characters, the characters Windows refuses (`< > " | ? *`), empty, `.`
    /// and `..` segments, segments Windows would rewrite (trailing dot or space)
    /// and Windows device names (`CON`, `NUL .html`, `CONIN$`, `COM1`, `LPT\u{b9}`).
    pub fn path_problem(&self, name: &str) -> Option<&'static str> {
        if name.is_empty() {
            return Some("empty_name");
        }
        if name.len() > self.max_path_len {
            return Some("name_too_long");
        }
        if name.starts_with('/') {
            return Some("absolute_path");
        }
        if name.contains('\\') {
            return Some("backslash");
        }
        if name.contains(':') {
            return Some("colon");
        }
        if name.chars().any(|c| c.is_control()) {
            return Some("control_character");
        }
        if name.chars().any(is_invisible_format) {
            return Some("invisible_or_bidi_character");
        }
        if name.contains(WINDOWS_RESERVED_CHARS) {
            return Some("windows_reserved_character");
        }
        let mut depth = 0usize;
        for seg in name.split('/') {
            depth += 1;
            match seg {
                "" => return Some("empty_segment"),
                "." => return Some("dot_segment"),
                ".." => return Some("parent_segment"),
                _ => {}
            }
            if seg.ends_with('.') || seg.ends_with(' ') {
                return Some("windows_trailing_dot_or_space");
            }
            // Windows ignores spaces and dots after the stem: "nul .html" is NUL.
            let stem = seg
                .split('.')
                .next()
                .unwrap_or(seg)
                .trim_end_matches(' ')
                .to_lowercase();
            if RESERVED_DEVICE_NAMES.contains(&stem.as_str()) {
                return Some("reserved_device_name");
            }
        }
        if depth > self.max_path_depth {
            return Some("too_deep");
        }
        None
    }

    /// Lower-case extension of the last segment, or "" when there is none.
    pub(crate) fn extension_of(name: &str) -> String {
        let last = name.rsplit('/').next().unwrap_or(name);
        match last.rsplit_once('.') {
            Some((_, ext)) => ext.to_ascii_lowercase(),
            None => String::new(),
        }
    }

    pub(crate) fn extension_allowed(&self, ext: &str) -> bool {
        self.allowed_extensions.contains(&ext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names_pass() {
        let l = Limits::default();
        for n in [
            "index.html",
            "assets/a.png",
            "review/home-390.png",
            "a b/c.css",
        ] {
            assert_eq!(l.path_problem(n), None, "{n}");
        }
    }

    #[test]
    fn hostile_names_are_named() {
        let l = Limits::default();
        let cases = [
            ("", "empty_name"),
            ("../x.html", "parent_segment"),
            ("a/../../x", "parent_segment"),
            ("/etc/passwd", "absolute_path"),
            ("a\\b.html", "backslash"),
            ("C:/x.html", "colon"),
            ("a/./b", "dot_segment"),
            ("a//b", "empty_segment"),
            ("dir/", "empty_segment"),
            ("a\0b.html", "control_character"),
            ("aux.html", "reserved_device_name"),
            ("x/NUL.txt", "reserved_device_name"),
            ("x. ", "windows_trailing_dot_or_space"),
            ("x.html.", "windows_trailing_dot_or_space"),
            ("nul .html", "reserved_device_name"),
            ("CONIN$.txt", "reserved_device_name"),
            ("conout$", "reserved_device_name"),
            ("COM\u{b9}.png", "reserved_device_name"),
            ("lpt\u{b3} .css", "reserved_device_name"),
            ("a<b.html", "windows_reserved_character"),
            ("a\"b.html", "windows_reserved_character"),
            ("a|b.html", "windows_reserved_character"),
            ("a?b.html", "windows_reserved_character"),
            ("a*b.html", "windows_reserved_character"),
            ("a\u{202e}b.html", "invisible_or_bidi_character"),
            ("a\u{200b}b.html", "invisible_or_bidi_character"),
        ];
        for (n, why) in cases {
            assert_eq!(l.path_problem(n), Some(why), "{n:?}");
        }
        assert_eq!(l.path_problem(&"a".repeat(300)), Some("name_too_long"));
        assert_eq!(l.path_problem(&"a/".repeat(20)), Some("empty_segment"));
        assert_eq!(
            l.path_problem(&format!("{}x", "a/".repeat(20))),
            Some("too_deep")
        );
    }
}
