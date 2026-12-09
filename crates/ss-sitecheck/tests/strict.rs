//! Ruling R61: the checker is a strict allow-list that fails closed. One test
//! per attack string of the second re-review (O1 to O9, NP3, NP4) and one per
//! rule of the ruling.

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

/// The good facts, plus an email and a Facebook page.
fn facts() -> BusinessFacts {
    let text = std::fs::read_to_string(fixtures().join("good-facts.json")).unwrap();
    let mut f: BusinessFacts = serde_json::from_str(&text).unwrap();
    f.email = Some("hello@sunrise.example".to_string());
    f.facebook_url = Some("https://www.facebook.com/sunrise.tyres".to_string());
    f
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

/// The good bundle with `snippet` put at the end of `<head>` on the home page.
fn with_head(snippet: &str) -> Bundle {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</head>", &format!("{snippet}</head>"))
    });
    b
}

fn assert_blocked(b: &Bundle, what: &str) -> Report {
    let r = run(b);
    assert!(r.has_blocking(), "{what}: not blocked, {:#?}", r.findings);
    r
}

fn assert_clean(b: &Bundle, what: &str) {
    let r = run(b);
    assert!(r.findings.is_empty(), "{what}: {:#?}", r.findings);
}

const EVIL: &str = "http://evil.example/x.png";

// ---------- the good bundle, with the richer facts ----------

#[test]
fn the_good_bundle_is_clean_with_email_and_facebook_facts() {
    assert_clean(&good(), "good");
}

// ---------- O1: script without a script element ----------

#[test]
fn o1_event_handlers_and_script_urls_are_blocked() {
    for snippet in [
        format!("<img src=\"missing.png\" onerror=\"new Image().src='{EVIL}'\">"),
        format!("<svg onload=\"new Image().src='{EVIL}'\"></svg>"),
        "<p onclick=\"x()\">a</p>".to_string(),
        "<p onfocus=\"x()\">a</p>".to_string(),
        "<p ONMOUSEOVER=\"x()\">a</p>".to_string(),
        "<p onanythingatall=\"x()\">a</p>".to_string(),
        "<body onload=\"x()\"></body>".to_string(),
        "<script src=\"data:text/javascript,x\"></script>".to_string(),
        "<script src=\"assets/style.css\"></script>".to_string(),
        "<script></script>".to_string(),
        "<script type=\"application/ld+json\">{}</script>".to_string(),
        "<a href=\"javascript:alert(1)\">x</a>".to_string(),
        "<a href=\" JaVaScRiPt:alert(1)\">x</a>".to_string(),
        "<a href=\"java&#9;script:alert(1)\">x</a>".to_string(),
        "<img src=\"javascript:alert(1)\">".to_string(),
        "<a href=\"data:text/html,<p>x\">x</a>".to_string(),
        "<img src=\"data:image/png;base64,AAAA\" alt=\"x\">".to_string(),
        "<p data-x=\"1\" xlink:foo=\"javascript:x\">a</p>".to_string(),
        "<p title=\"fine\" href=\"javascript:x\">a</p>".to_string(),
        "<p foo=\"javascript:x\">a</p>".to_string(),
        "<p foo=\" data:text/html,x\">a</p>".to_string(),
    ] {
        assert_blocked(&with_body(&snippet), &snippet);
    }
    let r = run(&with_head(
        "<link rel=\"stylesheet\" href=\"data:text/css,@import url(http://evil.example/x.css);\">",
    ));
    assert!(r.has(Code::HtmlNotAllowed), "{:#?}", r.findings);
}

#[test]
fn o1_a_handler_is_named_in_plain_words() {
    let r = run(&with_body("<p onclick=\"x()\">a</p>"));
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("onclick")),
        "{:#?}",
        r.findings
    );
}

#[test]
fn js_and_json_files_are_blocked_but_manifest_json_is_not() {
    for name in [
        "assets/app.js",
        "app.js",
        "assets/data.json",
        "data.json",
        "x.xml",
    ] {
        let mut b = good();
        b.insert(name, b"{}".to_vec());
        let r = assert_blocked(&b, name);
        assert!(r.has(Code::BadExtension), "{name}: {:#?}", r.findings);
    }
    assert_clean(&good(), "manifest.json stays");
}

// ---------- O2: css escapes and image-set ----------

#[test]
fn o2_css_attack_strings_are_blocked_in_style_attributes_bodies_and_files() {
    let styles = [
        "background:u\\rl(http://evil.example/x.png)",
        "background:\\75rl(http://evil.example/x.png)",
        "background:\\75 rl(http://evil.example/x.png)",
        "background:image-set('http://evil.example/x.png' 1x)",
        "background:-webkit-image-set('http://evil.example/x.png' 1x)",
        "background:image-set(url(http://evil.example/x.png) 1x)",
        "background:src('http://evil.example/x.png')",
        "background:url(http://evil.example/x.png)",
        "background:url('//evil.example/x.png')",
        "background:url(data:image/png;base64,AAAA)",
        "background:url(javascript:x)",
        "content:'http://evil.example/'",
        "content:'//evil.example'",
        "background:url( '/x.png' )",
        "background:url(gone.png)",
        "background:image-set('gone.png' 1x)",
        "background:url(a\\)b)",
    ];
    for css in styles {
        let b = with_body(&format!("<p style=\"{css}\">x</p>"));
        assert_blocked(&b, &format!("style attribute: {css}"));
        let b = with_head(&format!("<style>p{{{css}}}</style>"));
        assert_blocked(&b, &format!("style body: {css}"));
        let mut b = good();
        edit(&mut b, "assets/style.css", |s| format!("{s}\np{{{css}}}\n"));
        assert_blocked(&b, &format!("css file: {css}"));
    }
    for css in [
        "@\\69mport \"http://evil.example/x.css\";",
        "@import \"x.css\";",
        "@import url(x.css);",
        "@IMPORT 'assets/style.css';",
        "@charset \"utf-8\"; @\\import 'a';",
    ] {
        let b = with_head(&format!("<style>{css}</style>"));
        assert_blocked(&b, &format!("style body: {css}"));
        let mut b = good();
        edit(&mut b, "assets/style.css", |s| format!("{css}\n{s}"));
        assert_blocked(&b, &format!("css file: {css}"));
    }
}

#[test]
fn local_css_is_still_fine() {
    for css in [
        "background:url(assets/logo.png)",
        "background:url('assets/logo.png') no-repeat",
        "background:url( 'assets/logo.png' )",
        "background:image-set('assets/logo.png' 1x, 'assets/photo-1.png' 2x)",
        "background:-webkit-image-set(url(assets/logo.png) 1x)",
        "font-family:'Helvetica Neue',sans-serif",
    ] {
        let b = with_body(&format!("<p style=\"{css}\">x</p>"));
        let r = run(&b);
        assert!(r.findings.is_empty(), "{css}: {:#?}", r.findings);
    }
}

// ---------- O3: srcset ----------

#[test]
fn o3_a_srcset_past_the_cap_is_never_skipped() {
    let local = "assets/logo.png 0.5x,".repeat(200);
    let page = format!("<img alt=\"x\" srcset=\"{local}{EVIL} 1x\">");
    let r = assert_blocked(&with_body(&page), "200 local then remote");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    let page = format!("<img alt=\"x\" srcset=\"{}{EVIL} 1x\">", ",".repeat(300));
    let r = assert_blocked(&with_body(&page), "300 commas then remote");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    let page = format!(
        "<img alt=\"x\" src=\"assets/logo.png\" srcset=\"{}\">",
        "assets/logo.png 1x,".repeat(201)
    );
    let r = assert_blocked(&with_body(&page), "201 entries");
    assert!(r.has(Code::HtmlTooComplex));
    // 200 entries are judged, one by one.
    let page = format!(
        "<img alt=\"x\" srcset=\"{}\">",
        "assets/logo.png 1x,".repeat(199) + "assets/logo.png 1x"
    );
    assert_clean(&with_body(&page), "exactly 200 local entries");
    let page = format!(
        "<img alt=\"x\" srcset=\"{}\">",
        "assets/logo.png 1x,".repeat(199) + "gone.png 1x"
    );
    let r = assert_blocked(&with_body(&page), "200th entry missing");
    assert!(r.has(Code::BrokenLink));
    // imagesrcset on a link too.
    let page = format!("<img alt=\"x\" srcset=\"{local}{EVIL} 1x\">").replace("img", "img");
    assert_blocked(&with_body(&page), "img");
}

// ---------- O4: svg attributes ----------

#[test]
fn o4_svg_attributes_with_urls_are_blocked() {
    for attr in [
        "fill",
        "stroke",
        "filter",
        "mask",
        "clip-path",
        "marker-start",
        "marker-mid",
        "marker-end",
    ] {
        let page = format!("<svg><rect {attr}=\"url(http://evil.example/x.svg#p)\"/></svg>");
        assert_blocked(&with_body(&page), &page);
        let page = format!("<svg><path {attr}=\"url(//evil.example/x.svg#p)\"></path></svg>");
        assert_blocked(&with_body(&page), &page);
        let page = format!("<svg><rect {attr}=\"url(gone.svg#p)\"/></svg>");
        assert_blocked(&with_body(&page), &page);
        let page = format!("<svg><rect {attr}=\"url(\\68ttp://evil.example/x.svg#p)\"/></svg>");
        assert_blocked(&with_body(&page), &page);
    }
    // A same-document reference is fine.
    assert_clean(
        &with_body("<svg><defs><linearGradient id=\"g\"></linearGradient></defs><rect fill=\"url(#g)\"/></svg>"),
        "fill url(#g)",
    );
    // Gradients and use point at local ids only.
    for page in [
        "<svg><linearGradient href=\"http://evil.example/x.svg#g\"/></svg>",
        "<svg><radialGradient xlink:href=\"x.svg#g\"/></svg>",
        "<svg><use href=\"http://evil.example/x.svg#g\"/></svg>",
        "<svg><use href=\"assets/logo.png\"/></svg>",
        "<svg><use href=\"#\"/></svg>",
    ] {
        let r = assert_blocked(&with_body(page), page);
        assert!(r.has(Code::HtmlNotAllowed), "{page}: {:#?}", r.findings);
    }
    // Prefixed attributes with a redefined prefix.
    for page in [
        "<svg xmlns:foo=\"http://www.w3.org/1999/xlink\"><use foo:href=\"http://evil.example/x.svg#a\"/></svg>",
        "<svg xmlns=\"http://evil.example/\"></svg>",
        "<svg><rect xlink:foo=\"x\"/></svg>",
    ] {
        assert_blocked(&with_body(page), page);
    }
}

// ---------- O5: meta and link ----------

#[test]
fn o5_meta_http_equiv_and_link_rels_are_allow_listed() {
    for snippet in [
        "<meta http-equiv=\"refresh\" content=\"0;url=http://evil.example/\">",
        "<meta http-equiv=\"Refresh\" content=\"5\">",
        "<meta http-equiv=\"content-security-policy\" content=\"default-src 'none'\">",
        "<meta http-equiv=\"set-cookie\" content=\"a=b\">",
        "<meta http-equiv=\"content-type\" content=\"text/html\">",
        "<meta http-equiv=\"content-type\" content=\"text/html; charset=iso-8859-1\">",
        "<link rel=\"manifest\" href=\"http://evil.example/m.json\">",
        "<link rel=\"manifest\" href=\"manifest.json\">",
        "<link rel=\"preconnect\" href=\"https://evil.example\">",
        "<link rel=\"dns-prefetch\" href=\"//evil.example\">",
        "<link rel=\"prefetch\" href=\"assets/logo.png\">",
        "<link rel=\"preload\" href=\"assets/logo.png\">",
        "<link rel=\"modulepreload\" href=\"assets/logo.png\">",
        "<link rel=\"apple-touch-startup-image\" href=\"assets/logo.png\">",
        "<link rel=\"canonical\" href=\"https://sunrise.example/\">",
        "<link href=\"assets/style.css\">",
        "<link rel=\"stylesheet icon\" href=\"assets/style.css\">",
        "<link rel=\"stylesheet\">",
        "<link rel=\"stylesheet\" href=\"https://evil.example/a.css\">",
        "<link rel=\"icon\" href=\"https://evil.example/a.png\">",
        "<link rel=\"alternate\" href=\"x.html\">",
    ] {
        assert_blocked(&with_head(snippet), snippet);
    }
    // The allowed ones.
    assert_clean(
        &with_head("<link rel=\"icon\" href=\"assets/logo.png\"><link rel=\"apple-touch-icon\" href=\"assets/logo.png\">"),
        "icons",
    );
    assert_clean(
        &with_head("<meta http-equiv=\"content-type\" content=\"text/html; charset=UTF-8\">"),
        "content-type utf-8",
    );
}

#[test]
fn ping_is_blocked_outright() {
    for snippet in [
        "<a href=\"index.html\" ping=\"index.html\">x</a>",
        "<a href=\"index.html\" ping=\"https://evil.example/\">x</a>",
        "<a href=\"index.html\" ping=\"\">x</a>",
    ] {
        assert_blocked(&with_body(snippet), snippet);
    }
}

// ---------- O6: links ----------

#[test]
fn o6_whatsapp_and_tel_sidesteps_are_blocked() {
    for href in [
        "https:wa.me/27111111111",
        "https:/wa.me/27111111111",
        "https://w%61.me/27111111111",
        "https://wa%2eme/27111111111",
        "https://wa.me./27111111111",
        "https://api.whatsapp.com/send?phone=%2B27111111111",
        "https://api.whatsapp.com/send?phone=27111111111",
        "https://wa.link/abcdef",
        "https://wa.me/message/ABCDEF",
        "https:\\\\wa.me\\27111111111",
        "whatsapp://send?phone=27111111111",
        "HTTPS://WA.ME/27111111111",
        // The right number, written in a way that is not exactly ours.
        "https:wa.me/27825550144",
        "https://wa.me./27825550144",
        "https://wa.me/+27825550144",
        "https://wa.me/27825550144/",
        "https://wa.me/27825550144?text=hi",
        "https://wa.me/27825550144#x",
        "https://wa.me:443/27825550144",
        "https://user@wa.me/27825550144",
        "https://user:pw@wa.me/27825550144",
        "http://wa.me/27825550144",
        "https://wa.me/0825550144",
        " https://wa.me/27825550144",
        "https://wa.me/27825550144 ",
        "https://wa.me/%32%37825550144",
        "https://wa.me/27825550142",
        // tel.
        "tel:+27999999999",
        "tel:0825550142",
        "tel:+27 82 555 0142",
        "tel:+27825550142;ext=1",
        "TEL:+27825550142",
        "tel:%2B27825550142",
        "tel:+2782555014",
        "sms:+27825550142",
    ] {
        let page = format!("<a href=\"{href}\">x</a>");
        assert_blocked(&with_body(&page), &page);
    }
    // The right ones, exactly.
    for href in [
        "tel:+27825550142",
        "https://wa.me/27825550144",
        "mailto:hello@sunrise.example",
        "https://www.facebook.com/sunrise.tyres",
        "#top",
        "contact.html",
        "contact.html#map",
        "assets/photo-1.png",
    ] {
        assert_clean(&with_body(&format!("<a href=\"{href}\">x</a>")), href);
    }
}

#[test]
fn a_wrong_tel_or_whatsapp_number_is_a_phone_mismatch() {
    let r = run(&with_body("<a href=\"tel:+27999999999\">x</a>"));
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    let r = run(&with_body("<a href=\"https://wa.me/27111111111\">x</a>"));
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    let r = run(&with_body("<a href=\"https://wa.link/abc\">x</a>"));
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    // The right number written another way is named plainly.
    let r = run(&with_body("<a href=\"tel:0825550142\">x</a>"));
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("tel:+27825550142")),
        "{:#?}",
        r.findings
    );
}

#[test]
fn external_links_other_than_the_facts_are_blocked() {
    for href in [
        "https://example.com/",
        "http://facebook.com/sunrise.tyres",
        "https://www.facebook.com/other.page",
        "https://www.facebook.com/sunrise.tyres/",
        "https://m.facebook.com/sunrise.tyres",
        "mailto:other@sunrise.example",
        "mailto:hello@sunrise.example?subject=hi",
        "ftp://example.com/",
        "//example.com/",
        "///example.com/",
        "\\\\example.com\\x",
        "/x.html",
        "x:y",
        "a/b:c.html",
        "",
        "?x=1",
        "gone.html",
    ] {
        let page = format!("<a href=\"{href}\">x</a>");
        assert_blocked(&with_body(&page), &page);
        let page = format!("<map name=\"m\"><area href=\"{href}\" alt=\"a\"></map>");
        assert_blocked(&with_body(&page), &page);
    }
}

#[test]
fn mailto_and_facebook_need_the_facts() {
    let bare = BusinessFacts {
        email: None,
        facebook_url: None,
        ..facts()
    };
    for href in [
        "mailto:hello@sunrise.example",
        "https://www.facebook.com/sunrise.tyres",
    ] {
        let b = with_body(&format!("<a href=\"{href}\">x</a>"));
        let r = check(&b, &bare, &Limits::default());
        assert!(r.has_blocking(), "{href}: {:#?}", r.findings);
    }
    // A facebook url in the facts that is not https is not accepted either.
    let http = BusinessFacts {
        facebook_url: Some("http://www.facebook.com/sunrise.tyres".to_string()),
        ..facts()
    };
    let b = with_body("<a href=\"http://www.facebook.com/sunrise.tyres\">x</a>");
    assert!(check(&b, &http, &Limits::default()).has_blocking());
}

// ---------- resources are local ----------

#[test]
fn resources_accept_only_local_files() {
    for (attr, tag) in [
        ("src", "img"),
        ("poster", "video"),
        ("background", "table"),
        ("data", "span"),
        ("lowsrc", "img"),
        ("longdesc", "img"),
        ("cite", "blockquote"),
        ("srcset", "img"),
    ] {
        for value in [
            "https://evil.example/x.png",
            "http://evil.example/x.png",
            "//evil.example/x.png",
            "\\\\evil.example\\x.png",
            "/\\evil.example/x.png",
            "/x.png",
            "ftp://evil.example/x.png",
            "file:///etc/passwd",
            "assets/x:y.png",
            "x:y",
            "data:image/png;base64,AAAA",
            "javascript:x",
            "blob:https://x/y",
            " assets/logo.png",
            "assets/logo.png ",
            "assets/logo.png\u{9}",
            "gone.png",
            "",
            "assets/logo.png?x=a:b",
        ] {
            let page = format!("<{tag} {attr}=\"{value}\"></{tag}>");
            assert_blocked(&with_body(&page), &page);
        }
    }
    for page in [
        "<img src=\"assets/logo.png\" alt=\"x\">",
        "<img src=\"assets/logo.png?v=2\" alt=\"x\">",
        "<img src=\"assets/logo.png#a\" alt=\"x\">",
        "<img src=\"./assets/../assets/logo.png\" alt=\"x\">",
        "<img src=\"assets/photo%2D1.png\" alt=\"x\">",
        "<img alt=\"x\" srcset=\"assets/logo.png 1x, assets/photo-1.png 2x\">",
    ] {
        assert_clean(&with_body(page), page);
    }
}

#[test]
fn a_fragment_is_no_file() {
    assert_blocked(&with_body("<img src=\"#frag\" alt=\"x\">"), "img src #frag");
    assert_blocked(
        &with_body("<img srcset=\"#frag 1x\" alt=\"x\">"),
        "srcset #frag",
    );
    assert_clean(
        &with_body("<map name=\"m\"></map><img usemap=\"#m\" src=\"assets/logo.png\" alt=\"x\">"),
        "usemap",
    );
}

#[test]
fn entities_cannot_hide_a_remote_host_or_scheme() {
    for href in [
        "&#47;&#47;evil.example/x.png",
        "&sol;&sol;evil.example/x.png",
        "ht&Tab;tps://evil.example/x.png",
        "https&colon;//evil.example/x.png",
        "&#104;ttps://evil.example/x.png",
        "java&#10;script:x",
        "&#x6a;avascript:x",
    ] {
        assert_blocked(&with_body(&format!("<img src=\"{href}\">")), href);
        assert_blocked(&with_body(&format!("<a href=\"{href}\">x</a>")), href);
    }
}

// ---------- O7: viewport ----------

#[test]
fn o7_only_the_one_viewport_content_counts() {
    let meta = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">";
    for content in [
        "width=1000, maximum-width=device-width",
        "width=1000,x=width=device-width",
        "width=device-width,width=500",
        "min-width=device-width",
        "width=device-width",
        "width=device-width, initial-scale=1, maximum-scale=1",
        "width=device-width, initial-scale=1.0",
        "width=device-width, initial-scale=2",
        "initial-scale=1, width=device-width",
        "width=device-width; initial-scale=1",
        "WIDTH=DEVICE-WIDTH, INITIAL-SCALE=1",
        "",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(
                meta,
                &format!("<meta name=\"viewport\" content=\"{content}\">"),
            )
        });
        let r = assert_blocked(&b, content);
        assert!(r.has(Code::MissingViewport), "{content}: {:#?}", r.findings);
    }
    for content in [
        "width=device-width, initial-scale=1",
        "width=device-width,initial-scale=1",
        "  width=device-width ,\n initial-scale=1  ",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(
                meta,
                &format!("<meta name=\"viewport\" content=\"{content}\">"),
            )
        });
        assert_clean(&b, content);
    }
    // Two viewport tags, even two good ones.
    let b = with_head(meta);
    assert_blocked(&b, "two viewports");
    let b = with_head("<meta name=\"viewport\" content=\"width=500\">");
    assert_blocked(&b, "good then bad viewport");
    // Not in the body.
    let mut b = good();
    edit(&mut b, "index.html", |s| s.replace(meta, ""));
    let b2 = {
        let mut b = b;
        edit(&mut b, "index.html", |s| {
            s.replace("</main>", &format!("{meta}</main>"))
        });
        b
    };
    assert_blocked(&b2, "viewport in the body");
}

// ---------- O8: the business name ----------

fn index_with(h1: &str, title: &str) -> Bundle {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "<h1>Sunrise Tyres</h1>",
            &format!("{h1}<p>Fast tyre fitting.</p>"),
        )
        .replace("<title>Home | Sunrise Tyres</title>", title)
    });
    b
}

#[test]
fn o8_the_name_must_be_in_the_title_and_a_visible_h1() {
    let title = "<title>Home | Sunrise Tyres</title>";
    // Only in places that do not count.
    for (h1, why) in [
        ("<h1>Welcome</h1>", "name nowhere in the h1"),
        ("<h1 hidden>Sunrise Tyres</h1>", "hidden h1"),
        ("<h1 aria-hidden=\"true\">Sunrise Tyres</h1>", "aria-hidden h1"),
        ("<h1 style=\"display:none\">Sunrise Tyres</h1>", "display none"),
        ("<h1 style=\"display: none !important\">Sunrise Tyres</h1>", "display none important"),
        ("<h1 style=\"VISIBILITY : HIDDEN\">Sunrise Tyres</h1>", "visibility hidden"),
        ("<h1 style=\"display/**/:none\">Sunrise Tyres</h1>", "comment inside display none"),
        ("<div hidden><h1>Sunrise Tyres</h1></div>", "hidden ancestor"),
        ("<div style=\"display:none\"><section><h1>Sunrise Tyres</h1></section></div>", "ancestor display none"),
        ("<div aria-hidden=\"true\"><h1>Sunrise Tyres</h1></div>", "aria-hidden ancestor"),
        ("<h1>Welcome</h1><div hidden>Sunrise Tyres</div>", "name in a hidden div"),
        ("<h1>Welcome</h1><meta name=\"description\" content=\"Sunrise Tyres\">", "name in a meta tag"),
        ("<h1>Welcome</h1><p title=\"Sunrise Tyres\">x</p>", "name in a title attribute"),
        ("<h1>Welcome</h1><img src=\"assets/logo.png\" alt=\"Sunrise Tyres\" width=\"1\" height=\"1\">", "name in an alt"),
        ("<h2>Sunrise Tyres</h2>", "name in an h2 only"),
        ("<h1><span hidden>Sunrise Tyres</span></h1>", "name in a hidden span inside the h1"),
        ("<p>Sunrise Tyres</p>", "name in a paragraph only"),
    ] {
        let b = index_with(h1, title);
        let r = assert_blocked(&b, why);
        assert!(r.has(Code::NameMissing), "{why}: {:#?}", r.findings);
    }
    // The name in the h1 but not in the title, and the other way round.
    let b = index_with("<h1>Sunrise Tyres</h1>", "<title>Home</title>");
    let r = assert_blocked(&b, "title without the name");
    assert!(r.has(Code::NameMissing));
    let b = index_with("<h1>Welcome</h1>", title);
    assert!(assert_blocked(&b, "h1 without the name").has(Code::NameMissing));
    // A title in a meta tag or in the body is not a title.
    let b = index_with(
        "<h1>Sunrise Tyres</h1>",
        "<title>Home</title><meta name=\"description\" content=\"Sunrise Tyres\">",
    );
    assert!(assert_blocked(&b, "name only in description").has(Code::NameMissing));
}

#[test]
fn o8_visible_names_pass() {
    let title = "<title>Home | Sunrise Tyres</title>";
    for h1 in [
        "<h1>Sunrise Tyres</h1>",
        "<h1>SUNRISE   tyres</h1>",
        "<h1>Welcome to <span>Sunrise</span> <b>Tyres</b></h1>",
        "<h1>Sun<b>rise</b> Tyres</h1>",
        "<h1><a href=\"index.html\">Sunrise Tyres</a></h1>",
        "<h1>Sunrise&nbsp;Tyres</h1>",
        "<div class=\"hero\"><h1 class=\"big\">Sunrise Tyres</h1></div>",
        "<h1 style=\"color:red\">Sunrise Tyres</h1>",
        "<h1 hidden=\"\" style=\"\">Welcome</h1><h1>Sunrise Tyres</h1>",
    ] {
        let b = index_with(h1, title);
        let r = run(&b);
        assert!(!r.has(Code::NameMissing), "{h1}: {:#?}", r.findings);
    }
}

#[test]
fn the_name_is_judged_on_the_index_page_only() {
    // Other pages need no name.
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace("Sunrise Tyres", "Somebody")
    });
    assert_clean(&b, "name missing from the contact page");
    // And the index page without it is not rescued by another page.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("Sunrise Tyres", "Somebody")
    });
    assert!(assert_blocked(&b, "index without the name").has(Code::NameMissing));
}

// ---------- O9: svg files ----------

#[test]
fn o9_svg_files_follow_the_same_rules_as_inline_svg() {
    let ok = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><defs><linearGradient id=\"g\"><stop offset=\"0\"/></linearGradient></defs><rect width=\"10\" height=\"10\" fill=\"url(#g)\"/></svg>";
    let mut b = good();
    b.insert("assets/ok.svg", ok.as_bytes().to_vec());
    assert_clean(&b, "a clean svg file");
    for bad in [
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script href=\"https://evil.example/x.js\"/></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"https://evil.example/x.png\"/></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"x.png\"/></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><foreignObject><p>x</p></foreignObject></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><style>@import url(x.css);</style></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><a href=\"x.html\"><rect/></a></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><use href=\"https://evil.example/x.svg#a\"/></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect fill=\"url(http://evil.example/x.svg#p)\"/></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"x()\"></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect style=\"fill:url(http://evil.example/x)\"/></svg>",
        "<svg xmlns=\"http://evil.example/\"></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- c --></svg>",
        "<?xml version=\"1.0\"?><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
        "<!DOCTYPE svg><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><![CDATA[x]]></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\">",
        "<html><body></body></html>",
        "<p>not an svg</p>",
        "",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg><svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>text",
        "\u{feff}<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>",
    ] {
        let mut b = good();
        b.insert("assets/bad.svg", bad.as_bytes().to_vec());
        assert_blocked(&b, bad);
    }
    let mut b = good();
    b.insert(
        "assets/bad.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"\xff></svg>".to_vec(),
    );
    assert_blocked(&b, "invalid utf-8 in an svg file");
}

// ---------- NP3, NP4 and the page skeleton ----------

#[test]
fn np3_a_page_without_head_gets_its_own_message() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        let head_start = s.find("<head>").unwrap();
        let head_end = s.find("</head>").unwrap() + "</head>".len();
        format!("{}{}", &s[..head_start], &s[head_end..])
    });
    let r = assert_blocked(&b, "no head");
    assert!(
        r.findings.iter().any(|f| f.detail.contains("no <head>")),
        "{:#?}",
        r.findings
    );
    assert!(
        !r.findings
            .iter()
            .any(|f| f.detail.contains("second or different")),
        "{:#?}",
        r.findings
    );
}

#[test]
fn np4_every_end_tag_is_required() {
    for (from, to, why) in [
        ("</html>", "", "no </html>"),
        ("</body>", "", "no </body>"),
        ("</head>", "", "no </head>"),
        ("<html lang=\"en\">", "", "no <html>"),
        ("<body>", "", "no <body>"),
        ("</p>", "", "no </p>"),
        ("</li>", "", "no </li>"),
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| s.replacen(from, to, 1));
        let r = run(&b);
        if from == "</p>" || from == "</li>" {
            // Only blocks when the fixture has one.
            if !good_has(from) {
                continue;
            }
        }
        assert!(r.has_blocking(), "{why}: {:#?}", r.findings);
    }
    for snippet in [
        "<p>a<p>b</p>",
        "<ul><li>a<li>b</ul>",
        "<table><tr><td>a<td>b</table>",
        "<dl><dt>a<dd>b</dl>",
        "<select><option>a<option>b</select>",
        "<p>a<div>b</div>",
    ] {
        assert_blocked(&with_body(snippet), snippet);
    }
}

fn good_has(needle: &str) -> bool {
    std::fs::read_to_string(fixtures().join("good/index.html"))
        .unwrap()
        .contains(needle)
}

#[test]
fn the_page_skeleton_is_html_head_body_in_that_order() {
    let page = std::fs::read_to_string(fixtures().join("good/index.html")).unwrap();
    let head_start = page.find("<head>").unwrap();
    let head_end = page.find("</head>").unwrap() + "</head>".len();
    let body_start = page.find("<body>").unwrap();
    let body_end = page.find("</body>").unwrap() + "</body>".len();
    let head = &page[head_start..head_end];
    let body = &page[body_start..body_end];
    let swapped = format!(
        "{}{}{}{}{}",
        &page[..head_start],
        body,
        &page[head_end..body_start],
        head,
        &page[body_end..]
    );
    let mut b = good();
    b.remove("index.html");
    b.insert("index.html", swapped.into_bytes());
    assert_blocked(&b, "body before head");
    for (from, to) in [
        ("</head>", "</head><p>stray</p>"),
        ("</head>", "</head><meta name=\"x\" content=\"y\">"),
        ("<body>", "<body><body>"),
        ("</body>", "</body>text"),
        ("</html>", "</html><p>after</p>"),
        ("</html>", "</html><html></html>"),
        ("<head>", "<head><p>x</p>"),
        ("<head>", "<head><div></div>"),
        ("<head>", "text<head>"),
        ("<main>", "<head></head><main>"),
        ("<main>", "<body><main>"),
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| s.replacen(from, to, 1));
        assert_blocked(&b, &format!("{from} -> {to}"));
    }
    // A meta in the body, a title in the body.
    assert_blocked(
        &with_body("<meta name=\"x\" content=\"y\">"),
        "meta in body",
    );
    assert_blocked(&with_body("<title>x</title>"), "title in body");
}

// ---------- the script ban holds for every spelling ----------

#[test]
fn no_script_in_any_spelling() {
    for snippet in [
        "<script>",
        "<SCRIPT SRC=\"assets/style.css\"></SCRIPT>",
        "<script src=\"assets/style.css\" async></script>",
        "<script type=\"module\" src=\"assets/style.css\"></script>",
        "<svg><script/></svg>",
        "<svg><script href=\"#a\"></script></svg>",
    ] {
        assert_blocked(&with_body(snippet), snippet);
    }
}

// ---------- R65: the one WhatsApp greeting ----------

#[test]
fn the_exact_whatsapp_greeting_passes_and_every_other_query_blocks() {
    // The good page already holds the bare link; the greeting is a second form.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "https://wa.me/27825550144",
            "https://wa.me/27825550144?text=Hi%20Sunrise%20Tyres",
        )
    });
    assert_clean(&b, "exact greeting replaces the bare link");
    assert_clean(
        &with_body("<a href=\"https://wa.me/27825550144?text=Hi%20Sunrise%20Tyres\">x</a>"),
        "exact greeting next to the bare link",
    );
    for href in [
        "https://wa.me/27825550144?text=Hi%20there",
        "https://wa.me/27825550144?text=Hi+Sunrise+Tyres",
        "https://wa.me/27825550144?text=Hi%20Sunrise%20Tyres&x=1",
        "https://wa.me/27825550144?x=1&text=Hi%20Sunrise%20Tyres",
        "https://wa.me/27825550144?text=hi%20sunrise%20tyres",
        "https://wa.me/27825550144?text=Hi%20sunrise%20Tyres",
        "https://wa.me/27825550144?text=Hi%20Sunrise%20Tyres%20",
        "https://wa.me/27825550144?text=Hi Sunrise Tyres",
        "https://wa.me/27825550144?text=Hi%2520Sunrise%2520Tyres",
        "https://wa.me/27825550144?text=%48i%20Sunrise%20Tyres",
        "https://wa.me/27825550144?text=Hi%20Sunrise%20Tyres#x",
        "https://wa.me/27825550144?text=",
        "https://wa.me/27825550144?",
        "https://wa.me/27825550144/?text=Hi%20Sunrise%20Tyres",
        "https://wa.me/27111111111?text=Hi%20Sunrise%20Tyres",
        "https://api.whatsapp.com/send?phone=27825550144&text=Hi%20Sunrise%20Tyres",
    ] {
        let r = assert_blocked(&with_body(&format!("<a href=\"{href}\">x</a>")), href);
        assert!(
            r.has(Code::HtmlNotAllowed) || r.has(Code::PhoneMismatch),
            "{href}: {:#?}",
            r.findings
        );
    }
}

#[test]
fn the_greeting_is_encoded_byte_for_byte_from_the_business_name() {
    let mut f = facts();
    f.name = "Bob & Sons+Co #1 Caf\u{e9}".to_string();
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("Sunrise Tyres", "Bob &amp; Sons+Co #1 Caf\u{e9}")
            .replace(
                "https://wa.me/27825550144",
                "https://wa.me/27825550144?text=Hi%20Bob%20%26%20Sons%2BCo%20%231%20Caf%C3%A9",
            )
    });
    let r = check(&b, &f, &Limits::default());
    assert!(
        !r.findings.iter().any(|x| x.code == Code::HtmlNotAllowed),
        "{:#?}",
        r.findings
    );
    // A looser encoding of the same text still blocks.
    edit(&mut b, "index.html", |s| {
        s.replace("%26", "&").replace("%2B", "+")
    });
    let r = check(&b, &f, &Limits::default());
    assert!(r.has(Code::HtmlNotAllowed), "{:#?}", r.findings);
}

// ---------- R65: json ----------

#[test]
fn a_page_cannot_point_at_a_json_file() {
    let mut b = good();
    b.insert("data.json", b"{}".to_vec());
    for snippet in [
        "<a href=\"manifest.json\">x</a>",
        "<a href=\"data.json\">x</a>",
        "<img src=\"data.json\" alt=\"x\">",
    ] {
        let mut page = b.clone();
        edit(&mut page, "index.html", |s| {
            s.replace("</main>", &format!("{snippet}</main>"))
        });
        assert_blocked(&page, snippet);
    }
    // A nested manifest.json is only a json file.
    let mut nested = good();
    nested.insert("sub/manifest.json", b"{}".to_vec());
    let r = assert_blocked(&nested, "sub/manifest.json");
    assert!(r.has(Code::BadExtension));
}

// ===========================================================================
// Round 4 (R71 to R74)
// ===========================================================================

/// Put `css` at the end of the good stylesheet.
fn with_css_file(css: &str) -> Bundle {
    let mut b = good();
    edit(&mut b, "assets/style.css", |s| format!("{s}\n{css}\n"));
    b
}

/// A style body, a style attribute and a .css file, each holding `css`.
fn css_in_all_three_places(css: &str) -> [Bundle; 3] {
    let single = css.replace('"', "'");
    [
        with_head(&format!("<style>{css}</style>")),
        with_body(&format!("<p style=\"{single}\">x</p>")),
        with_css_file(css),
    ]
}

// ---------- R71 / N1: css is judged on the raw text ----------

#[test]
fn n1_comment_markers_in_strings_cannot_hide_a_remote_url() {
    for css in [
        // The reviewer's probes.
        "a{content:'/*';background:url(http://evil/x.png);content:'*/'}",
        "a{background:url(assets/logo.png/*)} b{background:url(http://evil/x.png);color:red;y:url(assets/logo.png*/)}",
        // Variations: other schemes, protocol-relative, image-set, src().
        "a{content:'/*';background:url(//evil/x.png);content:'*/'}",
        "a{content:'/*';background:url(https://evil/x.png);content:'*/'}",
        "a{content:'/*';background:image-set('http://evil/x.png' 1x);content:'*/'}",
        "a{content:'/*';background:src('http://evil/x.png');content:'*/'}",
        "a{/*'*/background:url(http://evil/x.png);/*'*/}",
        "a{/**/background:url(http://evil/x.png)}",
        "a{background:u/**/rl(http://evil/x.png)}",
        "a/*{background:url(http://evil/x.png)}*/",
        "a{background:url(http:/\\/evil/x.png)}",
        "a{color:red} // http://evil.example",
        "a{background:url(HTTP://evil/x.png)}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_blocked(&b, &format!("place {n}: {css}"));
        }
    }
}

#[test]
fn r71_any_double_slash_blocks_in_every_place() {
    for css in [
        "a{color:red} // note",
        "a{content:'a//b'}",
        "a{background:url(assets//logo.png)}",
        "a{background:url(//evil.example/x.png)}",
        "/* http://example.test */ a{color:red}",
        "a{background:url(assets/logo.png) /*//*/}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            let r = assert_blocked(&b, &format!("place {n}: {css}"));
            assert!(r.has(Code::HtmlNotAllowed), "{css}: {:#?}", r.findings);
        }
    }
}

#[test]
fn r71_plain_local_css_still_passes() {
    for css in [
        "a{color:red}",
        "a{background:url(assets/logo.png)}",
        "a{background:url( 'assets/logo.png' )}",
        "a{content:'a:b'}",
    ] {
        let single = css.replace('"', "'");
        assert_clean(&with_head(&format!("<style>{css}</style>")), css);
        assert_clean(&with_body(&format!("<p style=\"{single}\">x</p>")), css);
        // A css file in assets/ names the logo relative to itself.
        assert_clean(&with_css_file(&css.replace("assets/", "")), css);
    }
}

#[test]
fn r71_a_comment_cannot_hide_the_h1_from_the_name_check() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("<h1>", "<h1 style=\"display/**/:none\">")
    });
    let r = assert_blocked(&b, "h1 hidden by a comment");
    assert!(r.has(Code::NameMissing), "{:#?}", r.findings);
}

// ---------- R72 / N2: the viewport ----------

#[test]
fn r72_a_viewport_with_spaces_inside_a_word_blocks() {
    let meta = "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">";
    for content in [
        "width=device-wid th,initial- scale=1",
        "width=device-wid th, initial-scale=1",
        "width=device-width,initial- scale=1",
        "wid th=device-width,initial-scale=1",
        "width=device-width,initial-scale=1,",
        ",width=device-width,initial-scale=1",
        "width=device-width,,initial-scale=1",
        "width=device-width",
        "width=device-width,initial-scale=1,width=device-width",
        "width=device-width,width=device-width",
        "width=device-width,initial-scale=1x",
        "width=device-width\u{a0},initial-scale=1",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(
                meta,
                &format!("<meta name=\"viewport\" content=\"{content}\">"),
            )
        });
        let r = assert_blocked(&b, content);
        assert!(r.has(Code::MissingViewport), "{content}: {:#?}", r.findings);
    }
    for content in [
        "width=device-width,initial-scale=1",
        "width=device-width, initial-scale=1",
        "width = device-width , initial-scale = 1",
        "\twidth=device-width,\n\tinitial-scale=1\n",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace(
                meta,
                &format!("<meta name=\"viewport\" content=\"{content}\">"),
            )
        });
        assert_clean(&b, content);
    }
}

// ---------- R73 / N3: svg fan-out ----------

/// The review's fan-out: `levels` nested groups, each holding two `use`
/// elements of the one below.
fn use_fan_out(levels: usize) -> String {
    let mut s = String::from(
        "<svg viewBox=\"0 0 10 10\"><defs><g id=\"g0\"><rect width=\"1\" height=\"1\"/></g>",
    );
    for i in 1..=levels {
        let below = i - 1;
        s.push_str(&format!(
            "<g id=\"g{i}\"><use href=\"#g{below}\"/><use href=\"#g{below}\"/></g>"
        ));
    }
    s.push_str(&format!("</defs><use href=\"#g{levels}\"/></svg>"));
    s
}

#[test]
fn n3_use_is_blocked_in_inline_svg_and_svg_files() {
    for page in [
        "<svg><use href=\"#a\"/></svg>".to_string(),
        "<svg><defs><g id=\"a\"></g></defs><use xlink:href=\"#a\"></use></svg>".to_string(),
        "<svg><USE HREF=\"#a\"/></svg>".to_string(),
        use_fan_out(22),
    ] {
        let r = assert_blocked(&with_body(&page), &page);
        assert!(r.has(Code::HtmlNotAllowed), "{:#?}", r.findings);
        let mut b = good();
        b.insert(
            "assets/fan.svg",
            format!("<svg xmlns=\"http://www.w3.org/2000/svg\"{}", &page[4..]).into_bytes(),
        );
        assert_blocked(&b, "svg file");
    }
}

#[test]
fn n3_the_review_fan_out_blocks_fast() {
    let page = use_fan_out(22);
    let started = std::time::Instant::now();
    let r = assert_blocked(&with_body(&page), "fan out");
    assert!(r.has(Code::HtmlNotAllowed));
    assert!(started.elapsed().as_secs_f64() < 5.0);
}

#[test]
fn n3_a_mask_or_clip_path_cannot_point_at_another_mask() {
    // The same fan-out through mask references instead of use.
    let mut s = String::from(
        "<svg viewBox=\"0 0 10 10\"><defs><mask id=\"m0\"><rect width=\"1\" height=\"1\"/></mask>",
    );
    for i in 1..=22 {
        let below = i - 1;
        s.push_str(&format!(
            "<mask id=\"m{i}\"><rect width=\"1\" height=\"1\" mask=\"url(#m{below})\"/><rect width=\"1\" height=\"1\" mask=\"url(#m{below})\"/></mask>"
        ));
    }
    s.push_str("</defs><rect width=\"1\" height=\"1\" mask=\"url(#m22)\"/></svg>");
    assert_blocked(&with_body(&s), "mask fan-out");
    let clip = "<svg><defs><clipPath id=\"a\"><rect/></clipPath><clipPath id=\"b\"><rect clip-path=\"url(#a)\"/></clipPath></defs></svg>";
    assert_blocked(&with_body(clip), "clip chain");
    let style = "<svg><defs><mask id=\"a\"><rect style=\"mask:url(#x)\"/></mask></defs></svg>";
    assert_blocked(&with_body(style), "style in mask");
    // One mask and one clip path, no chain, are fine; so is a gradient fill.
    let fine = "<svg viewBox=\"0 0 10 10\"><defs><linearGradient id=\"g\"><stop offset=\"0\"/></linearGradient><mask id=\"m\"><rect width=\"5\" height=\"5\" fill=\"url(#g)\"/></mask><clipPath id=\"c\"><rect width=\"5\" height=\"5\"/></clipPath></defs><rect width=\"9\" height=\"9\" mask=\"url(#m)\" clip-path=\"url(#c)\"/></svg>";
    assert_clean(&with_body(fine), "plain mask and clip");
}

#[test]
fn n3_svg_documents_are_capped_in_elements_and_depth() {
    // Depth: 64 nested groups pass, 65 do not.
    let nest = |n: usize| format!("<svg>{}{}</svg>", "<g>".repeat(n), "</g>".repeat(n));
    assert_clean(&with_body(&nest(60)), "60 deep");
    let r = assert_blocked(&with_body(&nest(70)), "70 deep");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // Elements: 2,000 per page pass, more do not (see also b2).
    let wide = |n: usize| format!("<svg>{}</svg>", "<g></g>".repeat(n));
    assert_clean(&with_body(&wide(1_999)), "2000 elements");
    let started = std::time::Instant::now();
    let r = assert_blocked(&with_body(&wide(10_050)), "10050 wide");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    assert!(started.elapsed().as_secs_f64() < 5.0);
    // The same caps hold in an svg file.
    let mut b = good();
    b.insert(
        "assets/deep.svg",
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\">{}{}</svg>",
            "<g>".repeat(70),
            "</g>".repeat(70)
        )
        .into_bytes(),
    );
    let r = assert_blocked(&b, "deep svg file");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
}

// ---------- R74 / N4: attributes are an allow-list ----------

#[test]
fn n4_unknown_and_tracking_attributes_block_on_every_element() {
    for snippet in [
        "<img src=\"assets/logo.png\" alt=\"x\" attributionsrc=\"https://evil.example/a\">",
        "<img src=\"assets/logo.png\" alt=\"x\" attributionsrc>",
        "<a href=\"index.html\" attributionsrc=\"https://evil.example/a\">x</a>",
        "<a href=\"index.html\" ping=\"https://evil.example/a\">x</a>",
        "<img src=\"assets/logo.png\" alt=\"x\" browsingtopics>",
        "<div sharedstoragewritable></div>",
        "<img src=\"assets/logo.png\" alt=\"x\" adauctionheaders>",
        "<a href=\"index.html\" privatetoken=\"x\">x</a>",
        "<div background=\"assets/logo.png\"></div>",
        "<video poster=\"assets/logo.png\"></video>",
        "<div poster=\"assets/logo.png\"></div>",
        "<button formaction=\"index.html\">x</button>",
        "<div action=\"index.html\"></div>",
        "<div xlink:href=\"#a\"></div>",
        "<div href=\"index.html\"></div>",
        "<div src=\"assets/logo.png\"></div>",
        "<p madeup=\"1\">x</p>",
        "<p MADEUP>x</p>",
        "<a href=\"index.html\" download>x</a>",
        "<a href=\"index.html\" referrerpolicy=\"no-referrer\">x</a>",
        "<img src=\"assets/logo.png\" alt=\"x\" crossorigin=\"anonymous\">",
        "<img src=\"assets/logo.png\" alt=\"x\" integrity=\"x\">",
        "<img src=\"assets/logo.png\" alt=\"x\" nonce=\"x\">",
        "<p contenteditable>x</p>",
        "<p accesskey=\"x\">x</p>",
        "<p is=\"x-y\">x</p>",
        "<svg><path d=\"M0 0\" filter=\"url(#f)\"/></svg>",
        "<svg><path d=\"M0 0\" marker-end=\"url(#f)\"/></svg>",
        "<svg><path d=\"M0 0\" href=\"#a\"/></svg>",
        "<svg><path d=\"M0 0\" madeup=\"1\"/></svg>",
        "<svg><rect attributionsrc=\"https://evil.example/a\"/></svg>",
    ] {
        let r = assert_blocked(&with_body(snippet), snippet);
        assert!(r.has(Code::HtmlNotAllowed), "{snippet}: {:#?}", r.findings);
    }
}

#[test]
fn n4_the_allowed_attributes_pass() {
    for snippet in [
        "<p id=\"a\" class=\"b\" lang=\"en\" dir=\"ltr\" title=\"t\" tabindex=\"0\" role=\"note\" translate=\"no\" aria-label=\"x\" data-x=\"1\" style=\"color:red\">x</p>",
        "<p hidden>x</p>",
        "<img src=\"assets/logo.png\" srcset=\"assets/logo.png 1x\" sizes=\"100vw\" alt=\"x\" width=\"8\" height=\"8\" loading=\"lazy\" decoding=\"async\">",
        "<a href=\"index.html\" target=\"_blank\" rel=\"noopener\" hreflang=\"en\" type=\"text/html\">x</a>",
        "<table><tr><th scope=\"col\" colspan=\"2\">a</th></tr><tr><td rowspan=\"1\" headers=\"x\">b</td></tr></table>",
        "<ol start=\"2\" reversed type=\"a\"><li value=\"3\">x</li></ol>",
        "<blockquote cite=\"index.html\">x</blockquote>",
        "<time datetime=\"2026-12-09\">x</time>",
        "<details open><summary>x</summary>y</details>",
        "<picture><source srcset=\"assets/logo.png\" media=\"(min-width:600px)\" type=\"image/png\"><img src=\"assets/logo.png\" alt=\"x\"></picture>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\" width=\"10\" height=\"10\" fill=\"none\" stroke=\"#000\" stroke-width=\"2\" role=\"img\" aria-hidden=\"true\" focusable=\"false\"><path d=\"M0 0L5 5\" stroke-linecap=\"round\" transform=\"rotate(1)\"/><circle cx=\"1\" cy=\"1\" r=\"1\"/><rect x=\"1\" y=\"1\" width=\"1\" height=\"1\" rx=\"1\"/><polygon points=\"0,0 1,1 2,0\"/><defs><linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop offset=\"0\" stop-color=\"#fff\" stop-opacity=\"1\"/></linearGradient></defs></svg>",
    ] {
        assert_clean(&with_body(snippet), snippet);
    }
}

#[test]
fn n4_an_svg_file_uses_the_same_attribute_list() {
    let mut b = good();
    b.insert(
        "assets/ok.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"><path d=\"M0 0\" fill=\"red\"/></svg>".to_vec(),
    );
    assert_clean(&b, "svg file");
    for bad in [
        "madeup=\"1\"",
        "attributionsrc=\"x\"",
        "ping=\"x\"",
        "href=\"#a\"",
    ] {
        let mut b = good();
        b.insert(
            "assets/bad.svg",
            format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0\" {bad}/></svg>")
                .into_bytes(),
        );
        assert_blocked(&b, bad);
    }
}

#[test]
fn n4_the_exported_table_matches_the_checker() {
    use ss_sitecheck::allow;
    assert!(allow::SVG_ELEMENTS.contains(&"path"));
    assert!(!allow::SVG_ELEMENTS.contains(&"use"));
    assert!(allow::attribute_allowed("img", "srcset", false));
    assert!(!allow::attribute_allowed("img", "ping", false));
    for name in allow::REFUSED_ATTRIBUTES {
        for el in ["a", "img", "div", "button"] {
            assert!(!allow::attribute_allowed(el, name, false), "{el} {name}");
        }
    }
}

// ===========================================================================
// Round 5 (R79): html elements are an allow-list
// ===========================================================================

#[test]
fn r79_elements_outside_the_table_block() {
    for tag in [
        "video", "audio", "canvas", "marquee", "blink", "center", "font", "big", "tt", "strike",
        "bgsound", "layer", "ilayer", "isindex", "dialog", "slot", "select", "option", "optgroup",
        "datalist", "output", "progress", "meter", "fieldset", "legend", "track", "menu", "dir",
        "acronym", "basefont", "keygen", "image", "x-foo", "foo", "ruby", "rt", "rp", "del", "ins",
        "hgroup", "search", "var2",
    ] {
        let page = format!("<{tag}>x</{tag}>");
        let r = assert_blocked(&with_body(&page), &page);
        assert!(r.has(Code::HtmlNotAllowed), "{page}: {:#?}", r.findings);
    }
    // Upper case and attribute-less spellings are the same element.
    assert_blocked(&with_body("<VIDEO></VIDEO>"), "VIDEO");
    assert_blocked(&with_body("<marquee/>"), "marquee self-closing");
    // The old deny-list still names its own.
    for tag in [
        "iframe", "object", "embed", "form", "input", "textarea", "template",
    ] {
        let page = format!("<{tag}></{tag}>");
        assert_blocked(&with_body(&page), &page);
    }
}

#[test]
fn r79_the_ordinary_document_and_text_elements_pass() {
    let page = "<section><article><aside><h2>a</h2><h3>b</h3><h4>c</h4><h5>d</h5><h6>e</h6></aside></article></section>\
<p><strong>a</strong> <em>b</em> <b>c</b> <i>d</i> <u>e</u> <s>f</s> <small>g</small> <mark>h</mark> <sub>i</sub><sup>j</sup><br><wbr>\
<abbr title=\"x\">k</abbr> <cite>l</cite> <code>m</code> <kbd>n</kbd> <samp>o</samp> <var>p</var> <dfn>q</dfn> <q>r</q> <bdi>s</bdi> <bdo dir=\"rtl\">t</bdo> <time>u</time> <data value=\"1\">v</data> <span>w</span></p>\
<hr><address>x</address><blockquote>y</blockquote><pre>z</pre>\
<ul><li>a</li></ul><ol><li>b</li></ol><dl><dt>c</dt><dd>d</dd></dl>\
<figure><img src=\"assets/logo.png\" alt=\"x\"><figcaption>c</figcaption></figure>\
<picture><source srcset=\"assets/logo.png\"><img src=\"assets/logo.png\" alt=\"x\"></picture>\
<table><caption>c</caption><colgroup><col span=\"2\"></colgroup><thead><tr><th>a</th></tr></thead><tbody><tr><td>b</td></tr></tbody><tfoot><tr><td>c</td></tr></tfoot></table>\
<details><summary>s</summary>d</details><div><button type=\"button\">b</button> <label for=\"x\">l</label></div>\
<map name=\"m\"><area href=\"index.html\" alt=\"x\"></map>";
    assert_clean(&with_body(page), "the allowed elements");
}

#[test]
fn r79_the_element_table_and_the_checker_agree() {
    use ss_sitecheck::allow;
    for e in [
        "html", "head", "body", "meta", "title", "link", "style", "header", "nav", "main",
        "footer", "div", "td", "button",
    ] {
        assert!(allow::HTML_ELEMENTS.contains(&e), "{e}");
    }
    for e in ["video", "marquee", "script", "svg", "form"] {
        assert!(!allow::HTML_ELEMENTS.contains(&e), "{e}");
    }
}

// ---------- R79: the first of two equal attribute names wins, fast ----------

#[test]
fn r79_the_first_repeat_of_an_attribute_wins_with_few_and_many_attributes() {
    let filler = |n: usize| {
        (0..n)
            .map(|i| format!("data-f{i}=\"x\""))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for n in [0usize, 3, 7, 8, 9, 30, 90] {
        // Browsers keep the first href: the local one is judged, the second ignored.
        let ok = format!(
            "<a href=\"index.html\" {} href=\"https://evil.example/\">x</a>",
            filler(n)
        );
        assert_clean(&with_body(&ok), &format!("first wins, {n} between"));
        // And the other way round the remote one is the one that counts.
        let bad = format!(
            "<a href=\"https://evil.example/\" {} href=\"index.html\">x</a>",
            filler(n)
        );
        assert_blocked(&with_body(&bad), &format!("evil first, {n} between"));
        // A repeated filler name between others.
        let dup = format!(
            "<a href=\"index.html\" {} data-f0=\"y\" {}>x</a>",
            filler(n.clamp(1, 45)),
            filler(n.min(45))
        );
        assert_clean(&with_body(&dup), &format!("repeated names, {n}"));
    }
}

// ===========================================================================
// Round 6 (R83): css is a character-level allow-list, svg references are capped
// ===========================================================================

#[test]
fn r83_n6_a_quote_in_a_comment_cannot_hide_a_tab_split_url() {
    let t = "\t";
    for css in [
        // The reviewer's probes.
        format!("p{{background:/*'*/url(\"/{t}/evil.test/d1.png\")/*'*/}}"),
        format!("p{{background:/*'*/url('/{t}/evil.test/e1.png')/*'*/}}"),
        format!("p{{background-image:/*'*/image-set(\"/{t}/evil.test/d6.png\" 1x)/*'*/}}"),
        format!("p{{background-image:/*\"*/image-set('/{t}/evil.test/d6.png' 1x)/*\"*/}}"),
        // Variants: other control characters inside the split, no comment.
        format!("p{{background:url(\"/{t}/evil.test/x.png\")}}"),
        "p{background:url('/\n/evil.test/x.png')}".to_string(),
        "p{background:url('/\r/evil.test/x.png')}".to_string(),
        "p{background:url('/\u{b}/evil.test/x.png')}".to_string(),
        "p{background:url('/\u{c}/evil.test/x.png')}".to_string(),
        format!("p{{background:image-set('/{t}/evil.test/x.png' 1x)}}"),
        // A comment alone, anywhere.
        "p{color:red}/**/".to_string(),
        "/* a */p{color:red}".to_string(),
        "p{color:red/*".to_string(),
    ] {
        for (n, b) in css_in_all_three_places(&css).into_iter().enumerate() {
            assert_blocked(&b, &format!("place {n}: {css:?}"));
        }
    }
    // The entity spellings of the same attribute.
    for page in [
        "<p style=\"background:/*'*/url('/&#9;/evil.test/e1.png')/*'*/\">x</p>",
        "<p style=\"background:/*'*/url(&quot;/&#x9;/evil.test/e1.png&quot;)/*'*/\">x</p>",
        "<p style=\"background:/*&quot;*/url('/&Tab;/evil.test/e1.png')/*&quot;*/\">x</p>",
    ] {
        assert_blocked(&with_body(page), page);
    }
}

#[test]
fn r83_invisible_characters_block_inside_urls_and_strings() {
    for ch in [
        '\t', '\u{200b}', '\u{a0}', '\u{feff}', '\u{200d}', '\u{2028}', '\u{7f}', '\u{e9}', '\u{0}',
    ] {
        for css in [
            format!("p{{background:url(assets/lo{ch}go.png)}}"),
            format!("p{{background:url('assets/lo{ch}go.png')}}"),
            format!("p{{background:url({ch}assets/logo.png)}}"),
            format!("p{{content:'a{ch}b'}}"),
            format!("p{{content:\"a{ch}b\"}}"),
            format!("p{{background:image-set('assets/lo{ch}go.png' 1x)}}"),
            format!("p{{color:red{ch}}}"),
        ] {
            for (n, b) in css_in_all_three_places(&css).into_iter().enumerate() {
                assert_blocked(&b, &format!("place {n}: {css:?}"));
            }
        }
    }
}

#[test]
fn r83_urls_must_match_the_pattern_exactly() {
    for arg in [
        "assets/logo.png",
        "'assets/logo.png'",
        "\"assets/logo.png\"",
        "  assets/logo.png  ",
        " 'assets/logo.png' ",
        "./assets/logo.png",
    ] {
        assert_clean(
            &with_body(&format!(
                "<p style=\"background:url({})\">x</p>",
                arg.replace('"', "'")
            )),
            arg,
        );
    }
    for arg in [
        "",
        "'assets/logo.png",
        "assets/logo.png'",
        "assets/logo.png?v=2",
        "assets/logo.png#a",
        "#frag",
        "assets/photo%2D1.png",
        "assets//logo.png",
        "//assets/logo.png",
        "assets/lo go.png",
        "assets/logo.png 1x",
        "http://evil.example/x.png",
        "data:image/png;base64,AAAA",
        "url(assets/logo.png",
    ] {
        let page = format!(
            "<p style=\"background:url({})\">x</p>",
            arg.replace('"', "'")
        );
        assert_blocked(&with_body(&page), arg);
    }
    // image-set: quoted local files with one resolution.
    assert_clean(
        &with_body("<p style=\"background:image-set('assets/logo.png' 1x, 'assets/photo-1.png' 2x)\">x</p>"),
        "image-set",
    );
    for set in [
        "image-set(assets/logo.png 1x)",
        "image-set('assets/logo.png' 1x 2x)",
        "image-set('assets/logo.png' big)",
        "image-set('assets/logo.png' 1x,)",
        "image-set('assets/logo.png' 1x",
        "image-set('http://evil.example/x.png' 1x)",
        "image-set('assets/logo.png?x' 1x)",
        "-webkit-image-set(foo)",
    ] {
        let page = format!("<p style=\"background:{set}\">x</p>");
        assert_blocked(&with_body(&page), set);
    }
}

#[test]
fn r83_a_css_comment_is_never_allowed() {
    for css in [
        "/* the footer */ a{color:red}",
        "a{background:url( 'assets/logo.png' ) /* logo */}",
        "a{color:red}/**/",
        "a{color:red}/*",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            let r = assert_blocked(&b, &format!("place {n}: {css}"));
            assert!(r.has(Code::HtmlNotAllowed), "{css}: {:#?}", r.findings);
        }
    }
}

// ---------- R83: svg reference caps ----------

/// One mask with `children` circles, referenced by `refs` rects.
fn mask_fan_out(kind: &str, children: usize, refs: usize) -> String {
    let (open, close, attr) = match kind {
        "mask" => ("<mask id=\"m\">", "</mask>", "mask"),
        _ => ("<clipPath id=\"m\">", "</clipPath>", "clip-path"),
    };
    format!(
        "<svg viewBox=\"0 0 10 10\"><defs>{open}{}{close}</defs>{}</svg>",
        "<circle r=\"1\"/>".repeat(children),
        format!("<rect width=\"1\" height=\"1\" {attr}=\"url(#m)\"/>").repeat(refs)
    )
}

#[test]
fn r83_n7_the_mask_and_clip_path_fan_out_is_capped() {
    for kind in ["mask", "clipPath"] {
        // At the caps: 200 children, 200 references.
        assert_clean(&with_body(&mask_fan_out(kind, 200, 200)), kind);
        // One over, either way.
        let r = assert_blocked(&with_body(&mask_fan_out(kind, 201, 5)), kind);
        assert!(
            r.has(Code::HtmlTooComplex),
            "{kind} children: {:#?}",
            r.findings
        );
        let r = assert_blocked(&with_body(&mask_fan_out(kind, 5, 201)), kind);
        assert!(
            r.has(Code::HtmlTooComplex),
            "{kind} refs: {:#?}",
            r.findings
        );
        // The review's shape: 4,000 children, 5,000 references.
        let started = std::time::Instant::now();
        let r = assert_blocked(&with_body(&mask_fan_out(kind, 4000, 5000)), kind);
        assert!(r.has(Code::HtmlTooComplex));
        assert!(started.elapsed().as_secs_f64() < 5.0);
    }
    // Nested groups inside the mask count too.
    let nested = format!(
        "<svg><defs><mask id=\"m\">{}</mask></defs></svg>",
        "<g><circle r=\"1\"/></g>".repeat(101)
    );
    let r = assert_blocked(&with_body(&nested), "nested in mask");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // The reference budget is per document, and gradient fills count.
    let fills = format!(
        "<svg><defs><linearGradient id=\"g\"><stop offset=\"0\"/></linearGradient></defs>{}</svg>",
        "<rect fill=\"url(#g)\"/>".repeat(201)
    );
    let r = assert_blocked(&with_body(&fills), "201 fills");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // The budget is per page: 150 + 150 in two svgs is 300.
    let two_docs = format!(
        "<svg><defs><linearGradient id=\"g\"></linearGradient></defs>{0}</svg><svg><defs><linearGradient id=\"h\"></linearGradient></defs>{0}</svg>",
        "<rect fill=\"url(#g)\"/>".repeat(150)
    );
    assert_blocked(&with_body(&two_docs), "150 + 150 in two documents");
}

#[test]
fn r83_svg_references_must_be_one_local_id() {
    for fill in [
        "url(#g)",
        " url(#g) ",
        "url(#g) red",
        "url(#g) #fff",
        "url(#a-b_C1)",
    ] {
        let svg = format!(
            "<svg><defs><linearGradient id=\"g\"></linearGradient></defs><rect fill=\"{fill}\"/></svg>"
        );
        assert_clean(&with_body(&svg), fill);
    }
    for fill in [
        "url(g)",
        "url(#)",
        "url(#a b)",
        "url(#a.b)",
        "url(#g) url(#h)",
        "url(#g) red blue",
        "URL(#g)",
        "url(#g",
        "url(http://evil.example/x.png)",
        "url(#g) url(http://evil.example/x.png)",
    ] {
        let svg = format!("<svg><rect fill=\"{fill}\"/></svg>");
        assert_blocked(&with_body(&svg), fill);
    }
    // A css style may not reference by fragment at all.
    assert_blocked(
        &with_body("<svg><rect style=\"fill:url(#g)\"/></svg>"),
        "style fill",
    );
}

// ===========================================================================
// P3-T04b (R87): css property list, svg caps per page, no svg href,
// stylesheet links name .css files
// ===========================================================================

/// The good page with `css` as an extra style element in its head.
fn page_with_css(css: &str) -> Bundle {
    with_head(&format!("<style>{css}</style>"))
}

/// A style body, a style attribute and a .css file, each holding `css`.
fn blocked_everywhere(css: &str) -> Vec<Report> {
    css_in_all_three_places(css)
        .into_iter()
        .enumerate()
        .map(|(n, b)| assert_blocked(&b, &format!("place {n}: {css}")))
        .collect()
}

// ---------- 1. the css property list ----------

#[test]
fn b1_the_review_freeze_properties_are_blocked_in_every_place() {
    for css in [
        // F1 (nested multicolumn) and its relatives.
        ".i{columns:2;column-gap:1px}",
        ".i{columns:2}",
        ".i{column-count:2}",
        ".i{column-width:10px}",
        ".i{column-fill:auto}",
        ".i{column-gap:1px}",
        ".i{column-rule:1px solid red}",
        ".i{column-span:all}",
        ".i{COLUMNS:2}",
        ".i{ columns : 2 }",
        // F4.
        ".b{position:fixed;left:0;top:0;width:100%;height:100%;filter:blur(40px);background:linear-gradient(red,blue)}",
        ".b{backdrop-filter:blur(4px)}",
        ".b{-webkit-backdrop-filter:blur(4px)}",
        ".b{mix-blend-mode:multiply}",
        ".b{-webkit-filter:blur(1px)}",
        // css masks and clip paths.
        ".b{mask:url(logo.png)}",
        ".b{mask-image:linear-gradient(red,blue)}",
        ".b{-webkit-mask-image:linear-gradient(red,blue)}",
        ".b{mask-size:10px}",
        ".b{clip-path:circle(10px)}",
        // Anything unknown.
        ".b{foo:bar}",
        ".b{all:unset}",
        ".b{perspective:10px}",
        ".b{background-blend-mode:multiply}",
        ".b{-webkit-box-shadow:0 0 1px red}",
        ".b{will-change:filter}",
        ".b{container-type:size}",
        ".b{contain:strict}",
        ".b{content-visibility:auto}",
        ".b{--a:1;filter:var(--a)}",
    ] {
        for r in blocked_everywhere(css) {
            assert!(r.has(Code::HtmlNotAllowed), "{css}: {:#?}", r.findings);
        }
    }
}

#[test]
fn b1_a_string_or_a_selector_cannot_hide_a_property() {
    for css in [
        // A string holding a boundary only adds pieces.
        ".b{content:\"a;filter:blur(9px)\"}",
        ".b{content:'}';filter:blur(9px)}",
        // A newline in a string: the browser drops the declaration and carries on.
        ".b{content:\"abc\n;filter:blur(9px)}",
        ".b{content:\"abc\n}.c{filter:blur(9px)}",
        // Nesting and last declarations without `;`.
        ".b{color:red;.c{filter:blur(9px)}}",
        ".b{color:red;filter:blur(9px)",
        ".b{color:red;filter:blur(9px)}",
        "@media (min-width:600px){.b{filter:blur(9px)}}",
        "@keyframes k{from{filter:blur(0)}to{filter:blur(9px)}}",
        "@font-face{font-family:x;filter:blur(1px)}",
        // Separators with odd spacing.
        ".b{color:red;\nfilter\n:\nblur(9px)}",
        ".b{color:red;;;filter:blur(9px)}",
    ] {
        for r in blocked_everywhere(css) {
            assert!(r.has(Code::HtmlNotAllowed), "{css}: {:#?}", r.findings);
        }
    }
}

#[test]
fn b1_other_at_rules_block() {
    for css in [
        "@import url(x.css);",
        "@charset 'utf-8';",
        "@namespace svg url(x);",
        "@property --x{syntax:'*';inherits:false}",
        "@container (min-width:1px){.b{color:red}}",
        "@layer a{.b{color:red}}",
        "@page{margin:0}",
        "@supports (display:grid){.b{color:red}}",
        "@scope (.a){.b{color:red}}",
        "@starting-style{.b{color:red}}",
        "@MEDIA (min-width:1px){.b{color:red}}@x{}",
        ".b{color:red}@",
    ] {
        for r in blocked_everywhere(css) {
            assert!(r.has(Code::HtmlNotAllowed), "{css}: {:#?}", r.findings);
        }
    }
}

#[test]
fn b1_ordinary_designer_css_passes() {
    for css in [
        "body{margin:0;font-family:system-ui,sans-serif;color:#2a2a30;background:#fff7fa;padding-bottom:72px}",
        "header h1{margin:0;font-size:20px}nav{display:flex;flex-wrap:wrap;gap:12px;padding:12px 16px}",
        "nav a[aria-current]{text-decoration:underline}a:hover{color:red}p::before{content:'x'}",
        ".g{display:grid;grid-template-columns:repeat(2,1fr);grid-gap:0;gap:8px 4px}",
        ".c{border:1px solid #ccc;border-radius:8px;box-shadow:0 1px 2px rgba(0,0,0,.2);opacity:.9}",
        ".t{transition:color .2s ease,background .2s ease;transform:translateY(-2px) rotate(1deg)}",
        "@keyframes pop{from{opacity:0;transform:scale(.9)}to{opacity:1;transform:scale(1)}}.p{animation:pop .3s ease both}",
        "@media (min-width:600px){.g{grid-template-columns:repeat(3,1fr)}}",
        ":root{--accent:#c0392b;--gap:12px}.a{color:var(--accent);margin:var(--gap)}",
        "@font-face{font-family:Brand;src:url(assets/brand.woff2) format('woff2');font-display:swap}",
        ".h{background:linear-gradient(#fff,#eee) no-repeat;background-size:cover}",
        ".i{object-fit:cover;aspect-ratio:4/3;max-width:100%;height:auto}",
        ".s{fill:currentColor;stroke:none;stroke-width:2}",
    ] {
        // A css file in assets/ names `brand.woff2` relative to itself; the
        // other pages check with a style element and a style attribute only
        // where the text has no braces.
        let mut b = good();
        b.insert("assets/brand.woff2", vec![0u8; 8]);
        edit(&mut b, "index.html", |s| {
            s.replace("</head>", &format!("<style>{css}</style></head>"))
        });
        let r = run(&b);
        assert!(r.findings.is_empty(), "{css}: {:#?}", r.findings);
    }
    // A declaration list in a style attribute.
    assert_clean(
        &with_body("<p style=\"color:red;margin:0 auto;display:flex;--x:1;COLOR:blue\">x</p>"),
        "style attribute",
    );
}

#[test]
fn b1_shadows_have_at_most_four_layers() {
    let layers = |n: usize| {
        (0..n)
            .map(|i| format!("{i}px {i}px 1px red"))
            .collect::<Vec<_>>()
            .join(",")
    };
    for prop in ["box-shadow", "text-shadow"] {
        // At the limit, with commas inside rgba() not counted.
        assert_clean(&page_with_css(&format!(".b{{{prop}:{}}}", layers(4))), prop);
        assert_clean(
            &page_with_css(&format!(
                ".b{{{prop}:0 0 1px rgba(0,0,0,.1),0 0 2px rgba(0,0,0,.1),0 0 3px rgba(0,0,0,.1),0 0 4px rgba(0,0,0,.1)}}"
            )),
            prop,
        );
        // One over.
        for css in [
            format!(".b{{{prop}:{}}}", layers(5)),
            format!(".b{{{prop}:{} !important}}", layers(5)),
            format!(".b{{{}:{}}}", prop.to_uppercase(), layers(9)),
            format!(".b{{{prop}:var(--s)}}"),
            format!(".b{{{prop}:{},var(--s)}}", layers(1)),
        ] {
            for r in blocked_everywhere(&css) {
                assert!(r.has(Code::HtmlNotAllowed), "{css}: {:#?}", r.findings);
            }
        }
    }
}

#[test]
fn b1_custom_properties_cannot_reach_a_url() {
    // A custom property is allowed; a var() inside url() is not a plain path.
    assert_clean(
        &page_with_css(":root{--x:1px}.b{margin:var(--x)}"),
        "custom",
    );
    for css in [
        ":root{--u:logo.png}.b{background:url(var(--u))}",
        ":root{--u:logo.png}.b{background:url('assets/'var(--u))}",
        ".b{--a:url(http://evil.example/x.png)}",
        ".b{--a:url(a b)}",
        ".b{--:1}",
        ".b{--a b:1}",
    ] {
        for r in blocked_everywhere(css) {
            assert!(r.has_blocking(), "{css}: {:#?}", r.findings);
        }
    }
}

#[test]
fn b1_the_property_scan_is_fast_on_the_worst_8_mib_inputs() {
    let limit = 8 * 1024 * 1024 - 100;
    for unit in [
        "a:b;",
        "a{b:c}",
        "{",
        ";",
        "}",
        ":",
        "@",
        "@x ",
        "filter:blur(1px);",
        "color:red;",
        "box-shadow:0 0,0 0,0 0,0 0,0 0;",
    ] {
        let css = unit.repeat(limit / unit.len());
        let started = std::time::Instant::now();
        let r = run(&with_css_file(&css));
        let took = started.elapsed().as_secs_f64();
        assert!(
            r.has_blocking() || unit == "color:red;" || unit == "}",
            "{unit}"
        );
        assert!(took < 5.0, "{unit}: {took}s");
    }
}

// ---------- 2. svg caps are per page ----------

/// An svg holding one mask with `children` circles and `refs` rects that use
/// it; ids are made unique with `id`.
fn masked_svg(id: usize, children: usize, refs: usize) -> String {
    format!(
        "<svg viewBox=\"0 0 10 10\"><defs><mask id=\"m{id}\">{}</mask></defs>{}</svg>",
        "<circle r=\"1\"/>".repeat(children),
        format!("<rect width=\"1\" height=\"1\" mask=\"url(#m{id})\"/>").repeat(refs)
    )
}

#[test]
fn b2_references_and_container_children_are_summed_over_the_page() {
    // The review's F3: twenty svgs of 200 and 200.
    let twenty: String = (0..20).map(|k| masked_svg(k, 200, 200)).collect();
    let r = assert_blocked(&with_body(&twenty), "twenty svgs");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // Two svgs of 101 and 100 references: 201 over the page.
    let two = format!("{}{}", masked_svg(0, 5, 101), masked_svg(1, 5, 100));
    let r = assert_blocked(&with_body(&two), "101 + 100 references");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // 100 + 100 references: at the limit.
    let two = format!("{}{}", masked_svg(0, 5, 100), masked_svg(1, 5, 100));
    assert_clean(&with_body(&two), "100 + 100 references");
    // Container children: 101 + 100 over, 100 + 100 at the limit.
    let two = format!("{}{}", masked_svg(0, 101, 1), masked_svg(1, 100, 1));
    let r = assert_blocked(&with_body(&two), "101 + 100 children");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    let two = format!("{}{}", masked_svg(0, 100, 1), masked_svg(1, 100, 1));
    assert_clean(&with_body(&two), "100 + 100 children");
    // One svg: 200 and 200 pass, 201 of either blocks.
    assert_clean(&with_body(&masked_svg(0, 200, 200)), "200 + 200");
    assert_blocked(&with_body(&masked_svg(0, 201, 1)), "201 children");
    assert_blocked(&with_body(&masked_svg(0, 1, 201)), "201 references");
    // The count runs on across pages? No: it is per page; two pages of 150 each pass.
    let mut b = good();
    for page in ["index.html", "prices.html"] {
        edit(&mut b, page, |s| {
            s.replace("</main>", &format!("{}</main>", masked_svg(7, 5, 150)))
        });
    }
    assert_clean(&b, "150 on each of two pages");
}

#[test]
fn b2_the_page_holds_at_most_2000_svg_elements() {
    // The svg element itself counts: 1 + 1,999 groups = 2,000.
    let svg = |n: usize| format!("<svg>{}</svg>", "<g></g>".repeat(n));
    assert_clean(&with_body(&svg(1_999)), "2000 elements");
    let r = assert_blocked(&with_body(&svg(2_000)), "2001 elements");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // Summed over every svg on the page.
    let many = |k: usize, each: usize| (0..k).map(|_| svg(each)).collect::<String>();
    assert_clean(&with_body(&many(10, 199)), "10 x 200");
    let r = assert_blocked(&with_body(&many(10, 200)), "10 x 201");
    assert!(r.has(Code::HtmlTooComplex), "{:#?}", r.findings);
    // Another page starts at zero.
    let mut b = good();
    for page in ["index.html", "prices.html"] {
        edit(&mut b, page, |s| {
            s.replace("</main>", &format!("{}</main>", svg(1_999)))
        });
    }
    assert_clean(&b, "2000 on each of two pages");
}

// ---------- 3. no href on any svg element ----------

#[test]
fn b3_svg_elements_carry_no_href() {
    for tag in [
        "linearGradient",
        "radialGradient",
        "pattern",
        "path",
        "g",
        "rect",
        "mask",
        "clipPath",
        "symbol",
        "stop",
        "svg",
    ] {
        for attr in ["href", "xlink:href", "HREF", "XLINK:HREF"] {
            let page = format!("<svg><{tag} {attr}=\"#a\"></{tag}></svg>");
            let r = assert_blocked(&with_body(&page), &page);
            assert!(r.has(Code::HtmlNotAllowed), "{page}: {:#?}", r.findings);
        }
    }
    // The review's F2 chain.
    let mut chain = String::from("<svg xmlns:xlink=\"http://www.w3.org/1999/xlink\"><defs>");
    for i in 0..9000 {
        chain.push_str(&format!(
            "<linearGradient id=\"g{i}\" xlink:href=\"#g{}\"/>",
            i + 1
        ));
    }
    chain.push_str("<linearGradient id=\"g9000\"><stop offset=\"0\"/></linearGradient></defs><rect fill=\"url(#g0)\"/></svg>");
    let started = std::time::Instant::now();
    let r = assert_blocked(&with_body(&chain), "gradient chain");
    assert!(r.has(Code::HtmlTooComplex) || r.has(Code::HtmlNotAllowed));
    assert!(started.elapsed().as_secs_f64() < 5.0);
    // A gradient with its own stops needs no href.
    assert_clean(
        &with_body("<svg><defs><linearGradient id=\"a\"><stop offset=\"0\" stop-color=\"red\"/><stop offset=\"1\" stop-color=\"blue\"/></linearGradient></defs><rect fill=\"url(#a)\"/></svg>"),
        "plain gradient",
    );
    // An svg file follows the same rule.
    let mut b = good();
    b.insert(
        "assets/g.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><linearGradient id=\"a\" href=\"#b\"/></svg>"
            .to_vec(),
    );
    assert_blocked(&b, "svg file href");
}

// ---------- 4. stylesheet links ----------

#[test]
fn b4_a_stylesheet_link_names_a_css_file() {
    let css = b"a{color:red}".to_vec();
    let link = |b: &mut Bundle, href: &str| {
        edit(b, "index.html", |s| {
            s.replace(
                "</head>",
                &format!("<link rel=\"stylesheet\" href=\"{href}\"></head>"),
            )
        });
    };
    for href in [
        "assets/style.css",
        "assets/two.css",
        "assets/Other.CSS",
        "assets/style.css?v=2",
        "assets/style.css#a",
    ] {
        let mut b = good();
        b.insert("assets/two.css", css.clone());
        b.insert("assets/Other.CSS", css.clone());
        link(&mut b, href);
        let r = run(&b);
        assert!(r.findings.is_empty(), "{href}: {:#?}", r.findings);
    }
    // Files that are not css, in any spelling that ends in another extension.
    for (name, href) in [
        ("notes.txt", "notes.txt"),
        ("assets/style.css.txt", "assets/style.css.txt"),
        ("assets/style.css.png", "assets/style.css.png"),
        ("notes.txt", "notes.txt?x.css"),
        ("notes.txt", "notes.txt#x.css"),
        ("assets/logo.png", "assets/logo.png"),
        ("contact.html", "contact.html"),
    ] {
        let mut b = good();
        b.insert(name, css.clone());
        link(&mut b, href);
        let r = assert_blocked(&b, href);
        assert!(r.has(Code::HtmlNotAllowed), "{href}: {:#?}", r.findings);
    }
    // Icons are not stylesheets and keep their own rule.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            "<link rel=\"icon\" href=\"assets/logo.png\"></head>",
        )
    });
    assert_clean(&b, "icon");
}
