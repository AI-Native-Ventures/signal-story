//! The strict html subset (ruling R59): everything outside it is a blocking
//! finding. Includes every attack string from the second review and the
//! charset rules.

use std::path::Path;

use ss_sitecheck::{check, Bundle, BusinessFacts, Code, Limits, Report};

fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
}

fn load_dir(root: &Path, dir: &Path, bundle: &mut Bundle) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            load_dir(root, &path, bundle);
        } else {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|c| c.as_os_str().to_str().unwrap())
                .collect::<Vec<_>>()
                .join("/");
            bundle.insert(rel, std::fs::read(&path).unwrap());
        }
    }
}

fn good() -> Bundle {
    let root = fixtures().join("good");
    let mut b = Bundle::new();
    load_dir(&root, &root, &mut b);
    b
}

fn facts() -> BusinessFacts {
    let text = std::fs::read_to_string(fixtures().join("good-facts.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn run(b: &Bundle) -> Report {
    check(b, &facts(), &Limits::default())
}

fn edit(b: &mut Bundle, name: &str, f: impl FnOnce(String) -> String) {
    let bytes = b.remove(name).unwrap_or_else(|| panic!("no {name}"));
    b.insert(name, f(String::from_utf8(bytes).unwrap()).into_bytes());
}

/// The good bundle with `snippet` put at the end of `<main>` on the home page.
fn with_body(snippet: &str) -> Bundle {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", &format!("{snippet}</main>"))
    });
    b
}

/// The good bundle with `index.html` replaced by `page`.
fn with_page(page: &str) -> Bundle {
    let mut b = good();
    b.remove("index.html");
    b.insert("index.html", page.as_bytes().to_vec());
    b
}

fn assert_blocked(b: &Bundle, what: &str) -> Report {
    let r = run(b);
    assert!(r.has_blocking(), "{what}: not blocked, {:#?}", r.findings);
    r
}

fn assert_not_allowed(b: &Bundle, what: &str) {
    let r = assert_blocked(b, what);
    assert!(r.has(Code::HtmlNotAllowed), "{what}: {:#?}", r.findings);
}

const EVIL_IMG: &str = "<img src=\"http://evil.example/x.png\">";
const EVIL_SCRIPT: &str = "<script src=\"https://evil.example/x.js\"></script>";

// ---------- N1: rcdata and rawtext elements ----------

#[test]
fn n1_attack_strings_are_all_blocked() {
    for snippet in [
        format!("<title><!--</title>{EVIL_IMG}-->"),
        format!("<textarea><!--</textarea>{EVIL_SCRIPT}-->"),
        format!("<title><script></title>{EVIL_IMG}"),
        format!("<title><a x=\"</title>{EVIL_IMG}<p y=\">"),
        format!("<xmp><!--</xmp>{EVIL_IMG}-->"),
        format!("<iframe><!--</iframe>{EVIL_IMG}-->"),
        format!("<noscript><style></noscript>{EVIL_IMG}"),
        format!("<noembed><!--</noembed>{EVIL_IMG}-->"),
        format!("<noframes><!--</noframes>{EVIL_IMG}-->"),
        format!("<plaintext>{EVIL_IMG}"),
    ] {
        assert_not_allowed(&with_body(&snippet), &snippet);
    }
}

#[test]
fn n1_a_fake_viewport_inside_a_title_or_noscript_does_not_count() {
    let viewport = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">";
    for wrapper in [("<title>", "</title>"), ("<noscript>", "</noscript>")] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(viewport, &format!("{}{viewport}{}", wrapper.0, wrapper.1))
        });
        let r = assert_blocked(&b, wrapper.0);
        assert!(r.has(Code::HtmlNotAllowed), "{:#?}", r.findings);
    }
    // A bare title holding markup is refused, so it cannot hide the real one.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "<title>Home | Sunrise Tyres</title>",
            "<title>a<b>c</title>",
        )
    });
    assert_not_allowed(&b, "title with <");
}

#[test]
fn each_banned_element_is_blocked() {
    for tag in [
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
    ] {
        let page = format!("<{tag}></{tag}>");
        assert_not_allowed(&with_body(&page), &page);
        let upper = format!("<{}></{}>", tag.to_uppercase(), tag.to_uppercase());
        assert_not_allowed(&with_body(&upper), &upper);
    }
    // And the void and self-closing spellings.
    for page in [
        "<input>",
        "<base href=\"x.html\">",
        "<embed src=\"assets/logo.png\">",
        "<form/>",
    ] {
        assert_not_allowed(&with_body(page), page);
    }
}

// ---------- N2: foreign content ----------

#[test]
fn n2_attack_strings_are_all_blocked() {
    for snippet in [
        format!("<svg></math><script>{EVIL_IMG}</script>"),
        format!("<svg><foreignObject><div></svg></div></foreignObject><script>{EVIL_IMG}</script>"),
        format!("<svg><div></div><script>/*<!--*/</script>{EVIL_IMG}"),
        format!("<svg><foreignObject><script>/*<!--*/</script>{EVIL_IMG}"),
        format!("<math><svg><script>{EVIL_IMG}</script></svg></math>"),
        "<svg><foreignObject><p>hi</p></foreignObject></svg>".to_string(),
    ] {
        assert_not_allowed(&with_body(&snippet), &snippet);
    }
}

#[test]
fn svg_allow_list() {
    for tag in [
        "g",
        "path",
        "circle",
        "rect",
        "line",
        "polyline",
        "polygon",
        "ellipse",
        "defs",
        "linearGradient",
        "radialGradient",
        "stop",
        "clipPath",
        "mask",
        "symbol",
    ] {
        let page = format!("<svg><{tag}></{tag}></svg>");
        let r = run(&with_body(&page));
        assert!(!r.has_blocking(), "{tag}: {:#?}", r.findings);
    }
    let ok = "<svg viewBox=\"0 0 10 10\"><defs><symbol id=\"s\"><path d=\"M0 0\"/></symbol></defs><use href=\"#s\"/><circle cx=\"1\" cy=\"1\" r=\"1\"/></svg>";
    let r = run(&with_body(ok));
    assert!(!r.has_blocking(), "{:#?}", r.findings);
    for tag in [
        "script",
        "style",
        "title",
        "foreignObject",
        "image",
        "a",
        "div",
        "img",
        "animate",
        "set",
        "text",
        "desc",
        "switch",
        "iframe",
    ] {
        let page = format!("<svg><{tag}></{tag}></svg>");
        assert_not_allowed(&with_body(&page), &page);
    }
    for href in [
        "https://evil.example/x.svg#a",
        "x.svg#a",
        "assets/logo.png",
        "#",
        "",
        "/x.svg#a",
    ] {
        let page = format!("<svg><use href=\"{href}\"/></svg>");
        assert_not_allowed(&with_body(&page), &page);
        let page = format!("<svg><use xlink:href=\"{href}\"/></svg>");
        assert_not_allowed(&with_body(&page), &page);
    }
}

// ---------- N3: encodings ----------

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn n3_utf16_bom_polyglot_is_blocked() {
    let clean = std::fs::read(fixtures().join("good/index.html")).unwrap();
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(utf16le("<!--"));
    bytes.extend(&clean);
    if bytes.len() % 2 == 1 {
        bytes.push(b' ');
    }
    bytes.extend(utf16le("-->"));
    bytes.extend(utf16le(&format!("{EVIL_IMG}{EVIL_SCRIPT}")));
    let mut b = good();
    b.remove("index.html");
    b.insert("index.html", bytes);
    assert_not_allowed(&b, "utf-16 polyglot");
    // Big endian too, and a plain UTF-16 page.
    let mut be = vec![0xfe, 0xff];
    be.extend("<p>x</p>".encode_utf16().flat_map(u16::to_be_bytes));
    let mut b = good();
    b.remove("index.html");
    b.insert("index.html", be);
    assert_not_allowed(&b, "utf-16 be");
}

#[test]
fn encoding_rules() {
    let page = std::fs::read_to_string(fixtures().join("good/index.html")).unwrap();
    // A UTF-8 byte order mark.
    let mut b = good();
    b.remove("index.html");
    b.insert(
        "index.html",
        [b"\xef\xbb\xbf".as_slice(), page.as_bytes()].concat(),
    );
    assert_not_allowed(&b, "utf-8 bom");
    // Invalid UTF-8, a NUL, and other control characters.
    for junk in [
        b"\xff\xfe".as_slice(),
        b"\xc3(".as_slice(),
        b"\x00".as_slice(),
        b"\x01".as_slice(),
        b"\x1b".as_slice(),
        b"\x7f".as_slice(),
        "\u{85}".as_bytes(),
        "\u{9f}".as_bytes(),
    ] {
        let mut b = good();
        b.remove("index.html");
        let mut bytes = page.replace("</main>", "x</main>").into_bytes();
        let at = bytes.windows(2).position(|w| w == b"x<").unwrap() + 1;
        for (i, byte) in junk.iter().enumerate() {
            bytes.insert(at + i, *byte);
        }
        b.insert("index.html", bytes);
        assert_not_allowed(&b, &format!("{junk:?}"));
    }
    // Tab, line feed, carriage return and form feed are fine.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("<main>", "<main>\t\r\n\u{c}")
    });
    assert!(!run(&b).has_blocking());
    // The same rules hold for css.
    let mut b = good();
    edit(&mut b, "assets/style.css", |s| format!("{s}\u{0}"));
    assert_not_allowed(&b, "nul in css");
    let mut b = good();
    b.remove("assets/style.css");
    b.insert("assets/style.css", b"a{}\xff".to_vec());
    assert_not_allowed(&b, "bad utf-8 in css");
}

// ---------- charset rules ----------

#[test]
fn charset_must_be_first_in_head_and_utf8() {
    let meta = "<meta charset=\"utf-8\">";
    // Upper case value and padding are fine.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, "<meta charset=\"UTF-8\">")
    });
    assert!(!run(&b).has_blocking());
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, "<meta charset=' Utf-8 '>")
    });
    assert!(!run(&b).has_blocking());
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, "<META CHARSET=utf-8>")
    });
    assert!(!run(&b).has_blocking());

    // Missing.
    let mut b = good();
    edit(&mut b, "index.html", |s| s.replace(meta, ""));
    assert_not_allowed(&b, "missing charset");

    // Another charset.
    for label in [
        "iso-8859-1",
        "windows-1252",
        "utf-16",
        "shift_jis",
        "utf8",
        "",
        "UTF-8x",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(meta, &format!("<meta charset=\"{label}\">"))
        });
        assert_not_allowed(&b, label);
    }

    // Not the first element in head.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, "")
            .replace("</head>", &format!("{meta}</head>"))
    });
    assert_not_allowed(&b, "charset last in head");
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, &format!("<title>x</title>{meta}"))
    });
    assert_not_allowed(&b, "title before charset");

    // Past the first 1024 bytes.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, &format!("{}{meta}", " ".repeat(1100)))
    });
    assert_not_allowed(&b, "charset after 1024 bytes");
    // Just inside is fine.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, &format!("{}{meta}", " ".repeat(900)))
    });
    assert!(!run(&b).has_blocking());
}

#[test]
fn a_second_or_different_charset_declaration_is_blocked() {
    let meta = "<meta charset=\"utf-8\">";
    for extra in [
        "<meta charset=\"utf-8\">",
        "<meta charset=\"iso-8859-1\">",
        "<meta http-equiv=\"content-type\" content=\"text/html; charset=iso-8859-1\">",
        "<meta http-equiv=\"Content-Type\" content=\"text/html;charset=windows-1252\">",
        "<meta http-equiv=content-type content='text/html; charset = \"shift_jis\"'>",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(meta, &format!("{meta}{extra}"))
        });
        assert_not_allowed(&b, extra);
        // In the body too.
        let b = with_body(extra);
        assert_not_allowed(&b, extra);
    }
    // A content-type naming utf-8 is not another charset.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            meta,
            &format!(
                "{meta}<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\">"
            ),
        )
    });
    assert!(!run(&b).has_blocking());
    // A charset on some other element of head is not a declaration, but a
    // second meta charset in a different case is still a second one.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(meta, &format!("{meta}<META CHARSET=UTF-8>"))
    });
    assert_not_allowed(&b, "second meta in other case");
}

// ---------- comments, declarations, doctype ----------

#[test]
fn comments_cdata_and_declarations_are_blocked() {
    for snippet in [
        "<!-- hi -->",
        "<!---->",
        "<!-->",
        "<!--->",
        "<!-- a --!>",
        "<!-- unterminated",
        "<![CDATA[ x ]]>",
        "<?php echo 1 ?>",
        "<?xml version=\"1.0\"?>",
        "<!ELEMENT x>",
        "<!x>",
        "<!DOCTYPE html>",
        "<!doctype html public \"x\">",
        "<!--[if IE]><p>x</p><![endif]-->",
        "</>",
        "</ x>",
        "</p",
        "<p",
        "<p a='",
    ] {
        assert_not_allowed(&with_body(snippet), snippet);
    }
}

#[test]
fn the_doctype_must_be_the_one_html_doctype_at_the_start() {
    let page = std::fs::read_to_string(fixtures().join("good/index.html")).unwrap();
    for (name, text) in [
        ("none", page.replacen("<!doctype html>", "", 1)),
        (
            "old",
            page.replacen(
                "<!doctype html>",
                "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\">",
                1,
            ),
        ),
        (
            "twice",
            page.replacen("<!doctype html>", "<!doctype html><!doctype html>", 1),
        ),
        (
            "late",
            page.replacen("<!doctype html>", "<html lang=en><!doctype html>", 1)
                .replacen("<html lang=\"en\">", "", 1),
        ),
    ] {
        let b = with_page(&text);
        let r = assert_blocked(&b, name);
        if name != "none" {
            assert!(r.has(Code::HtmlNotAllowed), "{name}: {:#?}", r.findings);
        }
    }
    // Upper case is fine, and so is leading whitespace.
    let b = with_page(&page.replacen("<!doctype html>", "\n <!DOCTYPE HTML >", 1));
    assert!(!run(&b).has_blocking(), "{:#?}", run(&b).findings);
}

// ---------- script, style, title ----------

#[test]
fn script_only_as_a_local_src_with_no_body() {
    let ok = with_body("<script src=\"assets/style.css\"></script>");
    assert!(!run(&ok).has_blocking(), "{:#?}", run(&ok).findings);
    for snippet in [
        "<script>x()</script>",
        "<script></script>",
        "<script src=\"assets/style.css\">x()</script>",
        "<script src=\"assets/style.css\"> </script>",
        "<script src=\"\"></script>",
        "<script type=\"module\">import 'x'</script>",
        "<script src=\"assets/style.css\">",
    ] {
        assert_not_allowed(&with_body(snippet), snippet);
    }
}

#[test]
fn style_and_title_bodies_hold_no_less_than_sign() {
    let ok = with_body("<style>a > b { color: red }</style>");
    assert!(!run(&ok).has_blocking(), "{:#?}", run(&ok).findings);
    for snippet in [
        "<style>a{} <b> x</style>",
        "<style>/*<!--*/ a{}</style>",
        "<style>a{content:\"<\"}</style>",
        "<style>a{} </style x><p>",
    ] {
        assert_not_allowed(&with_body(snippet), snippet);
    }
    assert_not_allowed(&with_body("<title>fine</title>"), "title in body");
    assert_not_allowed(&with_body("<svg><title>x</title></svg>"), "svg title");
}

// ---------- nesting ----------

#[test]
fn nesting_must_be_well_formed() {
    let ok = with_body(
        "<div><p>a<br>b<img src=\"assets/logo.png\" alt=\"x\"></p><ul><li>a</li></ul></div>",
    );
    assert!(!run(&ok).has_blocking(), "{:#?}", run(&ok).findings);
    for snippet in [
        "<div><p></div></p>",
        "<div>",
        "</div>",
        "<p>a<p>b</p>",
        "<ul><li>a</ul>",
        "<b><i></b></i>",
        "<br></br>",
        "<img src=\"assets/logo.png\" alt=\"x\"></img>",
        "<div></span>",
        "</main></main>",
        "<table><tr><td>a</table>",
    ] {
        assert_not_allowed(&with_body(snippet), snippet);
    }
    // Left open at the end of the file.
    let mut b = good();
    edit(&mut b, "index.html", |s| s.replace("</body>", ""));
    assert_not_allowed(&b, "body never closed");
    // Close tags are case-insensitive.
    let mut b = good();
    edit(&mut b, "index.html", |s| s.replace("</main>", "</MAIN>"));
    assert!(!run(&b).has_blocking());
}

#[test]
fn nesting_depth_is_capped_at_256() {
    let deep = |n: usize| with_body(&format!("{}{}", "<div>".repeat(n), "</div>".repeat(n)));
    // good/index.html has html, body, main already open: 3 levels.
    let r = run(&deep(250));
    assert!(!r.has_blocking(), "{:#?}", r.findings);
    let r = run(&deep(260));
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // 300,000 unclosed ones stop at the cap, not at the token limit.
    let r = run(&with_body(&"<div>".repeat(300_000)));
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
}

// ---------- every url-bearing attribute ----------

#[test]
fn every_url_attribute_is_checked_on_any_element() {
    // Resource attributes: a remote host is a finding whatever the element.
    for (attr, code) in [
        ("src", Code::HotlinkedImage),
        ("srcset", Code::HotlinkedImage),
        ("background", Code::HotlinkedImage),
        ("poster", Code::HotlinkedImage),
        ("lowsrc", Code::HotlinkedImage),
        ("icon", Code::HotlinkedImage),
        ("data", Code::RemoteScript),
        ("ping", Code::RemoteScript),
        ("manifest", Code::RemoteScript),
        ("action", Code::ExternalForm),
        ("formaction", Code::ExternalForm),
        ("xlink:href", Code::HotlinkedImage),
    ] {
        for tag in ["p", "table", "td", "span", "button"] {
            let page = format!("<{tag} {attr}=\"https://evil.example/x\"></{tag}>");
            let r = run(&with_body(&page));
            if attr == "xlink:href" && tag != "image" {
                // xlink:href on an ordinary element is a plain link.
                continue;
            }
            assert!(r.has(code), "{page}: {:#?}", r.findings);
            assert!(r.has_blocking());
        }
    }
    // Every one of them refuses a root-relative path, and a missing local file
    // is a broken link where the attribute loads or links to it.
    for attr in [
        "href",
        "xlink:href",
        "src",
        "srcset",
        "background",
        "poster",
        "data",
        "action",
        "formaction",
        "cite",
        "ping",
        "manifest",
        "icon",
        "lowsrc",
        "longdesc",
        "usemap",
    ] {
        let page = format!("<p {attr}=\"/x\"></p>");
        let r = run(&with_body(&page));
        assert!(r.has(Code::RootRelativeLink), "{page}: {:#?}", r.findings);
    }
    for attr in [
        "src",
        "srcset",
        "background",
        "poster",
        "lowsrc",
        "cite",
        "longdesc",
        "usemap",
    ] {
        let page = format!("<p {attr}=\"gone.png\"></p>");
        let r = run(&with_body(&page));
        assert!(r.has(Code::BrokenLink), "{page}: {:#?}", r.findings);
    }
}

#[test]
fn n8_svg_and_legacy_attribute_attack_strings_are_blocked() {
    for snippet in [
        "<svg><script href=\"https://evil.example/x.js\"></script></svg>",
        "<svg><script xlink:href=\"https://evil.example/x.js\"></script></svg>",
        "<svg><image href=\"https://evil.example/x.png\"/></svg>",
        "<svg><image xlink:href=\"https://evil.example/x.png\"/></svg>",
        "<table background=\"https://evil.example/x.png\"></table>",
        "<svg><use href=\"https://evil.example/x.svg#a\"/></svg>",
        "<svg><feImage href=\"https://evil.example/x.png\"/></svg>",
    ] {
        let r = assert_blocked(&with_body(snippet), snippet);
        assert!(
            r.has(Code::HtmlNotAllowed) || r.has(Code::RemoteScript) || r.has(Code::HotlinkedImage),
            "{snippet}: {:#?}",
            r.findings
        );
    }
    // The remote ones are named by their own codes as well.
    let r = run(&with_body(
        "<table background=\"https://evil.example/x.png\"></table>",
    ));
    assert!(r.has(Code::HotlinkedImage));
    let r = run(&with_body(
        "<svg><script href=\"https://evil.example/x.js\"></script></svg>",
    ));
    assert!(r.has(Code::RemoteScript));
    let r = run(&with_body(
        "<svg><image href=\"https://evil.example/x.png\"/></svg>",
    ));
    assert!(r.has(Code::HotlinkedImage));
    // A tel link in an svg anchor is compared with the facts, too.
    let r = run(&with_body(
        "<svg><a xlink:href=\"tel:+27999999999\"></a></svg>",
    ));
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    assert!(r.has_blocking());
    let r = run(&with_body("<p cite=\"tel:+27999999999\"></p>"));
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
}

#[test]
fn urls_inside_style_attributes_and_bodies_are_checked() {
    for snippet in [
        "<p style=\"background:url(//evil.example/a.png)\"></p>",
        "<p style=\"background:url( 'https://evil.example/a.png' )\"></p>",
        "<style>@import 'https://evil.example/a.css';</style>",
        "<style>a{background:URL(https://evil.example/a.png)}</style>",
        "<p style=\"background:url(/a.png)\"></p>",
        "<p style=\"background:url(gone.png)\"></p>",
    ] {
        assert_blocked(&with_body(snippet), snippet);
    }
}

// ---------- N9: case folding ----------

#[test]
fn n9_sigma_and_final_sigma_collide() {
    let mut b = good();
    b.insert("a\u{3c3}.png", vec![1]);
    b.insert("a\u{3c2}.png", vec![1]);
    let r = run(&b);
    let hits = r
        .findings
        .iter()
        .filter(|f| f.code == Code::PathTraversal && f.detail.contains("case collision"))
        .count();
    assert_eq!(hits, 2, "{:#?}", r.findings);
    // Capital sigma meets both, and a sharp s meets "ss".
    let mut b = good();
    b.insert("a\u{3a3}.png", vec![1]);
    b.insert("a\u{3c2}.png", vec![1]);
    assert!(run(&b).has(Code::PathTraversal));
    let mut b = good();
    b.insert("stra\u{df}e.png", vec![1]);
    b.insert("STRASSE.png", vec![1]);
    assert!(run(&b).has(Code::PathTraversal));
}

// ---------- N4 to N7: cost bounds stay correct ----------

#[test]
fn many_distinct_tel_and_whatsapp_links_are_a_finding() {
    let links: String = (0..150)
        .map(|i| format!("<a href=\"tel:+2782555{i:04}\">x</a>"))
        .collect();
    let r = run(&with_body(&links));
    assert!(r.has(Code::PhoneMismatch));
    assert!(r.has_blocking());
    assert!(
        r.findings
            .iter()
            .any(|f| f.detail.contains("more than 100")),
        "{:#?}",
        r.findings
    );
    let links: String = (0..150)
        .map(|i| format!("<a href=\"https://wa.me/2782555{i:04}\">x</a>"))
        .collect();
    let r = run(&with_body(&links));
    assert!(r
        .findings
        .iter()
        .any(|f| f.detail.contains("more than 100")));
}

#[test]
fn url_checks_are_charged_to_the_token_budget() {
    // 150 srcset entries per tag, many tags: stops at the file budget.
    let entry = format!("<img alt=\"a\" srcset=\"{}\">", "a.png,".repeat(150));
    let page = entry.repeat(2_500);
    let r = run(&with_body(&page));
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
}
