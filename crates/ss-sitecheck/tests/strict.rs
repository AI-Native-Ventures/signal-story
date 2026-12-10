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
        ".t{transition:opacity .2s ease,transform .2s ease;transform:translateY(-2px) rotate(1deg)}",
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
    for href in ["assets/style.css", "assets/two.css", "assets/Other.CSS"] {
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
        ("assets/style.css", "assets/style.css?v=2"),
        ("assets/style.css", "assets/style.css#a"),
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

// ===========================================================================
// P3-T04b fix round 1 (R90b): count and size caps
// ===========================================================================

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

/// Seconds a call took: CPU time where `ps` can tell (macOS), else wall time.
/// Run under nextest (one process per test) so other tests add no CPU time.
struct Clock {
    wall: std::time::Instant,
    cpu: Option<f64>,
}

impl Clock {
    fn start() -> Self {
        Self {
            wall: std::time::Instant::now(),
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

/// Add `css` to the home page head, and `other` to the shared css file.
fn two_places(head_css: &str, file_css: &str) -> Bundle {
    let mut b = with_css_file(file_css);
    edit(&mut b, "index.html", |s| {
        s.replace("</head>", &format!("<style>{head_css}</style></head>"))
    });
    b
}

fn assert_too_complex(b: &Bundle, what: &str, word: &str) {
    let r = assert_blocked(b, what);
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains(word)),
        "{what}: {:#?}",
        r.findings
    );
}

fn assert_not_allowed(b: &Bundle, what: &str) {
    let r = assert_blocked(b, what);
    assert!(r.has(Code::HtmlNotAllowed), "{what}: {:#?}", r.findings);
}

fn list(prefix: &str, from: usize, to: usize) -> String {
    (from..to)
        .map(|i| format!("{prefix}{i}"))
        .collect::<Vec<_>>()
        .join(",")
}

// ---------- 1. font-family and @font-face ----------

#[test]
fn r90_1_font_family_has_at_most_8_names_and_200_bytes() {
    // 8 names pass, 9 do not (a comma inside quotes is not a name break).
    assert_clean(
        &page_with_css(&format!("p{{font-family:{}}}", list("f", 0, 8))),
        "8",
    );
    assert_clean(
        &page_with_css("p{font-family:\"a,b\",c,d,e,f,g,h,i}"),
        "8 with a quoted comma",
    );
    for css in [
        format!("p{{font-family:{}}}", list("f", 0, 9)),
        "p{font-family:\"a\",b,c,d,e,f,g,h,i}".to_string(),
        format!("p{{font-family:{} !important}}", list("f", 0, 9)),
        format!("p{{FONT-FAMILY:{}}}", list("f", 0, 9)),
    ] {
        for (n, b) in css_in_all_three_places(&css).into_iter().enumerate() {
            assert_too_complex(&b, &format!("place {n}: {css}"), "names");
        }
    }
    // 200 bytes pass, 201 do not.
    let name = |n: usize| format!("p{{font-family:{}}}", "x".repeat(n));
    assert_clean(&page_with_css(&name(200)), "200 bytes");
    assert_clean(&with_css_file(&name(200)), "200 bytes in a file");
    for (n, b) in css_in_all_three_places(&name(201)).into_iter().enumerate() {
        assert_too_complex(&b, &format!("place {n}: 201 bytes"), "200 bytes");
    }
    // The font shorthand follows the same two caps.
    assert_clean(
        &page_with_css(&format!("p{{font:12px {}}}", list("g", 0, 8))),
        "font 8",
    );
    assert_too_complex(
        &page_with_css(&format!("p{{font:12px {}}}", list("g", 0, 9))),
        "font 9",
        "names",
    );
    assert_too_complex(
        &page_with_css(&format!("p{{font:12px {}}}", "x".repeat(201))),
        "font 201 bytes",
        "200 bytes",
    );
    // No var(): a custom property could hold any list.
    for css in [
        "p{font-family:var(--f)}",
        "p{font-family:a,var(--f)}",
        "p{font:12px var(--f)}",
        "p{font:12px/1.5 VAR(--f)}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
}

#[test]
fn r90_1_a_bundle_names_at_most_16_distinct_families() {
    // 16 across a style element and a css file pass; the same name repeated,
    // in any case or quoting, is one name; generic keywords are free.
    let b = two_places(
        &format!("p{{font-family:{}}}", list("n", 0, 8)),
        &format!(
            "p{{font-family:{},serif,sans-serif,monospace,system-ui,cursive}}q{{font-family:\"N0\",n1}}r{{font-family:'n2'}}",
            list("n", 8, 11)
        ),
    );
    assert_clean(&b, "11 names and generics");
    let sixteen = two_places(
        &format!("p{{font-family:{}}}", list("n", 0, 8)),
        &format!(
            "p{{font-family:{}}}{}",
            list("n", 8, 16),
            "q{font-family:n0}".repeat(50)
        ),
    );
    assert_clean(&sixteen, "16 names");
    let seventeen = two_places(
        &format!("p{{font-family:{}}}", list("n", 0, 8)),
        &format!("p{{font-family:{}}}q{{font-family:n16}}", list("n", 8, 16)),
    );
    assert_too_complex(&seventeen, "17 names", "font families");
    // One declaration per rule, many rules: the review's F2.
    let many: String = (0..300).map(|i| format!("p{{font-family:m{i}}}")).collect();
    assert_too_complex(&with_css_file(&many), "300 rules", "font families");
    // The font shorthand names families too, whatever else is in it.
    let sized: String = (0..17)
        .map(|i| format!("p{{font:{}px/1.5 italic bold s{i}}}", 10 + i))
        .collect();
    assert_too_complex(
        &with_css_file(&sized),
        "17 shorthand families",
        "font families",
    );
    let same: String = (0..40)
        .map(|i| format!("p{{font:{}px/1.5 italic bold Same}}", 10 + i))
        .collect();
    assert_clean(&with_css_file(&same), "one shorthand family, many sizes");
    let numbered: String = (0..17).map(|i| format!("p{{font:12px f{i}x1}}")).collect();
    assert_too_complex(
        &with_css_file(&numbered),
        "names with digits",
        "font families",
    );
}

#[test]
fn r90_1_a_bundle_has_at_most_16_font_face_rules() {
    // The css file sits in assets/, the page one directory up.
    let face = "@font-face{font-family:Brand;src:url(logo.png)}";
    let page_face = "@font-face{font-family:Brand;src:url(assets/logo.png)}";
    assert_clean(&with_css_file(&face.repeat(16)), "16 rules");
    assert_clean(
        &two_places(&page_face.repeat(8), &face.repeat(8)),
        "8 + 8 rules",
    );
    assert_too_complex(&with_css_file(&face.repeat(17)), "17 rules", "@font-face");
    assert_too_complex(
        &two_places(&page_face.repeat(9), &face.repeat(8)),
        "9 + 8 rules",
        "@font-face",
    );
    // The review's F8: unicode-range faces.
    let ranges: String = (0..500)
        .map(|i| format!("@font-face{{font-family:R;src:url(logo.png);unicode-range:U+{i:04X}}}"))
        .collect();
    assert_too_complex(&with_css_file(&ranges), "500 faces", "@font-face");
    // An @ inside a string is not a rule (reviewer's m1).
    assert_clean(
        &page_with_css("p::after{content:\"hello@zodwa.co.za\"}"),
        "email in a string",
    );
    assert_clean(
        &page_with_css("p::after{content:'@font-face @media'}"),
        "at words in a string",
    );
    // A real at-rule after a string with a quote in it is still seen.
    assert_not_allowed(
        &page_with_css("p::after{content:\"it's\"}@supports (a:b){p{color:red}}"),
        "rule after an apostrophe",
    );
    // A string ends at a new line, as in a browser.
    assert_not_allowed(
        &page_with_css("p::after{content:\"abc\n}@layer x{p{color:red}}"),
        "rule after an unfinished string",
    );
}

// ---------- 3. content ----------

#[test]
fn r90_3_content_is_at_most_64_bytes_and_has_no_var() {
    let content = |n: usize| format!("p::before{{content:\"{}\"}}", "x".repeat(n - 2));
    assert_clean(&page_with_css(&content(64)), "64 bytes");
    assert_clean(&with_css_file(&content(64)), "64 bytes in a file");
    for (n, b) in css_in_all_three_places(&content(65))
        .into_iter()
        .enumerate()
    {
        assert_too_complex(&b, &format!("place {n}: 65 bytes"), "content");
    }
    assert_clean(
        &page_with_css("p::before{content:\"x\" !important}"),
        "important",
    );
    assert_too_complex(
        &page_with_css(&format!(
            "p::before{{content:\"{}\" !important}}",
            "x".repeat(70)
        )),
        "long with important",
        "content",
    );
    // The review's F5: a long string, a var() holding one.
    assert_too_complex(
        &page_with_css(&format!("p::before{{content:\"{}\"}}", "x".repeat(100_000))),
        "100 KB string",
        "content",
    );
    for css in [
        "p::before{content:var(--a)}",
        "p::before{content:\"a\" var(--a)}",
        "p::before{content:VAR(--a)}",
        ":root{--a:\"x\"}p::before{content:var(--a,'')}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
    // A `;` inside the string does not cut the value short.
    let cut = format!("p::before{{content:\"{};\"}}", "x".repeat(70));
    assert_too_complex(&page_with_css(&cut), "semicolon in the string", "content");
}

// ---------- 2 and 4. visible text and elements per page ----------

/// Bytes of visible text in a page of the good bundle (no entities in it).
fn base_text(html: &str) -> usize {
    let mut in_tag = false;
    let mut n = 0;
    for c in html.bytes() {
        match c {
            b'<' => in_tag = true,
            b'>' => in_tag = false,
            c if !in_tag && !c.is_ascii_whitespace() => n += 1,
            _ => {}
        }
    }
    // Attribute text counts too (R93).
    for attr in [
        "alt",
        "title",
        "aria-label",
        "aria-description",
        "placeholder",
        "value",
    ] {
        let key = format!(" {attr}=\"");
        let mut from = 0;
        while let Some(i) = html[from..].find(&key) {
            let start = from + i + key.len();
            let end = html[start..].find('"').map_or(html.len(), |e| start + e);
            n += html[start..end]
                .bytes()
                .filter(|c| !c.is_ascii_whitespace())
                .count();
            from = end;
        }
    }
    n
}

/// Elements in a page of the good bundle.
fn base_elements(html: &str) -> usize {
    let b = html.as_bytes();
    (0..b.len().saturating_sub(1))
        .filter(|&i| b[i] == b'<' && b[i + 1].is_ascii_alphabetic())
        .count()
}

fn index_html() -> String {
    String::from_utf8(good().remove("index.html").unwrap()).unwrap()
}

#[test]
fn r90_2_a_page_holds_at_most_100_kb_of_visible_text() {
    let base = base_text(&index_html());
    let room = 100_000 - base;
    assert_clean(
        &with_body(&format!("<p>{}</p>", "a".repeat(room))),
        "at the limit",
    );
    assert_too_complex(
        &with_body(&format!("<p>{}</p>", "a".repeat(room + 1))),
        "one over",
        "visible text",
    );
    // After character references are decoded: 5 raw bytes make 1.
    assert_clean(
        &with_body(&format!("<p>{}</p>", "&amp;".repeat(room))),
        "entities at the limit",
    );
    assert_too_complex(
        &with_body(&format!("<p>{}</p>", "&amp;".repeat(room + 1))),
        "entities one over",
        "visible text",
    );
    // Summed over text nodes, white space not counted.
    let spread = format!(
        "{}<p>{}</p>",
        "<p>{}</p>".replace("{}", &"a".repeat(10_000)).repeat(9),
        "a".repeat(room - 90_000)
    );
    assert_clean(&with_body(&spread), "spread over nodes, at the limit");
    assert_too_complex(
        &with_body(&format!("{spread}<i>a</i>")),
        "spread over nodes, one over",
        "visible text",
    );
    assert_clean(
        &with_body(&format!(
            "<p>{}</p>{}",
            "a".repeat(room),
            " \n\t ".repeat(50_000)
        )),
        "white space is free",
    );
    assert_clean(
        &with_head(&format!("<style>{}</style>", " ".repeat(10_000))),
        "style text is not visible text",
    );
    // Each page has its own count.
    let mut b = good();
    for page in ["index.html", "prices.html"] {
        let base = base_text(&String::from_utf8(good().remove(page).unwrap()).unwrap());
        edit(&mut b, page, |s| {
            s.replace(
                "</main>",
                &format!("<p>{}</p></main>", "a".repeat(100_000 - base)),
            )
        });
    }
    assert_clean(&b, "two full pages");
}

#[test]
fn r90_4_a_page_holds_at_most_5000_elements() {
    let base = base_elements(&index_html());
    let room = 5_000 - base;
    assert_clean(&with_body(&"<i></i>".repeat(room)), "at the limit");
    assert_too_complex(
        &with_body(&"<i></i>".repeat(room + 1)),
        "one over",
        "elements",
    );
    // Void elements and svg elements count too.
    assert_clean(&with_body(&"<br>".repeat(room)), "void at the limit");
    assert_too_complex(
        &with_body(&"<br>".repeat(room + 1)),
        "void one over",
        "elements",
    );
    assert_clean(
        &with_body(&format!("<svg>{}</svg>", "<g></g>".repeat(1_999))),
        "svg at its own limit",
    );
    assert_too_complex(
        &with_body(&format!(
            "{}<svg>{}</svg>",
            "<i></i>".repeat(room - 1_000),
            "<g></g>".repeat(1_999)
        )),
        "svg and html together",
        "elements",
    );
    // The review's F6: scroll containers.
    let scrollers = "<div style=\"overflow:scroll;width:30px;height:30px\">a</div>".repeat(5_000);
    assert_too_complex(&with_body(&scrollers), "5000 scrollers", "elements");
    // Another page starts at zero.
    let mut b = good();
    for page in ["index.html", "prices.html"] {
        let base = base_elements(&String::from_utf8(good().remove(page).unwrap()).unwrap());
        edit(&mut b, page, |s| {
            s.replace(
                "</main>",
                &format!("{}</main>", "<i></i>".repeat(5_000 - base)),
            )
        });
    }
    assert_clean(&b, "two full pages");
}

// ---------- 5. css per bundle ----------

// ---------- 6. stroke-dasharray, stroke-dashoffset ----------

#[test]
fn r90_6_stroke_dash_is_refused_as_attribute_and_property() {
    for snippet in [
        "<svg><path d=\"M0 0L1 1\" stroke-dasharray=\"1 2\"/></svg>",
        "<svg><path d=\"M0 0L1 1\" stroke-dashoffset=\"1\"/></svg>",
        "<svg><path d=\"M0 0L1 1\" STROKE-DASHARRAY=\"1 2\"/></svg>",
        "<svg><g stroke-dasharray=\"1\"><path d=\"M0 0\"/></g></svg>",
        "<svg><path d=\"M0 0L1 1\" style=\"stroke-dasharray:1 2\"/></svg>",
        "<svg><path d=\"M0 0L1 1\" style=\"stroke-dashoffset:3\"/></svg>",
        "<p style=\"stroke-dasharray:1 2\">a</p>",
    ] {
        assert_not_allowed(&with_body(snippet), snippet);
    }
    for css in [
        ".s{stroke-dasharray:1 2}",
        ".s{stroke-dashoffset:3px}",
        ".s{STROKE-DASHARRAY:1}",
        "@media (min-width:1px){.s{stroke-dasharray:1}}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            let r = assert_blocked(&b, &format!("place {n}: {css}"));
            assert!(
                r.findings
                    .iter()
                    .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("never allowed")),
                "{css}: {:#?}",
                r.findings
            );
        }
    }
    let mut b = good();
    b.insert(
        "assets/d.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M0 0\" stroke-dasharray=\"1\"/></svg>"
            .to_vec(),
    );
    assert_not_allowed(&b, "svg file");
    // Other stroke properties still pass.
    assert_clean(
        &with_body("<svg><path d=\"M0 0L1 1\" stroke=\"red\" stroke-width=\"2\" stroke-linecap=\"round\"/></svg>"),
        "plain stroke",
    );
}

// ---------- 7 and 10. image and svg uses, image pixels ----------

fn svg_file() -> Vec<u8> {
    b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"><rect width=\"1\" height=\"1\"/></svg>"
        .to_vec()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v
}

fn gif(w: u16, h: u16) -> Vec<u8> {
    let mut v = b"GIF89a".to_vec();
    v.extend_from_slice(&w.to_le_bytes());
    v.extend_from_slice(&h.to_le_bytes());
    v.extend_from_slice(&[0, 0, 0]);
    v
}

fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let mut v = vec![0xff, 0xd8, 0xff, 0xc0, 0, 11, 8];
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&w.to_be_bytes());
    v.push(3);
    v
}

fn webp(w: u32, h: u32) -> Vec<u8> {
    let mut v = b"RIFF\0\0\0\0WEBPVP8X\n\0\0\0\0\0\0\0".to_vec();
    v.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
    v.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
    v
}

fn imgs(src: &str, n: usize) -> String {
    format!("<img src=\"{src}\" alt=\"x\">").repeat(n)
}

#[test]
fn r90_10_images_are_read_by_header_and_capped_in_pixels() {
    let mpx = 1024 * 1024;
    let page_with = |name: &str, bytes: Vec<u8>| {
        let mut b = with_body(&imgs(&format!("assets/{name}"), 1));
        b.insert(format!("assets/{name}"), bytes);
        b
    };
    // 16 megapixels (4096 x 4096) pass for every format, one more row does not.
    for (name, at, over) in [
        ("a.png", png(4096, 4096), png(4096, 4097)),
        ("a.gif", gif(4096, 4096), gif(4096, 4097)),
        ("a.jpg", jpeg(4096, 4096), jpeg(4096, 4097)),
        ("a.jpeg", jpeg(4096, 4096), jpeg(4097, 4096)),
        ("a.webp", webp(4096, 4096), webp(4096, 4097)),
    ] {
        assert_clean(&page_with(name, at), name);
        let r = assert_blocked(&page_with(name, over), name);
        assert!(
            r.findings.iter().any(|f| f.code == Code::HtmlTooComplex
                && f.file.as_deref() == Some(&format!("assets/{name}"))),
            "{name}: {:#?}",
            r.findings
        );
    }
    // The review's F14: 20,000 x 20,000.
    assert_too_complex(
        &page_with("big.png", png(20_000, 20_000)),
        "400 megapixels",
        "megapixels",
    );
    assert_too_complex(
        &page_with("big.png", png(u32::MAX, u32::MAX)),
        "huge",
        "megapixels",
    );
    // An unreadable header is refused, in every format, empty or cut short.
    for (name, bytes) in [
        ("bad.png", b"not a png".to_vec()),
        ("bad.png", Vec::new()),
        ("bad.png", png(4, 4)[..20].to_vec()),
        ("bad.png", png(0, 4)),
        ("bad.gif", b"GIF89".to_vec()),
        ("bad.jpg", vec![0xff, 0xd8, 0xff, 0xda, 0, 2]),
        ("bad.jpg", b"GIF89a....".to_vec()),
        ("bad.webp", b"RIFF\0\0\0\0WEBPJUNK".to_vec()),
        ("bad.avif", b"\0\0\0\x1cftypavif".to_vec()),
        ("bad.png", gif(5, 5)),
    ] {
        assert_not_allowed(&page_with(name, bytes), name);
    }
    // An image nothing uses is not read.
    let mut b = good();
    b.insert("assets/unused.png", b"not a png".to_vec());
    assert_clean(&b, "unused image");
    // 60 megapixels per page, each use counted. The good page already uses three
    // 1 x 1 images (two in the page, one in its stylesheet).
    let rest = u32::try_from(60 * mpx - 3 * 16 * mpx - 3).unwrap();
    let mut b = good();
    b.insert("assets/a.png", png(4096, 4096));
    b.insert("assets/c.png", png(1, rest));
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            &format!(
                "{}{}</main>",
                imgs("assets/a.png", 3),
                imgs("assets/c.png", 1)
            ),
        )
    });
    assert_clean(&b, "60 megapixels");
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", &format!("{}</main>", imgs("assets/logo.png", 1)))
    });
    assert_too_complex(&b, "60 megapixels and one pixel", "megapixels");
    // The same file four times is 64.
    let mut b = good();
    b.insert("assets/a.png", png(4096, 4096));
    edit(&mut b, "contact.html", |s| {
        s.replace("</main>", &format!("{}</main>", imgs("assets/a.png", 4)))
    });
    assert_too_complex(&b, "four uses of 16", "megapixels");
    edit(&mut b, "contact.html", |s| {
        s.replacen(&imgs("assets/a.png", 1), "", 1)
    });
    assert_clean(&b, "three uses of 16");
    // Uses in css (a style attribute, a linked stylesheet) count as well.
    let mut b = good();
    b.insert("assets/a.png", png(4096, 4096));
    b.insert(
        "assets/pics.css",
        "a{background:url(a.png)}".repeat(4).into_bytes(),
    );
    edit(&mut b, "contact.html", |s| {
        s.replace(
            "</head>",
            "<link rel=\"stylesheet\" href=\"assets/pics.css\"></head>",
        )
    });
    assert_too_complex(&b, "css uses", "megapixels");
    // Another page starts at zero.
    let mut b = good();
    b.insert("assets/a.png", png(4096, 4096));
    for page in ["index.html", "prices.html"] {
        edit(&mut b, page, |s| {
            s.replace("</main>", &format!("{}</main>", imgs("assets/a.png", 3)))
        });
    }
    assert_clean(&b, "48 megapixels on each of two pages");
}

// ---------- 8. shadows ----------

#[test]
fn r90_8_shadow_blur_and_spread_are_at_most_64_px() {
    let ok = |value: &str| {
        for prop in ["box-shadow", "text-shadow"] {
            assert_clean(
                &page_with_css(&format!("p{{{prop}:{value}}}")),
                &format!("{prop}:{value}"),
            );
        }
    };
    let over = |value: &str| {
        for prop in ["box-shadow", "text-shadow"] {
            let css = format!("p{{{prop}:{value}}}");
            for (n, b) in css_in_all_three_places(&css).into_iter().enumerate() {
                assert_too_complex(&b, &format!("place {n}: {css}"), "px");
            }
        }
    };
    ok("0 0 64px red");
    ok("0 0 64.0px red");
    ok("0 0 64px 0 red");
    ok("0 0 4rem red");
    ok("0 0 4em rgba(0, 0, 0, .5)");
    ok("0 0 48pt red");
    ok("1px 2px 3px red");
    ok("red 0 0 64px");
    ok("0 0 0 red");
    ok("0 0 64px rgba(0,0,0,.2),0 0 1px red");
    ok("0 0 6.4e1px red");
    over("0 0 65px red");
    over("0 0 64.1px red");
    over("0 0 4.1rem red");
    over("0 0 4.1em red");
    over("0 0 49pt red");
    over("0 0 3000px red");
    over("0 0 1e2px red");
    over("0 0 1e999px red");
    over("0 0 2in red");
    over("0 0 1px rgba(0, 0, 0, .1),0 0 65px red");
    over("0 0 0 3000px red");
    over("inset 0 0 65px red");
    // Spread (box-shadow's fourth length), negative too.
    assert_clean(
        &page_with_css("p{box-shadow:0 0 1px 64px red}"),
        "spread 64",
    );
    assert_clean(
        &page_with_css("p{box-shadow:0 0 1px -64px red}"),
        "spread -64",
    );
    over_for("box-shadow", "0 0 1px 65px red");
    over_for("box-shadow", "0 0 1px -65px red");
    over_for("box-shadow", "inset 0 0 1px 3000px rgba(0,0,0,.2)");
    // The review's F12.
    over_for(
        "box-shadow",
        "0 0 3000px 3000px rgba(0,0,0,.1),0 0 3000px 3000px rgba(0,0,0,.1),0 0 3000px 3000px rgba(0,0,0,.1),0 0 3000px 3000px rgba(0,0,0,.1)",
    );
    // Units that cannot be converted are refused, and so are functions.
    for value in [
        "0 0 1vw red",
        "0 0 1vh red",
        "0 0 5% red",
        "0 0 1ch red",
        "0 0 1ex red",
        "0 0 calc(1px + 1px) red",
        "0 0 min(1px,2px) red",
        "0 0 clamp(1px,2px,3px) red",
        "0 0 1px 1vw red",
        "0 0 5 red",
        "0 0 1foo red",
    ] {
        for prop in ["box-shadow", "text-shadow"] {
            assert_not_allowed(
                &page_with_css(&format!("p{{{prop}:{value}}}")),
                &format!("{prop}:{value}"),
            );
        }
    }
    // Offsets are not capped (they move the shadow, they do not grow it).
    ok("3000px 3000px 1px red");
    ok("none");
    // Four layers still the most.
    assert_not_allowed(
        &page_with_css("p{box-shadow:0 0 1px red,0 0 1px red,0 0 1px red,0 0 1px red,0 0 1px red}"),
        "5 layers",
    );
}

fn over_for(prop: &str, value: &str) {
    let css = format!("p{{{prop}:{value}}}");
    for (n, b) in css_in_all_three_places(&css).into_iter().enumerate() {
        assert_too_complex(&b, &format!("place {n}: {css}"), "px");
    }
}

// ---------- 9. keyframes and transitions ----------

#[test]
fn r90_9_keyframes_animate_only_transform_and_opacity() {
    assert_clean(
        &page_with_css("@keyframes k{from{opacity:0;transform:scale(.9)}50%{opacity:.5}to{opacity:1;transform:none}}p{animation:k 1s}"),
        "transform and opacity",
    );
    assert_clean(
        &page_with_css("@-webkit-keyframes k{from{opacity:0}to{opacity:1}}"),
        "webkit keyframes",
    );
    assert_clean(
        &page_with_css("@media (min-width:600px){@keyframes k{from{opacity:0}to{opacity:1}}}"),
        "keyframes in a media rule",
    );
    // After the block the ordinary rules are free again.
    assert_clean(
        &page_with_css("@keyframes k{from{opacity:0}to{opacity:1}}p{width:1px;margin:0}@keyframes j{to{opacity:1}}q{padding:0}"),
        "rules after keyframes",
    );
    for css in [
        "@keyframes k{from{width:1px}to{width:2px}}",
        "@keyframes k{from{opacity:0;margin-left:1px}}",
        "@keyframes k{from{font-size:1px}}",
        "@keyframes k{from{padding-left:1px}}",
        "@KEYFRAMES k{from{width:1px}}",
        "@-WEBKIT-keyframes k{from{width:1px}}",
        "@keyframes k{from{opacity:0}to{animation-timing-function:ease}}",
        "@keyframes k{from{--x:1}}",
        "@keyframes k{from{opacity:0}to{WIDTH:2px}}",
        "@keyframes k{from{opacity:0}to{opacity:1;width:2px}}",
        "@keyframes k{from{opacity:0;}to{color:red}}",
        "@media (min-width:1px){@keyframes k{from{width:1px}}}",
        "@keyframes k{0%{opacity:0}100%{width:1px}}",
        "@keyframes k{from{opacity:0}}@keyframes j{to{height:1px}}",
        "@keyframes k{from{opacity:1 !important;width:1px !important}}",
        // Nested blocks and odd cut points stay inside the keyframes.
        "@keyframes k{from{opacity:0}to{opacity:1}x{y{width:1px}}}",
        "@keyframes k{from{content:\"}\";width:1px}}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
    // Brackets that could hide the end of a block are refused.
    for css in [
        "@keyframes k{from{margin:(}} ) ; width:1px }",
        "@keyframes k{from{opacity:(;)}}",
        "@keyframes k{from{opacity:0}}) a{width:1px}",
        "p{margin:(1px}",
        "p{margin:[1px)}",
        "p{margin:(1px",
        "p{transform:translate(1px;2px)}",
        "p{transform:translate(1px}2px)}",
        "p{margin:(}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
}

#[test]
fn r90_9_transitions_name_only_transform_and_opacity() {
    for css in [
        "p{transition-property:transform}",
        "p{transition-property:opacity}",
        "p{transition-property:transform,opacity}",
        "p{transition-property:TRANSFORM , Opacity}",
        "p{transition-property:none}",
        "p{transition-property:color}",
        "p{transition-property:background-color}",
        "p{transition-property:border-color,outline-color,text-decoration-color}",
        "p{transition-property:border-top-color,border-right-color,border-bottom-color,border-left-color}",
        "p{transition-property:fill,stroke}",
        "p{transition-property:COLOR , Background-Color}",
        "p{transition:color .2s}",
        "p{transition:color .2s ease}",
        "p{transition:background-color .2s}",
        "p{transition:background-color .2s, transform .3s}",
        "p{transition:border-left-color .2s,fill .2s,stroke .2s}",
        "p{transition:text-decoration-color 1s}",
        "p{transition-property:opacity !important}",
        "p{transition:transform .2s ease,opacity .2s}",
        "p{transition:opacity .2s cubic-bezier(.1,.2,.3,.4)}",
        "p{transition:.2s ease opacity}",
        "p{transition:opacity 1s steps(4, end) .5s}",
        "p{transition:none}",
        "p{transition:transform 1s linear 0s,opacity 1s}",
    ] {
        assert_clean(&page_with_css(css), css);
        assert_clean(&with_css_file(css), css);
    }
    for css in [
        "p{transition-property:all}",
        "p{transition-property:ALL}",
        "p{transition-property:width}",
        "p{transition-property:background}",
        "p{transition-property:border}",
        "p{transition-property:border-width}",
        "p{transition-property:outline}",
        "p{transition-property:color,width}",
        "p{transition-property:stroke-width}",
        "p{transition-property:text-decoration}",
        "p{transition:width .2s}",
        "p{transition:background .2s}",
        "p{transition:color .2s,width .2s}",
        "p{transition:all .2s}",
        "p{transition:color .2s,all .2s}",
        "p{transition-property:transform,width}",
        "p{transition-property:var(--p)}",
        "p{transition-property:transform,all}",
        "p{transition-property:inherit}",
        "p{transition-property:-webkit-transform}",
        "p{transition:all .2s}",
        "p{transition:.2s}",
        "p{transition:background .2s ease,opacity .2s}",
        "p{transition:opacity .2s,width .2s}",
        "p{transition:width .2s cubic-bezier(.1,.2,.3,.4)}",
        "p{transition:1s ease}",
        "p{transition:var(--t)}",
        "p{transition:all}",
        "p{transition:inherit}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
}

// ---------- the allow-list additions ----------

#[test]
fn r90_the_added_properties_pass_and_columns_still_do_not() {
    for css in [
        ".a{display:flex;column-gap:8px;row-gap:4px}",
        ".a{display:grid;column-gap:1rem}",
        ".a{display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:3;line-clamp:3;overflow:hidden}",
        ".a{text-wrap:balance}.b{text-wrap:pretty}",
        ".a{font-variant-numeric:tabular-nums}",
        ".a{inline-size:10rem;block-size:2rem;min-inline-size:1px;max-inline-size:2px;min-block-size:1px;max-block-size:2px}",
        ".a{margin-inline:1px;margin-block:1px;margin-inline-start:1px;margin-block-end:1px}",
        ".a{padding-inline:1px;padding-block:1px;padding-inline-end:1px;padding-block-start:1px}",
        ".a{inset:0;inset-inline:1px;inset-block:1px;inset-inline-start:0;inset-block-end:0}",
        ".a{border-inline:1px solid red;border-block:1px solid red;border-inline-start:1px solid red;border-inline-end:1px solid red;border-block-start:1px solid red;border-block-end:1px solid red}",
        ".a{border-inline-color:red;border-inline-style:solid;border-inline-width:1px;border-block-color:red;border-block-style:solid;border-block-width:1px}",
        ".a{border-inline-start-color:red;border-inline-start-style:solid;border-inline-start-width:1px;border-block-end-width:1px}",
        ".a{border-start-start-radius:1px;border-start-end-radius:1px;border-end-start-radius:1px;border-end-end-radius:1px}",
        ".a{scroll-snap-type:x mandatory;scroll-snap-align:start;scroll-snap-stop:always}",
    ] {
        assert_clean(&page_with_css(css), css);
        assert_clean(&with_css_file(css), css);
    }
    assert_clean(
        &with_body("<p style=\"column-gap:1px;text-wrap:balance\">a</p>"),
        "style attribute",
    );
    for css in [
        ".a{columns:2}",
        ".a{columns:2;column-gap:1px}",
        ".a{column-count:2}",
        ".a{column-width:10px}",
        ".a{column-fill:auto}",
        ".a{column-rule:1px solid red}",
        ".a{column-rule-width:1px}",
        ".a{column-span:all}",
        ".a{-webkit-columns:2}",
        ".a{stroke-dasharray:1}",
        ".a{filter:blur(1px)}",
        ".a{scroll-margin:1px}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
}

// ---------- brackets ----------

#[test]
fn r90_css_brackets_balance_and_nest_at_most_32_deep() {
    assert_clean(
        &page_with_css(
            "@media (min-width:600px) and (max-width:900px){a[href^=\"tel:\"]{color:red}}",
        ),
        "ordinary brackets",
    );
    assert_clean(
        &page_with_css("p::after{content:\"(\"}p::before{content:']'}"),
        "in strings",
    );
    assert_clean(
        &page_with_css("p{transform:translate(calc(1px + (2px * 3)),1px)}"),
        "nested functions",
    );
    let nested = |n: usize| format!("p{{transform:{}{}}}", "(".repeat(n), ")".repeat(n));
    assert_clean(&page_with_css(&nested(32)), "32 deep");
    assert_not_allowed(&page_with_css(&nested(33)), "33 deep");
    let blocks = |n: usize| format!("{}{}", "p{".repeat(n), "}".repeat(n));
    assert_clean(&page_with_css(&blocks(32)), "32 blocks");
    assert_not_allowed(&page_with_css(&blocks(33)), "33 blocks");
    assert_not_allowed(&page_with_css(&"[".repeat(100_000)), "100,000 brackets");
}

// ---------- the timing of the css scans ----------

#[test]
fn r90_the_css_scans_are_fast_on_the_worst_inputs() {
    // The R87 bound is 1 s CPU in a release build. A debug build is far slower
    // per byte, so a debug run only checks for a runaway (30 s).
    let bound = if cfg!(debug_assertions) { 30.0 } else { 1.0 };
    let units = [
        "a:b;",
        "a{b:c}",
        "{",
        "}",
        ";",
        ":",
        "@",
        "@x ",
        "(",
        "'",
        "\"",
        "font-family:a,b,c,d,e,f,g,h;",
        "filter:blur(1px);",
        "color:red;",
        "box-shadow:0 0,0 0,0 0,0 0,0 0;",
        "box-shadow:0 0 1px red;",
        "transition:opacity 1s,width 1s;",
        "@keyframes k{from{opacity:0}}",
        "content:\"x\";",
    ];
    for unit in units {
        // 8 MiB of css: over the 200 KB bundle cap, cut off unread.
        let big = unit.repeat((8 * 1024 * 1024 - 1_000) / unit.len());
        let started = Clock::start();
        let r = run(&with_css_file(&big));
        let took = started.elapsed();
        assert!(
            r.has(Code::HtmlTooComplex),
            "{unit}: {:#?}",
            &r.findings[..r.findings.len().min(3)]
        );
        assert!(took < bound, "8 MiB of {unit}: {took}s");
        // 199 KB of css: read in full.
        let near = unit.repeat(199_000 / unit.len());
        let started = Clock::start();
        let r = run(&with_css_file(&near));
        let took = started.elapsed();
        assert!(
            !r.has(Code::HtmlTooComplex),
            "{unit}: {:#?}",
            &r.findings[..r.findings.len().min(3)]
        );
        assert!(took < bound, "199 KB of {unit}: {took}s");
        // The verdict: units that are valid css on their own pass.
        let valid = matches!(
            unit,
            "}" | ";"
                | "'"
                | "\""
                | "color:red;"
                | "content:\"x\";"
                | "font-family:a,b,c,d,e,f,g,h;"
                | "box-shadow:0 0 1px red;"
                | "@keyframes k{from{opacity:0}}"
        );
        let blocked = r.has_blocking();
        // Many distinct-looking families cannot happen here: the same names repeat.
        assert_eq!(
            blocked,
            !valid,
            "{unit}: {:#?}",
            &r.findings[..r.findings.len().min(3)]
        );
    }
    // Many style attributes: every one is scanned, the total is capped.
    let attrs = "<i style=\"color:red;filter:x\"></i>".repeat(4_900);
    let started = Clock::start();
    let r = run(&with_body(&attrs));
    assert!(r.has_blocking());
    assert!(started.elapsed() < bound);
}

// ===========================================================================
// P3-T04b fix round 2 (R93): caps must not be dodgeable
// ===========================================================================

// ---------- 1. the font shorthand family is everything after the size ----------

#[test]
fn r93_1_the_font_shorthand_family_is_everything_after_the_size() {
    let words = [
        "bold",
        "small",
        "large",
        "x-large",
        "xx-large",
        "italic",
        "normal",
        "bolder",
        "lighter",
        "oblique",
        "condensed",
        "expanded",
        "medium",
        "smaller",
        "larger",
        "small-caps",
        "xxx-large",
    ];
    let rules = |n: usize| {
        (0..n)
            .map(|i| format!("p{{font:12px {} Foo}}", words[i]))
            .collect::<String>()
    };
    assert_clean(&with_css_file(&rules(16)), "16 families");
    assert_too_complex(&with_css_file(&rules(17)), "17 families", "font families");
    // The review's dodge: keyword-looking words in front of one name.
    let mut combos = String::new();
    for a in 0..3 {
        for b in 0..3 {
            for c in 0..3 {
                combos.push_str(&format!(
                    "p{{font:12px {} {} {} Foo}}",
                    words[a],
                    words[b + 3],
                    words[c + 6]
                ));
            }
        }
    }
    assert_too_complex(
        &with_css_file(&combos),
        "27 keyword combinations",
        "font families",
    );
    // Every comma separated name counts, keyword-looking or not, against 8.
    assert_clean(
        &page_with_css("p{font:12px bold small a,b,c,d,e,f,g,h}"),
        "8 names",
    );
    assert_too_complex(
        &page_with_css("p{font:12px bold small a,b,c,d,e,f,g,h,i}"),
        "9 names",
        "names",
    );
    // A line height in any spelling is not part of the family, and a weight, a
    // style or a size keyword in front of the size is not either.
    let same = [
        "12px/1.5 Foo",
        "12px / 1.5 Foo",
        "12px /1.5 Foo",
        "12px/ 1.5 Foo",
        "bold 12px/1.5 Foo",
        "600 1.2em Foo",
        "italic small-caps 700 large/1.2 Foo",
        "oblique 10deg 12px Foo",
        "50% Foo",
        "clamp(1rem,2vw,3rem)/1.5 Foo",
    ];
    let same_css: String = same.iter().map(|f| format!("p{{font:{f}}}")).collect();
    let others = |from: usize, to: usize| format!("q{{font-family:{}}}", list("n", from, to));
    let fifteen = format!("{same_css}{}{}", others(0, 8), others(8, 15));
    assert_clean(&with_css_file(&fifteen), "Foo once and 15 others");
    let sixteen = format!("{fifteen}r{{font-family:n15}}");
    assert_too_complex(
        &with_css_file(&sixteen),
        "Foo once and 16 others",
        "font families",
    );
    // `bold small Foo` is another family than `Foo`.
    let both = format!(
        "p{{font:12px Foo}}p{{font:12px bold Foo}}{}{}",
        others(0, 8),
        others(8, 15)
    );
    assert_too_complex(&with_css_file(&both), "Foo and bold Foo", "font families");
}

// ---------- 2. title text and head elements ----------

const TITLE: &str = "<title>Home | Sunrise Tyres</title>";

fn with_title(text: &str) -> Bundle {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(TITLE, &format!("<title>Sunrise Tyres {text}</title>"))
    });
    b
}

#[test]
fn r93_2_title_text_counts_toward_the_visible_text_cap() {
    // "SunriseTyres" keeps the business name in the title.
    let room = 100_000 - 12 - base_text(&index_html().replace("Home | Sunrise Tyres", ""));
    let even = room - room % 2;
    assert_clean(&with_title(&"a".repeat(room)), "title at the limit");
    assert_too_complex(
        &with_title(&"a".repeat(room + 1)),
        "title one over",
        "visible text",
    );
    // After character references are decoded (an alef is 2 bytes).
    assert_clean(
        &with_title(&"&#1488;".repeat(even / 2)),
        "entities at the limit",
    );
    assert_too_complex(
        &with_title(&"&#1488;".repeat(even / 2 + 1)),
        "entities one over",
        "visible text",
    );
    // Title and body together.
    let mut b = with_title(&"a".repeat(room - 10));
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<p>aaaaaaaaaa</p></main>")
    });
    assert_clean(&b, "title and body at the limit");
    edit(&mut b, "index.html", |s| {
        s.replace("<p>aaaaaaaaaa</p>", "<p>aaaaaaaaaaa</p>")
    });
    assert_too_complex(&b, "title and body one over", "visible text");
    // The review's N1: a 4 MiB title.
    assert_too_complex(
        &with_title(&"word ".repeat(800_000)),
        "4 MiB title",
        "visible text",
    );
}

#[test]
fn r93_2_display_is_refused_on_head_elements() {
    for css in [
        "title{display:block}",
        "head,title{display:block;text-align:justify}",
        "head{display:block}",
        "meta{display:block}",
        "link{display:block}",
        "style{display:block}",
        "script{display:block}",
        "HEAD{display:block}",
        "html > head{display:block}",
        "html head title{display:block}",
        "body,title{display:block}",
        "a,\ntitle{display:block}",
        "title::before{display:block}",
        ":is(title){display:block}",
        "title{ DISPLAY : block !important }",
        "@media (min-width:1px){title{display:block}}",
        "title{color:red;display:flex}",
        "head{display:contents}",
        "meta[name]{display:block}",
    ] {
        for (n, b) in [page_with_css(css), with_css_file(css)]
            .into_iter()
            .enumerate()
        {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
    for css in [
        ".title{display:block}",
        "#head{display:block}",
        "a[title]{display:block}",
        "[title]{display:block}",
        "a:link{display:block}",
        ".link,.meta{display:flex}",
        "header{display:flex}",
        ".styled{display:block}",
        "title{color:red}",
        "head{margin:0}",
        "main{display:grid}",
        "@keyframes title{from{opacity:0}}",
    ] {
        assert_clean(&page_with_css(css), css);
        assert_clean(&with_css_file(css), css);
    }
    // A style attribute on a head element is refused whatever it holds.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("<title>", "<title style=\"display:block\">")
    });
    assert_not_allowed(&b, "style on title");
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            "<link rel=\"icon\" href=\"assets/logo.png\" style=\"color:red\"></head>",
        )
    });
    assert_not_allowed(&b, "style on link");
}

// ---------- 3. attribute text and attr() ----------

#[test]
fn r93_3_attribute_text_counts_toward_the_visible_text_cap() {
    let room = 100_000 - base_text(&index_html());
    let img = |alt: &str| format!("<img src=\"assets/logo.png\" alt=\"{alt}\">");
    assert_clean(&with_body(&img(&"a".repeat(room))), "alt at the limit");
    assert_too_complex(
        &with_body(&img(&"a".repeat(room + 1))),
        "alt one over",
        "visible text",
    );
    assert_too_complex(
        &with_body(&format!(
            "<img src=\"assets/logo.png\" ALT=\"{}\">",
            "a".repeat(room + 1)
        )),
        "ALT one over",
        "visible text",
    );
    for attr in ["title", "aria-label", "aria-description"] {
        let page = |n: usize| format!("<p {attr}=\"{}\">x</p>", "a".repeat(n));
        assert_clean(&with_body(&page(room - 1)), attr);
        assert_too_complex(
            &with_body(&page(room)),
            &format!("{attr} one over"),
            "visible text",
        );
    }
    let li = |n: usize| format!("<ul><li value=\"{}\">x</li></ul>", "a".repeat(n));
    assert_too_complex(&with_body(&li(room)), "value one over", "visible text");
    assert_too_complex(
        &with_body(&format!("<p placeholder=\"{}\">x</p>", "a".repeat(room))),
        "placeholder one over",
        "visible text",
    );
    // After character references are decoded.
    assert_too_complex(
        &with_body(&format!("<p title=\"{}\">x</p>", "&amp;".repeat(room))),
        "entities in an attribute",
        "visible text",
    );
    // Summed with text nodes and across attributes.
    let split = format!(
        "{}<p>{}</p>",
        img(&"a".repeat(room / 2)),
        "a".repeat(room - room / 2 + 1)
    );
    assert_too_complex(&with_body(&split), "alt and text", "visible text");
    assert_clean(
        &with_body(&format!(
            "{}<p>{}</p>",
            img(&"a".repeat(room / 2)),
            "a".repeat(room - room / 2 - 1)
        )),
        "alt and text at the limit",
    );
    // The review's N2: seven images with 990,000 bytes of alt.
    let seven: String = (0..7).map(|_| img(&"x".repeat(990_000))).collect();
    assert_too_complex(&with_body(&seven), "seven big alts", "visible text");
    // White space is still free.
    assert_clean(&with_body(&img(&" ".repeat(200_000))), "white space alt");
}

#[test]
fn r93_3_content_may_not_use_attr() {
    for css in [
        "p::before{content:attr(data-x)}",
        "p::before{content:attr(alt)}",
        "p::before{content:ATTR(title)}",
        "p::before{content:\"a\" attr(title) \"b\"}",
        "p::before{content:attr(data-x) !important}",
    ] {
        for (n, b) in css_in_all_three_places(css).into_iter().enumerate() {
            assert_not_allowed(&b, &format!("place {n}: {css}"));
        }
    }
    assert_clean(
        &page_with_css("p::before{content:\"attr\"}"),
        "the word in a string",
    );
}

// ---------- 4. svg files are used through img, svg image and icon links ----------

fn x_svg_bundle(body: &str) -> Bundle {
    let mut b = with_body(body);
    b.insert("assets/x.svg", svg_file());
    b
}

#[test]
fn r93_4_an_svg_file_may_not_be_used_by_css() {
    let mut cases: Vec<(String, Bundle)> = Vec::new();
    for css in [
        "a{background:url(assets/x.svg)}",
        "a{background-image:url('assets/x.svg')}",
        "a{background:URL( \"assets/x.svg\" )}",
        "a{background:image-set('assets/x.svg' 1x)}",
        "a{background:image-set(url(assets/x.svg) 1x)}",
        "a{background:src('assets/x.svg')}",
        "@font-face{font-family:F;src:url(assets/x.svg)}",
    ] {
        let mut b = x_svg_bundle("");
        edit(&mut b, "index.html", |s| {
            s.replace("</head>", &format!("<style>{css}</style></head>"))
        });
        cases.push((css.to_string(), b));
    }
    cases.push((
        "style attribute".to_string(),
        x_svg_bundle("<i style=\"background:url(assets/x.svg)\"></i>"),
    ));
    let mut b = x_svg_bundle("");
    edit(&mut b, "assets/style.css", |s| {
        format!("{s}\na{{background:url(x.svg)}}\n")
    });
    cases.push(("css file".to_string(), b));
    let mut b = x_svg_bundle("");
    edit(&mut b, "assets/style.css", |s| {
        format!("{s}\na{{background:url(x.svg?v=2)}}\n")
    });
    cases.push(("css file with a query".to_string(), b));
    for (what, b) in cases {
        let r = assert_blocked(&b, &what);
        assert!(
            r.findings.iter().any(|f| f.code == Code::HtmlNotAllowed
                && f.detail.contains("svg file may only be used")),
            "{what}: {:#?}",
            r.findings
        );
    }
    // A png in css is still fine, an svg through an img is fine.
    assert_clean(
        &page_with_css("a{background:url(assets/logo.png)}"),
        "png in css",
    );
    assert_clean(&x_svg_bundle(&imgs("assets/x.svg", 1)), "svg through img");
}

#[test]
fn r93_4_svg_uses_are_summed_over_every_svg_file_on_the_page() {
    let several = |n_files: usize, uses_each: usize| {
        let mut b = good();
        let body: String = (0..n_files)
            .map(|i| imgs(&format!("assets/s{i}.svg"), uses_each))
            .collect();
        for i in 0..n_files {
            b.insert(format!("assets/s{i}.svg"), svg_file());
        }
        edit(&mut b, "index.html", |s| {
            s.replace("</main>", &format!("{body}</main>"))
        });
        b
    };
    assert_clean(&several(1, 20), "20 uses of one file");
    assert_too_complex(&several(1, 21), "21 uses of one file", "svg files are used");
    assert_clean(&several(20, 1), "20 files used once");
    assert_too_complex(&several(21, 1), "21 files used once", "svg files are used");
    assert_clean(&several(2, 10), "2 files, 10 uses each");
    assert_too_complex(
        &several(2, 11),
        "2 files, 11 uses each",
        "svg files are used",
    );
    // The review's N4: 100 copies, each used 20 times.
    assert_too_complex(&several(100, 20), "100 copies", "svg files are used");
    // srcset entries and icon links count once each (svg image elements are
    // not allowed at all since R87).
    let srcset =
        "<img src=\"assets/logo.png\" alt=\"x\" srcset=\"assets/s0.svg 1x, assets/s1.svg 2x\">";
    let mut b = several(2, 0);
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", &format!("{}</main>", srcset.repeat(10)))
    });
    assert_clean(&b, "20 srcset entries");
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", &format!("{srcset}</main>"))
    });
    assert_too_complex(&b, "22 srcset entries", "svg files are used");
    let mut b = several(1, 19);
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            "<link rel=\"icon\" href=\"assets/s0.svg\"></head>",
        )
    });
    assert_clean(&b, "19 img and an icon");
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", &format!("{}</main>", imgs("assets/s0.svg", 1)))
    });
    assert_too_complex(&b, "19 img, an icon and one more img", "svg files are used");
    // Each page has its own count.
    let mut b = good();
    b.insert("assets/s0.svg", svg_file());
    for page in ["index.html", "prices.html", "contact.html"] {
        edit(&mut b, page, |s| {
            s.replace("</main>", &format!("{}</main>", imgs("assets/s0.svg", 20)))
        });
    }
    assert_clean(&b, "20 uses on each of three pages");
}

// ---------- 5. the drawn size of a gif, an apng and a webp ----------

/// A gif with a logical screen and one frame per entry (left, top, width, height).
fn gif_frames(sw: u16, sh: u16, frames: &[(u16, u16, u16, u16)]) -> Vec<u8> {
    let mut v = b"GIF89a".to_vec();
    v.extend_from_slice(&sw.to_le_bytes());
    v.extend_from_slice(&sh.to_le_bytes());
    v.extend_from_slice(&[0, 0, 0]);
    for (l, t, w, h) in frames {
        v.push(0x2c);
        for n in [l, t, w, h] {
            v.extend_from_slice(&n.to_le_bytes());
        }
        v.extend_from_slice(&[0, 2, 1, 0xaa, 0]);
    }
    v.push(0x3b);
    v
}

fn apng(w: u32, h: u32, frames: &[(u32, u32, u32, u32)]) -> Vec<u8> {
    let chunk = |kind: &[u8; 4], data: &[u8]| {
        let mut v = u32::try_from(data.len()).unwrap().to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(data);
        v.extend_from_slice(&[0; 4]);
        v
    };
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend(chunk(b"IHDR", &ihdr));
    for (fw, fh, x, y) in frames {
        let mut d = 0u32.to_be_bytes().to_vec();
        for n in [fw, fh, x, y] {
            d.extend_from_slice(&n.to_be_bytes());
        }
        d.extend_from_slice(&[0; 5]);
        v.extend(chunk(b"fcTL", &d));
    }
    v.extend(chunk(b"IEND", &[]));
    v
}

/// A webp with a canvas and one lossless bitstream of its own size.
fn webp_canvas(cw: u32, ch: u32, bw: u32, bh: u32) -> Vec<u8> {
    let mut v = webp(cw, ch);
    v.extend_from_slice(b"VP8L\x05\0\0\0\x2f");
    v.extend_from_slice(&((bw - 1) | ((bh - 1) << 14)).to_le_bytes());
    v.push(0);
    v
}

#[test]
fn r93_5_a_gif_frame_is_judged_at_its_own_size() {
    let page_with = |bytes: Vec<u8>| {
        let mut b = with_body(&imgs("assets/a.gif", 1));
        b.insert("assets/a.gif", bytes);
        b
    };
    // The review's N5: a 1 x 1 screen with a 20,000 x 20,000 frame.
    let r = assert_blocked(
        &page_with(gif_frames(1, 1, &[(0, 0, 20_000, 20_000)])),
        "dodge",
    );
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("gif frame")),
        "{:#?}",
        r.findings
    );
    assert_clean(
        &page_with(gif_frames(10, 20, &[(0, 0, 10, 20)])),
        "frame as big as the screen",
    );
    assert_clean(
        &page_with(gif_frames(
            10,
            20,
            &[(0, 0, 10, 20), (3, 4, 5, 5), (0, 0, 1, 1)],
        )),
        "frames inside the screen",
    );
    for frame in [
        (0, 0, 11, 20),
        (0, 0, 10, 21),
        (1, 0, 10, 20),
        (0, 1, 10, 20),
        (9, 0, 2, 1),
        (65_535, 65_535, 1, 1),
    ] {
        assert_not_allowed(
            &page_with(gif_frames(10, 20, &[(0, 0, 1, 1), (0, 0, 1, 1), frame])),
            &format!("{frame:?}"),
        );
    }
    // 16 megapixels: the screen is still judged.
    assert_clean(
        &page_with(gif_frames(4096, 4096, &[(0, 0, 4096, 4096)])),
        "16 megapixels",
    );
    assert_too_complex(
        &page_with(gif_frames(4097, 4096, &[(0, 0, 4097, 4096)])),
        "one column over",
        "megapixels",
    );
    // A cut file and a stray byte.
    let mut cut = gif_frames(10, 20, &[(0, 0, 10, 20)]);
    cut.truncate(cut.len() - 6);
    assert_clean(&page_with(cut), "a file cut in the data");
    let mut junk = gif_frames(10, 20, &[]);
    junk.insert(13, 0x99);
    assert_not_allowed(&page_with(junk), "an unknown block");
}

#[test]
fn r93_5_an_apng_frame_and_a_webp_bitstream_are_judged_against_the_canvas() {
    let png_with = |bytes: Vec<u8>| {
        let mut b = with_body(&imgs("assets/a.png", 1));
        b.insert("assets/a.png", bytes);
        b
    };
    assert_clean(
        &png_with(apng(100, 50, &[(100, 50, 0, 0), (10, 10, 90, 40)])),
        "frames inside",
    );
    for frame in [
        (101, 50, 0, 0),
        (100, 51, 0, 0),
        (10, 10, 91, 0),
        (10, 10, 0, 41),
        (20_000, 20_000, 0, 0),
    ] {
        let r = assert_blocked(&png_with(apng(100, 50, &[frame])), &format!("{frame:?}"));
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("apng")),
            "{frame:?}: {:#?}",
            r.findings
        );
    }
    let webp_with = |bytes: Vec<u8>| {
        let mut b = with_body(&imgs("assets/a.webp", 1));
        b.insert("assets/a.webp", bytes);
        b
    };
    assert_clean(
        &webp_with(webp_canvas(100, 100, 100, 100)),
        "bitstream as big as the canvas",
    );
    assert_clean(
        &webp_with(webp_canvas(100, 100, 50, 50)),
        "bitstream inside the canvas",
    );
    for (bw, bh) in [(101, 100), (100, 101), (16_000, 16_000)] {
        let r = assert_blocked(
            &webp_with(webp_canvas(100, 100, bw, bh)),
            &format!("{bw} x {bh}"),
        );
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("webp")),
            "{bw} x {bh}: {:#?}",
            r.findings
        );
    }
}

// ---------- 6. css per page and per bundle ----------

/// The good bundle with `extra` more pages (copies of the contact page), each
/// holding `style` as a style element.
fn site_with_pages(extra: usize, style: &str) -> Bundle {
    let mut b = good();
    let contact = String::from_utf8(b.get("contact.html").unwrap().to_vec()).unwrap();
    for i in 0..extra {
        b.insert(format!("page{i}.html"), contact.clone().into_bytes());
    }
    let names: Vec<String> = b
        .names()
        .filter(|n| n.ends_with(".html"))
        .map(str::to_string)
        .collect();
    for name in names {
        edit(&mut b, &name, |s| {
            s.replace("</head>", &format!("<style>{style}</style></head>"))
        });
    }
    b
}

#[test]
fn r93_6_css_is_capped_per_page_and_the_checker_reads_at_most_1_mib() {
    let original = good().get("assets/style.css").unwrap().len();
    // A page counts its own css and every linked css file once.
    let room = 200_000 - original - 2;
    assert_clean(&with_css_file(&" ".repeat(room)), "file at the limit");
    assert_too_complex(
        &with_css_file(&" ".repeat(room + 1)),
        "file one over",
        "bytes of css",
    );
    let half = 100_000;
    assert_clean(
        &two_places(&" ".repeat(half), &" ".repeat(room - half)),
        "element and file at the limit",
    );
    let over = two_places(&" ".repeat(half + 1), &" ".repeat(room - half));
    let r = assert_blocked(&over, "element and file one over");
    assert!(
        r.findings.iter().any(|f| f.code == Code::HtmlTooComplex
            && f.file.as_deref() == Some("index.html")
            && f.detail.contains("bytes of css")),
        "{:#?}",
        r.findings
    );
    // Style attributes count too.
    let attrs = "<p style=\"color:red;color:red;color:red;color:red;\">a</p>".repeat(2_000);
    assert_clean(&with_body(&attrs), "80 KB of attributes");
    let mut b = with_body(&attrs);
    edit(&mut b, "assets/style.css", |s| {
        format!("{s}{}", " ".repeat(125_000))
    });
    assert_too_complex(&b, "attributes and file over", "bytes of css");
    // The ordinary site: 8 pages, 20 KB of inline css on every one.
    let rule = "section p.note>a:hover{color:#2a2a30;margin:0 auto;padding:4px 8px}\n";
    let style = rule.repeat(20_000 / rule.len());
    assert_clean(
        &site_with_pages(4, &style),
        "8 pages with 20 KB of inline css",
    );
    // Another page starts at zero: 190 KB on each of 5 pages is 950 KB.
    let big = " ".repeat(190_000);
    assert_clean(&site_with_pages(1, &big), "5 pages with 190 KB each");
    // The bundle cap: 1 MiB of css in all.
    let r = assert_blocked(&site_with_pages(2, &big), "6 pages with 190 KB each");
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("1048576 bytes")),
        "{:#?}",
        r.findings
    );
    // The review's F7 shape, a huge selector list, is cut off.
    let rules: String = (0..20_000)
        .map(|i| format!("div:nth-child({i}n+1) > span:not(.a{i}) + i{{color:red}}"))
        .collect();
    assert_too_complex(
        &with_css_file(&rules),
        "20000 selector rules",
        "bytes of css",
    );
}

// ===========================================================================
// P3-T04b fix round 3 (last round under R93)
// ===========================================================================

// ---------- N6: family names are counted by their exact spelling ----------

#[test]
fn r93_n6_family_spelling_variants_each_count() {
    // The review's (a): one name with 1 to 100 inner spaces.
    let spaced: String = (1..=20)
        .map(|n| format!("p{{font-family:\"F0{}Z\"}}", " ".repeat(n)))
        .collect();
    assert_too_complex(
        &with_css_file(&spaced),
        "20 space variants",
        "font families",
    );
    // The review's (b): case variants of one name.
    let cased: String = (0..20)
        .map(|n| {
            let mut name: Vec<char> = "abcdefghijk".chars().collect();
            name[n % 11] = name[n % 11].to_ascii_uppercase();
            if n >= 11 {
                name[(n + 3) % 11] = name[(n + 3) % 11].to_ascii_uppercase();
            }
            format!("p{{font-family:{}}}", name.into_iter().collect::<String>())
        })
        .collect();
    assert_too_complex(&with_css_file(&cased), "20 case variants", "font families");
    // The same through the shorthand and unquoted.
    let short: String = (1..=20)
        .map(|n| format!("p{{font:12px \"F0{}Z\"}}", " ".repeat(n)))
        .collect();
    assert_too_complex(
        &with_css_file(&short),
        "shorthand variants",
        "font families",
    );
    // At the limit: 16 spellings of one name are 16 families, the 17th is over.
    let sixteen: String = (1..=16)
        .map(|n| format!("p{{font-family:\"A{}B\"}}", " ".repeat(n)))
        .collect();
    assert_clean(&with_css_file(&sixteen), "16 spellings");
    assert_too_complex(
        &with_css_file(&format!("{sixteen}p{{font-family:a}}")),
        "17 spellings",
        "font families",
    );
    // Quotes are not part of the name: the same spelling counts once.
    let quoted = "p{font-family:Open Sans}p{font-family:\"Open Sans\"}p{font-family:'Open Sans'}";
    assert_clean(
        &with_css_file(&format!(
            "{quoted}{}",
            (0..15)
                .map(|i| format!("q{{font-family:n{i}}}"))
                .collect::<String>()
        )),
        "one spelling, 3 quotings, plus 15 others",
    );
    // Generic keywords are free only in their plain form.
    let plain = "p{font-family:serif,sans-serif,monospace,system-ui,cursive,fantasy}";
    let others = |n: usize| {
        (0..n)
            .map(|i| format!("q{{font-family:n{i}}}"))
            .collect::<String>()
    };
    assert_clean(
        &with_css_file(&format!("{plain}{}", others(16))),
        "plain generics are free",
    );
    for variant in [
        "Serif",
        "SERIF",
        "\"serif\"",
        "'serif'",
        "Sans-Serif",
        "\"sans-serif\"",
    ] {
        assert_too_complex(
            &with_css_file(&format!("p{{font-family:{variant}}}{}", others(16))),
            variant,
            "font families",
        );
    }
}

// ---------- N7: stylesheet links ----------

fn link_n_times(hrefs: &[String]) -> Bundle {
    let mut b = good();
    let links: String = hrefs
        .iter()
        .map(|h| format!("<link rel=\"stylesheet\" href=\"{h}\">"))
        .collect();
    edit(&mut b, "index.html", |s| {
        s.replace("</head>", &format!("{links}</head>"))
    });
    b
}

#[test]
fn r93_n7_stylesheet_links_carry_no_query_and_are_counted_per_link() {
    // The review's shape: 300 links with distinct query strings.
    let hrefs: Vec<String> = (0..300).map(|i| format!("assets/style.css?{i}")).collect();
    let r = assert_blocked(&link_n_times(&hrefs), "300 query links");
    assert!(
        r.has(Code::HtmlNotAllowed) && r.has(Code::HtmlTooComplex),
        "{:#?}",
        &r.findings[..3]
    );
    for href in [
        "assets/style.css?v=2",
        "assets/style.css?",
        "assets/style.css#a",
        "assets/style.css?a=1#b",
    ] {
        let r = assert_blocked(&link_n_times(&[href.to_string()]), href);
        assert!(r.has(Code::HtmlNotAllowed), "{href}: {:#?}", r.findings);
    }
    // At most 8 links per page, 9 is html_too_complex (the good page already
    // links style.css once).
    let mut b = good();
    for i in 0..9 {
        b.insert(format!("assets/s{i}.css"), b"a{color:red}".to_vec());
    }
    let eight: Vec<String> = (0..7).map(|i| format!("assets/s{i}.css")).collect();
    assert_clean(&link_n_times_in(&mut b.clone(), &eight), "8 links");
    let nine: Vec<String> = (0..8).map(|i| format!("assets/s{i}.css")).collect();
    assert_too_complex(
        &link_n_times_in(&mut b, &nine),
        "9 links",
        "at most 8 stylesheets",
    );
    // The same file linked 3,000 times without a query: over the link cap.
    let same: Vec<String> = (0..3_000).map(|_| "assets/style.css".to_string()).collect();
    assert_too_complex(
        &link_n_times(&same),
        "3,000 links to one file",
        "at most 8 stylesheets",
    );
    // Each link counts its file's bytes: the good page links style.css once
    // already, one more link to it counts the file twice.
    let original = good().get("assets/style.css").unwrap().len();
    let half = 100_000 - original - 2;
    let again = "<link rel=\"stylesheet\" href=\"assets/style.css\">";
    let mut b = with_css_file(&" ".repeat(half));
    assert_clean(&b, "one link at 100,000");
    edit(&mut b, "index.html", |s| {
        s.replace("</head>", &format!("{again}</head>"))
    });
    assert_clean(&b, "two links, 200,000 together");
    edit(&mut b, "assets/style.css", |s| format!("{s} "));
    assert_too_complex(&b, "two links, one byte over", "bytes of css");
    // 8 links to one 25 KB file are 200 KB.
    let mut b = with_css_file(&" ".repeat(25_000 - original - 2));
    let eight_same: Vec<String> = (0..7).map(|_| "assets/style.css".to_string()).collect();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            &format!(
                "{}</head>",
                eight_same
                    .iter()
                    .map(|h| format!("<link rel=\"stylesheet\" href=\"{h}\">"))
                    .collect::<String>()
            ),
        )
    });
    assert_clean(&b, "8 links of 25 KB are 200 KB");
    edit(&mut b, "assets/style.css", |s| format!("{s} "));
    assert_too_complex(&b, "8 links of 25 KB and one byte more", "bytes of css");
    // Icons are not stylesheets: a query on an icon link keeps its old rule.
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            "<link rel=\"icon\" href=\"assets/logo.png?v=2\"></head>",
        )
    });
    assert_clean(&b, "icon with a query");
}

fn link_n_times_in(b: &mut Bundle, hrefs: &[String]) -> Bundle {
    let links: String = hrefs
        .iter()
        .map(|h| format!("<link rel=\"stylesheet\" href=\"{h}\">"))
        .collect();
    edit(b, "index.html", |s| {
        s.replace("</head>", &format!("{links}</head>"))
    });
    b.clone()
}

// ---------- N8: avif boxes ----------

fn avif_boxed(kind: &[u8; 4], body: Vec<u8>) -> Vec<u8> {
    let mut v = u32::try_from(body.len() + 8)
        .unwrap()
        .to_be_bytes()
        .to_vec();
    v.extend_from_slice(kind);
    v.extend(body);
    v
}

/// ftyp, `before` bytes of free box, then meta > iprp > ipco > one ispe per size.
fn avif_with(before: usize, sizes: &[(u32, u32)]) -> Vec<u8> {
    let mut ipco_body = Vec::new();
    for (w, h) in sizes {
        let mut ispe = vec![0, 0, 0, 0];
        ispe.extend_from_slice(&w.to_be_bytes());
        ispe.extend_from_slice(&h.to_be_bytes());
        ipco_body.extend(avif_boxed(b"ispe", ispe));
    }
    let mut meta = vec![0, 0, 0, 0];
    meta.extend(avif_boxed(b"iprp", avif_boxed(b"ipco", ipco_body)));
    let mut v = avif_boxed(b"ftyp", b"avif\0\0\0\0avifmif1".to_vec());
    if before > 0 {
        v.extend(avif_boxed(b"free", vec![0; before]));
    }
    v.extend(avif_boxed(b"meta", meta));
    v
}

#[test]
fn r93_n8_avif_boxes_are_walked_and_the_meta_box_must_be_in_sight() {
    let page_with = |bytes: Vec<u8>, uses: usize| {
        let mut b = with_body(&imgs("assets/a.avif", uses));
        b.insert("assets/a.avif", bytes);
        b
    };
    assert_clean(&page_with(avif_with(0, &[(4096, 4096)]), 1), "16 MP");
    assert_too_complex(
        &page_with(avif_with(0, &[(4096, 4097)]), 1),
        "one row over",
        "megapixels",
    );
    // The review's decoy: 70 KB of free box in front of the real meta.
    let r = assert_blocked(
        &page_with(avif_with(70_000, &[(6000, 6000)]), 1),
        "decoy 70 KB",
    );
    assert!(r.has(Code::HtmlNotAllowed), "{:#?}", r.findings);
    assert_not_allowed(
        &page_with(avif_with(70_000, &[(6000, 6000)]), 6),
        "decoy, six uses",
    );
    assert_not_allowed(
        &page_with(avif_with(65_536, &[(1, 1)]), 1),
        "meta at 64 KiB",
    );
    assert_clean(
        &page_with(avif_with(60_000, &[(10, 10)]), 1),
        "meta inside 64 KiB",
    );
    // The largest of several ispe counts.
    assert_too_complex(
        &page_with(avif_with(0, &[(1, 1), (4097, 4096), (2, 2)]), 1),
        "largest ispe",
        "megapixels",
    );
    // A decoy ispe in a free box in front does not hide the real one.
    let mut decoy_first = avif_boxed(b"ftyp", b"avif\0\0\0\0avifmif1".to_vec());
    let mut ispe = vec![0, 0, 0, 0];
    ispe.extend_from_slice(&1u32.to_be_bytes());
    ispe.extend_from_slice(&1u32.to_be_bytes());
    decoy_first.extend(avif_boxed(b"free", avif_boxed(b"ispe", ispe)));
    decoy_first.extend_from_slice(&avif_with(0, &[(4097, 4096)])[24..]);
    assert_too_complex(
        &page_with(decoy_first, 1),
        "real ispe after a decoy",
        "megapixels",
    );
    // Everything that cannot be parsed this way is refused.
    let mut two_metas = avif_with(0, &[(1, 1)]);
    two_metas.extend_from_slice(&avif_with(0, &[(9000, 9000)])[24..]);
    assert_not_allowed(&page_with(two_metas, 1), "two meta boxes");
    let mut cut = avif_with(0, &[(100, 100)]);
    cut.truncate(cut.len() - 4);
    assert_not_allowed(&page_with(cut, 1), "a box past the end");
    let mut tiny = avif_with(0, &[(100, 100)]);
    tiny.extend_from_slice(&[0, 0, 0, 3, b'f', b'r', b'e', b'e']);
    assert_not_allowed(&page_with(tiny, 1), "a box smaller than its header");
    assert_not_allowed(&page_with(avif_with(0, &[]), 1), "no ispe");
    assert_not_allowed(
        &page_with(b"\0\0\0\x10ftypavif\0\0\0\0avif".to_vec(), 1),
        "no meta",
    );
    assert_not_allowed(&page_with(vec![0; 40], 1), "no ftyp");
}

// ---------- the ordinary salon site and the good bundle ----------

#[test]
fn r93_round3_ordinary_sites_still_pass() {
    // 8 pages with a 20 KB style element each, plus a linked stylesheet and
    // the usual families (some quoted, some generic).
    let rule = "section p.note>a:hover{color:#2a2a30;margin:0 auto;padding:4px 8px}\n";
    let style = format!(
        "{}body{{font-family:\"DM Sans\",system-ui,sans-serif}}h1{{font:600 2rem/1.2 \"DM Sans\",serif}}",
        rule.repeat(20_000 / rule.len())
    );
    assert_clean(&site_with_pages(4, &style), "8 pages with 20 KB inline css");
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            "<link rel=\"stylesheet\" href=\"assets/style.css\"></head>",
        )
    });
    assert_clean(&b, "a stylesheet linked once more");
    assert_clean(&good(), "the good bundle");
}
