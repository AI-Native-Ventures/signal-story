//! One fixture bundle per blocking code, hostile-input cases, and the speed
//! check. Every fixture starts from `fixtures/good` and breaks exactly one thing.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

use ss_sitecheck::{check, Bundle, BusinessFacts, Code, Limits, Report};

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

fn blocking(r: &Report) -> BTreeSet<Code> {
    r.blocking().map(|f| f.code).collect()
}

/// Edit the text of one entry.
fn edit(b: &mut Bundle, name: &str, f: impl FnOnce(String) -> String) {
    let bytes = b.remove(name).unwrap_or_else(|| panic!("no {name}"));
    b.insert(name, f(String::from_utf8(bytes).unwrap()).into_bytes());
}

/// Edit every html page.
fn edit_pages(b: &mut Bundle, f: impl Fn(String) -> String) {
    for p in ["index.html", "prices.html", "gallery.html", "contact.html"] {
        edit(b, p, &f);
    }
}

fn assert_only(b: &Bundle, code: Code) {
    let r = run(b);
    assert_eq!(
        blocking(&r),
        BTreeSet::from([code]),
        "expected only {code:?}, got {:#?}",
        r.findings
    );
}

/// The blocking codes include `code`, and nothing besides `code` and
/// `html_not_allowed` (the strict subset names what it also refuses).
fn assert_named(b: &Bundle, code: Code) {
    let r = run(b);
    let got = blocking(&r);
    assert!(
        got.contains(&code),
        "expected {code:?}, got {:#?}",
        r.findings
    );
    assert!(
        got.iter().all(|c| *c == code || *c == Code::HtmlNotAllowed),
        "unexpected codes: {:#?}",
        r.findings
    );
}

// ---------- good ----------

#[test]
fn good_bundle_has_no_findings_at_all() {
    let r = run(&good());
    assert!(r.findings.is_empty(), "{:#?}", r.findings);
    assert!(!r.has_blocking());
}

#[test]
fn report_is_deterministic() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace("</body>", "<img src=\"x.png\"></body>")
    });
    assert_eq!(run(&b), run(&b));
}

// ---------- one fixture per blocking code ----------

#[test]
fn missing_index() {
    let mut b = good();
    edit_pages(&mut b, |s| s.replace("index.html", "home.html"));
    edit(&mut b, "manifest.json", |s| {
        s.replace("index.html", "home.html")
    });
    let bytes = b.remove("index.html").unwrap();
    b.insert("home.html", bytes);
    assert_only(&b, Code::MissingIndex);
}

#[test]
fn too_many_files() {
    let b = good();
    let limits = Limits {
        max_files: 19,
        ..Limits::default()
    };
    let r = check(&b, &facts(), &limits);
    assert_eq!(blocking(&r), BTreeSet::from([Code::TooManyFiles]));
}

#[test]
fn too_big() {
    let b = good();
    let limits = Limits {
        max_total_bytes: 1_000,
        ..Limits::default()
    };
    let r = check(&b, &facts(), &limits);
    assert_eq!(blocking(&r), BTreeSet::from([Code::TooBig]));
}

#[test]
fn file_too_big() {
    let mut b = good();
    b.insert("assets/huge.png", vec![0u8; 8 * 1024 * 1024 + 1]);
    assert_only(&b, Code::FileTooBig);
}

#[test]
fn bad_extension() {
    let mut b = good();
    b.insert("assets/run.exe", vec![1, 2, 3]);
    assert_only(&b, Code::BadExtension);
}

#[test]
fn bad_extension_when_there_is_none() {
    let mut b = good();
    b.insert("assets/LICENSE", vec![1]);
    assert_only(&b, Code::BadExtension);
}

#[test]
fn extension_case_does_not_matter() {
    let mut b = good();
    b.insert("assets/extra.PNG", vec![1]);
    assert!(run(&b).findings.is_empty());
}

#[test]
fn path_traversal_names_are_rejected() {
    for name in ["../x.html", "/etc/passwd", "a\\b.html"] {
        let mut b = good();
        b.insert(name, b"<p>x</p>".to_vec());
        let r = run(&b);
        assert_eq!(
            blocking(&r),
            BTreeSet::from([Code::PathTraversal]),
            "{name}: {:#?}",
            r.findings
        );
    }
}

#[test]
fn manifest_invalid_when_not_json() {
    let mut b = good();
    b.remove("manifest.json");
    b.insert("manifest.json", b"{not json".to_vec());
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn manifest_invalid_when_missing() {
    let mut b = good();
    b.remove("manifest.json");
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn manifest_invalid_when_photo_has_no_source() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replacen("\"source\": \"owner_page\",", "", 1)
    });
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn manifest_invalid_when_self_check_key_missing() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replace("\"spelling\": { \"ok\": true },", "")
    });
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn manifest_invalid_when_it_names_a_missing_photo() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replace("assets/photo-2.png", "assets/photo-missing.png")
    });
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn manifest_invalid_when_a_path_escapes() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replace("assets/photo-2.png", "../photo-2.png")
    });
    assert_only(&b, Code::ManifestInvalid);
}

fn posts_with(count: usize) -> Bundle {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
        let posts = v["posts"].as_array_mut().unwrap();
        while posts.len() > count {
            posts.pop();
        }
        while posts.len() < count {
            let n = posts.len() + 1;
            posts.push(serde_json::json!({
                "n": n, "caption": "More.", "image": "assets/post-1.png"
            }));
        }
        v.to_string()
    });
    b
}

#[test]
fn posts_count_six_and_eight_block_seven_passes() {
    assert_only(&posts_with(6), Code::PostsCount);
    assert_only(&posts_with(8), Code::PostsCount);
    let r = run(&posts_with(7));
    assert!(r.findings.is_empty(), "{:#?}", r.findings);
}

#[test]
fn missing_review_shots_each_of_the_four() {
    for shot in [
        "review/home-390.png",
        "review/prices-390.png",
        "review/gallery-390.png",
        "review/contact-390.png",
    ] {
        let mut b = good();
        b.remove(shot);
        let r = run(&b);
        assert_eq!(
            blocking(&r),
            BTreeSet::from([Code::MissingReviewShots]),
            "{shot}: {:#?}",
            r.findings
        );
    }
}

#[test]
fn missing_review_shots_when_manifest_lists_other_paths() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replace("review/contact-390.png", "review/other.png")
    });
    b.insert("review/other.png", vec![1]);
    assert_only(&b, Code::MissingReviewShots);
}

#[test]
fn placeholder_text_company_name_and_lorem() {
    for text in [
        "[COMPANY NAME]",
        "Lorem Ipsum dolor sit amet",
        "{{ phone }}",
    ] {
        let mut b = good();
        edit(&mut b, "prices.html", |s| {
            s.replace("</main>", &format!("<p>{text}</p></main>"))
        });
        assert_only(&b, Code::PlaceholderText);
    }
    let mut b = good();
    edit(&mut b, "prices.html", |s| {
        s.replace("</main>", "<p>[COMPANY NAME] lorem ipsum</p></main>")
    });
    let r = run(&b);
    let details: String = r
        .findings
        .iter()
        .filter(|f| f.code == Code::PlaceholderText)
        .map(|f| f.detail.clone())
        .collect();
    assert!(details.contains("[COMPANY NAME]"), "{details}");
    assert!(details.to_lowercase().contains("lorem ipsum"), "{details}");
}

#[test]
fn placeholder_text_in_a_post_caption() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replace("New week, new tyres.", "Lorem ipsum")
    });
    assert_only(&b, Code::PlaceholderText);
}

#[test]
fn placeholder_look_alikes_pass() {
    let mut b = good();
    edit(&mut b, "prices.html", |s| {
        s.replace("</main>", "<p>Array [0] and [a b] and [OK]</p></main>")
    });
    assert!(run(&b).findings.is_empty());
}

#[test]
fn phone_mismatch() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace("tel:+27825550142", "tel:+27825550143")
    });
    let r = run(&b);
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    // The right link is then missing everywhere, too.
    assert!(r.has(Code::NoCallButton));
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace("</main>", "<a href=\"tel:+27825550143\">x</a></main>")
    });
    assert_only(&b, Code::PhoneMismatch);
}
#[test]
fn other_spellings_of_the_right_number_are_named_not_exact() {
    for written in [
        "0825550142",
        "082 555 0142",
        "082-555-0142",
        "+27 82 555 0142",
        "+27 (0)82 555 0142",
        "0027825550142",
        "0027 (0) 82 555 0142",
        "27825550142",
        "%2B27%2082%20555%200142",
        "+27%20(0)82%20555%200142",
    ] {
        let mut b = good();
        edit_pages(&mut b, |s| {
            s.replace("tel:+27825550142", &format!("tel:{written}"))
        });
        let r = run(&b);
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == Code::HtmlNotAllowed && f.detail.contains("tel:+27825550142")),
            "{written}: {:#?}",
            r.findings
        );
        // Nothing else says the number is wrong: it is the right number.
        assert!(!r.has(Code::PhoneMismatch), "{written}: {:#?}", r.findings);
    }
}
#[test]
fn every_spelling_of_a_wrong_number_blocks() {
    for written in [
        "+27825550143",
        "0825550143",
        "082 555 0143",
        "+27 (0)82 555 0143",
        "0027825550143",
        "+44825550142",
        "0825550",
        "",
    ] {
        let mut b = good();
        edit_pages(&mut b, |s| {
            s.replace("tel:+27825550142", &format!("tel:{written}"))
        });
        let r = run(&b);
        assert!(r.has(Code::PhoneMismatch), "{written:?}: {:#?}", r.findings);
        assert!(r.has_blocking());
    }
}
#[test]
fn tel_links_are_judged_on_every_link_element() {
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace("</main>", "<area href=\"tel:+27825550199\"></main>")
    });
    assert_only(&b, Code::PhoneMismatch);
    // Any other element with a tel href is not a link at all.
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace("</main>", "<div href=\"tel:+27825550142\"></div></main>")
    });
    assert_only(&b, Code::HtmlNotAllowed);
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace(
            "</main>",
            "<link rel=\"alternate\" href=\"tel:+27825550199\"></main>",
        )
    });
    assert_only(&b, Code::HtmlNotAllowed);
}
#[test]
fn facts_without_a_phone_never_match_a_bare_tel_link() {
    let mut f = facts();
    f.phone_e164 = String::new();
    let mut b = good();
    edit_pages(&mut b, |s| s.replace("tel:+27825550142", "tel:"));
    let r = check(&b, &f, &Limits::default());
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
}

#[test]
fn whatsapp_to_another_number_is_a_phone_mismatch() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace("wa.me/27825550144", "wa.me/27825559999")
    });
    let r = run(&b);
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    assert!(r.has(Code::NoWhatsappButton));
}
#[test]
fn whatsapp_api_link_forms_are_not_the_exact_link() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace(
            "https://wa.me/27825550144",
            "https://api.whatsapp.com/send?phone=27825550144&text=Hi",
        )
    });
    let r = run(&b);
    assert!(r.has(Code::PhoneMismatch), "{:#?}", r.findings);
    assert!(r.has(Code::NoWhatsappButton));
}
#[test]
fn no_call_button() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace(
            "<a class=\"call\" href=\"tel:+27825550142\">Call us</a>",
            "",
        )
    });
    assert_only(&b, Code::NoCallButton);
}

#[test]
fn no_whatsapp_button() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace(
            "<a class=\"chat\" href=\"https://wa.me/27825550144\">WhatsApp us</a>",
            "",
        )
    });
    assert_only(&b, Code::NoWhatsappButton);
}

#[test]
fn no_whatsapp_button_not_needed_without_a_whatsapp_number() {
    let mut b = good();
    edit_pages(&mut b, |s| {
        s.replace(
            "<a class=\"chat\" href=\"https://wa.me/27825550144\">WhatsApp us</a>",
            "",
        )
    });
    let mut f = facts();
    f.whatsapp_e164 = None;
    let r = check(&b, &f, &Limits::default());
    assert!(r.findings.is_empty(), "{:#?}", r.findings);
}

#[test]
fn name_missing() {
    let mut b = good();
    edit_pages(&mut b, |s| s.replace("Sunrise Tyres", "Other Place"));
    assert_only(&b, Code::NameMissing);
}

#[test]
fn name_match_ignores_case_and_spacing() {
    let mut b = good();
    edit_pages(&mut b, |s| s.replace("Sunrise Tyres", "SUNRISE   tyres"));
    assert!(run(&b).findings.is_empty());
}

#[test]
fn broken_link() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<a href=\"nowhere.html\">x</a></main>")
    });
    assert_only(&b, Code::BrokenLink);
}

#[test]
fn broken_link_for_a_missing_image_and_stylesheet() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<img src=\"assets/gone.png\" alt=\"x\"></main>")
    });
    assert_only(&b, Code::BrokenLink);
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("assets/style.css", "assets/gone.css")
    });
    assert_only(&b, Code::BrokenLink);
}

#[test]
fn broken_link_in_css_url() {
    let mut b = good();
    edit(&mut b, "assets/style.css", |s| {
        s.replace("logo.png", "gone.png")
    });
    assert_only(&b, Code::BrokenLink);
}

#[test]
fn relative_links_with_query_fragment_and_dot_segments_pass() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<a href=\"prices.html#top\">a</a><a href=\"./gallery.html?x=1\">b</a>\
             <a href=\"assets/../contact.html\">c</a><a href=\"#\">d</a></main>",
        )
    });
    assert!(run(&b).findings.is_empty());
}

#[test]
fn a_link_that_climbs_out_of_the_bundle_is_broken() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<a href=\"../../etc/passwd\">x</a></main>")
    });
    assert_only(&b, Code::BrokenLink);
}

#[test]
fn root_relative_link() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<a href=\"/prices.html\">x</a></main>")
    });
    assert_only(&b, Code::RootRelativeLink);
}

#[test]
fn root_relative_src_and_css_url() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("assets/logo.png", "/assets/logo.png")
    });
    assert_only(&b, Code::RootRelativeLink);
    let mut b = good();
    edit(&mut b, "assets/style.css", |s| {
        s.replace("url(\"logo.png\")", "url(/assets/logo.png)")
    });
    assert_only(&b, Code::RootRelativeLink);
}

#[test]
fn protocol_relative_anchor_is_blocked_but_not_as_root_relative() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<a href=\"//cdn.example.test/x\">x</a></main>")
    });
    assert_only(&b, Code::HtmlNotAllowed);
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<a href=\"prices.html\">x</a></main>")
    });
    assert!(run(&b).findings.is_empty());
}
#[test]
fn protocol_relative_script_and_image_are_remote() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<script src=\"//cdn.example.test/x.js\"></script></main>",
        )
    });
    let r = run(&b);
    assert!(r.has(Code::RemoteScript), "{:#?}", r.findings);
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<img src=\"//cdn.example.test/x.png\" alt=\"x\"></main>",
        )
    });
    assert_only(&b, Code::HotlinkedImage);
}
#[test]
fn remote_script() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</head>",
            "<script src=\"https://cdn.example.test/x.js\"></script></head>",
        )
    });
    let r = run(&b);
    assert!(r.has(Code::RemoteScript), "{:#?}", r.findings);
    // The script element is refused whatever it loads.
    assert!(r.has(Code::HtmlNotAllowed));
}
#[test]
fn remote_stylesheet_is_a_remote_script_and_css_import_is_not_allowed() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<link rel=\"stylesheet\" href=\"https://fonts.example.test/a.css\"></main>",
        )
    });
    assert_only(&b, Code::RemoteScript);
    for snippet in [
        "<style>@import url(\"https://fonts.example.test/a.css\");</style>",
        "<style>@import 'https://fonts.example.test/a.css';</style>",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace("</main>", &format!("{snippet}</main>"))
        });
        let r = run(&b);
        assert!(r.has(Code::HtmlNotAllowed), "{snippet}: {:#?}", r.findings);
    }
}
#[test]
fn a_remote_frame_is_a_remote_script_and_not_allowed() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<iframe src=\"https://maps.example.test/embed\"></iframe></main>",
        )
    });
    assert_eq!(
        blocking(&run(&b)),
        BTreeSet::from([Code::RemoteScript, Code::HtmlNotAllowed])
    );
}

#[test]
fn hotlinked_image() {
    for snippet in [
        "<img src=\"https://images.example.test/a.jpg\" alt=\"x\">",
        "<img src=\"assets/logo.png\" srcset=\"assets/logo.png 1x, https://images.example.test/a.jpg 2x\" alt=\"x\">",
        "<div style=\"background: url('http://images.example.test/a.jpg')\"></div>",
        "<style>body { background: url(https://images.example.test/a.jpg) }</style>",
        "<video src=\"assets/logo.png\" poster=\"https://images.example.test/a.jpg\"></video>",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| s.replace("</main>", &format!("{snippet}</main>")));
        assert_named(&b, Code::HotlinkedImage);
    }
}

#[test]
fn hotlinked_image_in_a_css_file() {
    let mut b = good();
    edit(&mut b, "assets/style.css", |s| {
        format!("{s}\n.x {{ background: URL( \"https://images.example.test/a.jpg\" ) }}")
    });
    assert_named(&b, Code::HotlinkedImage);
}

#[test]
fn external_form() {
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace(
            "</main>",
            "<button formaction=\"https://forms.example.test/send\">Send</button></main>",
        )
    });
    assert_named(&b, Code::ExternalForm);
}

#[test]
fn own_form_target_passes_and_mailto_form_target_does_not() {
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace(
            "</main>",
            "<button formaction=\"contact.html\">a</button></main>",
        )
    });
    // formaction is refused on every element, even with a local target.
    assert_only(&b, Code::HtmlNotAllowed);
    let mut b = good();
    edit(&mut b, "contact.html", |s| {
        s.replace(
            "</main>",
            "<button formaction=\"mailto:hi@example.test\">b</button></main>",
        )
    });
    assert_only(&b, Code::HtmlNotAllowed);
}
#[test]
fn person_photo_stock() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replacen(
            "\"source\": \"owner_page\", \"depicts_people\": false",
            "\"source\": \"stock_pexels\", \"depicts_people\": true",
            1,
        )
    });
    assert_only(&b, Code::PersonPhotoStock);
}

#[test]
fn stock_photo_without_people_and_people_from_owner_pass() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replacen(
            "\"source\": \"owner_page\", \"depicts_people\": false",
            "\"source\": \"stock_pexels\", \"depicts_people\": false",
            1,
        )
        .replacen(
            "\"source\": \"owner_upload\", \"depicts_people\": false",
            "\"source\": \"owner_upload\", \"depicts_people\": true",
            1,
        )
    });
    assert!(run(&b).findings.is_empty());
}

#[test]
fn missing_viewport() {
    let mut b = good();
    edit(&mut b, "gallery.html", |s| {
        s.replace(
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
            "",
        )
    });
    assert_only(&b, Code::MissingViewport);
}

#[test]
fn viewport_without_device_width_is_missing() {
    let mut b = good();
    edit(&mut b, "gallery.html", |s| {
        s.replace("width=device-width, initial-scale=1", "width=1024")
    });
    assert_only(&b, Code::MissingViewport);
}

// ---------- warnings ----------

#[test]
fn warnings_do_not_block() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<img src=\"assets/logo.png\"><p>Fast \u{2014} friendly</p></main>",
        )
    });
    b.insert("assets/big.jpg", vec![0u8; 1_600_000]);
    let r = run(&b);
    assert!(!r.has_blocking(), "{:#?}", r.findings);
    for code in [Code::MissingAlt, Code::EmDash, Code::LargeImage] {
        assert!(r.has(code), "{code:?} missing in {:#?}", r.findings);
    }
    assert!(r.findings.iter().all(|f| !f.blocking));
}

#[test]
fn image_under_the_limit_and_empty_alt_do_not_warn() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<img src=\"assets/logo.png\" alt=\"\"></main>")
    });
    b.insert("assets/ok.jpg", vec![0u8; 1_500_000]);
    assert!(run(&b).findings.is_empty());
}

#[test]
fn em_dash_in_a_post_caption_warns() {
    let mut b = good();
    edit(&mut b, "manifest.json", |s| {
        s.replace("New week, new tyres.", "New week \u{2014} new tyres.")
    });
    let r = run(&b);
    assert!(r.has(Code::EmDash) && !r.has_blocking());
}

#[test]
fn report_serializes_with_snake_case_codes() {
    let mut b = good();
    b.insert("assets/run.exe", vec![1]);
    let json = serde_json::to_value(run(&b)).unwrap();
    assert_eq!(json["findings"][0]["code"], "bad_extension");
    assert_eq!(json["findings"][0]["blocking"], true);
    assert_eq!(json["findings"][0]["file"], "assets/run.exe");
}

// ---------- hostile input ----------

#[test]
fn zip_slip_names_never_panic_and_each_is_named() {
    let names = [
        "../../etc/passwd",
        "a/../../b.html",
        "/abs/x.html",
        "C:/Windows/x.html",
        "C:\\x.html",
        "\\\\server\\share\\x.html",
        "a/./b.html",
        "a//b.html",
        "dir/",
        "CON.html",
        "assets/nul.png",
        "a\u{0}b.html",
        "tab\tname.html",
        "trailing.dot.",
        "space ",
        "x/..\\y.html",
    ];
    for name in names {
        let mut b = good();
        b.insert(name, b"x".to_vec());
        let r = run(&b);
        let hit = r
            .findings
            .iter()
            .any(|f| f.code == Code::PathTraversal && f.blocking);
        assert!(hit, "{name:?} not flagged: {:#?}", r.findings);
        // The finding must never carry raw control characters.
        for f in &r.findings {
            assert!(
                !f.detail.chars().any(char::is_control)
                    && !f
                        .file
                        .clone()
                        .unwrap_or_default()
                        .chars()
                        .any(char::is_control),
                "{name:?}: {f:?}"
            );
        }
    }
}

#[test]
fn over_long_and_over_deep_names_are_flagged() {
    let mut b = good();
    b.insert(format!("{}.png", "a".repeat(5_000)), vec![1]);
    b.insert(format!("{}x.png", "d/".repeat(40)), vec![1]);
    let r = run(&b);
    assert_eq!(blocking(&r), BTreeSet::from([Code::PathTraversal]));
    // Names are clipped in findings.
    assert!(r
        .findings
        .iter()
        .all(|f| f.file.as_deref().unwrap_or("").len() <= 200));
}

#[test]
fn names_that_differ_only_by_case_collide() {
    let mut b = good();
    b.insert("Assets/Logo.PNG", vec![1]);
    b.insert("assets/logo.png.", vec![1]);
    b.insert("INDEX.HTML", b"<p>x</p>".to_vec());
    let r = run(&b);
    let hits: Vec<_> = r
        .findings
        .iter()
        .filter(|f| f.code == Code::PathTraversal && f.detail.contains("case"))
        .collect();
    assert!(!hits.is_empty(), "{:#?}", r.findings);
    assert!(
        hits.iter().any(|f| f.file.as_deref() == Some("INDEX.HTML")),
        "{hits:#?}"
    );
}

#[test]
fn duplicate_entry_is_reported_and_the_first_one_wins() {
    let mut b = good();
    let before = b.get("index.html").unwrap().to_vec();
    b.insert("index.html", b"<p>evil</p>".to_vec());
    assert_eq!(b.get("index.html").unwrap(), before.as_slice());
    let r = run(&b);
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::PathTraversal && f.detail.contains("duplicate")));
}

#[test]
fn symlink_and_rejected_entries_are_path_traversal() {
    let mut b = good();
    b.reject("assets/link.png", "symlink");
    let r = run(&b);
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::PathTraversal && f.detail.contains("symlink")));
}

#[test]
fn huge_declared_size_is_a_finding_without_allocating() {
    let mut b = good();
    b.skip_oversize("assets/huge.png", u64::MAX);
    let r = run(&b);
    assert!(
        r.has(Code::FileTooBig) && r.has(Code::TooBig),
        "{:#?}",
        r.findings
    );
    // Over the total: nothing else was looked at.
    assert_eq!(
        blocking(&r),
        BTreeSet::from([Code::FileTooBig, Code::TooBig])
    );
}

#[test]
fn many_small_declared_sizes_add_up_like_a_zip_bomb() {
    let mut b = good();
    for i in 0..10 {
        b.skip_oversize(format!("assets/bomb-{i}.png"), 7 * 1024 * 1024);
    }
    let r = run(&b);
    assert!(r.has(Code::TooBig), "{:#?}", r.findings);
    assert!(!r.has(Code::FileTooBig));
}

#[test]
fn too_many_entries_stops_before_any_file_is_read() {
    let mut b = good();
    for i in 0..2_001 {
        b.insert(format!("assets/f{i}.png"), vec![1]);
    }
    let started = Clock::start();
    let r = run(&b);
    assert_eq!(blocking(&r), BTreeSet::from([Code::TooManyFiles]));
    assert!(started.elapsed() < 1.0);
}

#[test]
fn total_over_the_limit_stops_early() {
    let mut b = good();
    for i in 0..4 {
        b.insert(format!("assets/blob-{i}.png"), vec![0u8; 7 * 1024 * 1024]);
    }
    let r = run(&b);
    assert_eq!(blocking(&r), BTreeSet::from([Code::TooBig]));
}

/// Build one html page of about 8 MiB (the largest file allowed) by repeating
/// `unit` after `head`.
fn big_page(head: &str, unit: &str) -> String {
    let mut s = String::from(head);
    while s.len() + unit.len() <= 8 * 1024 * 1024 {
        s.push_str(unit);
    }
    s
}

fn check_one_page(page: &str) -> (f64, Report) {
    let mut b = good();
    b.remove("gallery.html");
    b.insert("gallery.html", page.as_bytes().to_vec());
    let started = Clock::start();
    let r = run(&b);
    (started.elapsed(), r)
}

#[test]
fn bypass_shapes_from_the_review_are_cut_off_by_a_named_cap() {
    // None of these may run long. Each one is over a cap, so each is named.
    let mut deep_b = String::from("<p>");
    for _ in 0..199 {
        deep_b.push_str("<b a=\"N\">");
    }
    let shapes: Vec<(&str, String)> = vec![
        ("self-closing divs", big_page("", "<div/>")),
        ("div then stray end tag", big_page("", "<div></span>")),
        ("empty comment then divs", big_page("<!-->", "<div>")),
        ("quote in an attribute name", big_page("<a x'>", "<div>")),
        ("199 unclosed b then p x", big_page(&deep_b, "<p>x")),
        ("300000 plain divs", big_page("", "<div>")),
        ("tiny tags", big_page("", "<b></b>")),
    ];
    let bound = if cfg!(debug_assertions) { 30.0 } else { 1.0 };
    for (name, page) in shapes {
        let (took, r) = check_one_page(&page);
        println!("SHAPE {name}: {} bytes, {took:.3}s", page.len());
        assert!(r.has(Code::HtmlTooComplex), "{name}: {:#?}", r.findings);
        assert!(r.has_blocking());
        assert!(took < bound, "{name}: {took}s");
    }
}

#[test]
fn svg_title_then_divs_is_not_allowed_and_fast() {
    let page = big_page("<svg><title>", "<div>");
    let (took, r) = check_one_page(&page);
    println!(
        "SHAPE svg title then divs: {} bytes, {took:.3}s",
        page.len()
    );
    assert!(r.has(Code::HtmlNotAllowed), "{:#?}", r.findings);
    assert!(took < if cfg!(debug_assertions) { 30.0 } else { 1.0 });
}

#[test]
fn shapes_under_the_caps_are_read_in_full_and_fast() {
    // Big but not over a cap: the whole 8 MiB is read.
    let bound = if cfg!(debug_assertions) { 30.0 } else { 1.0 };
    let shapes: Vec<(&str, String)> = vec![
        // Text over 100,000 visible bytes is capped (R90b); white space is not
        // counted, so an 8 MiB run of it is read in full.
        ("one white space run", big_page("", "        ")),
        ("one text run under the cap", "word ".repeat(15_000)),
        (
            "one comment",
            format!("<!--{}-->", "x".repeat(8 * 1024 * 1024 - 10)),
        ),
        (
            "entity soup",
            "&aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".repeat(2_000),
        ),
        (
            "raw script",
            format!("<script>{}</script>", "<a ".repeat(2_000_000)),
        ),
        (
            "unterminated tag",
            format!("<a b='{}", "x".repeat(8 * 1024 * 1024 - 10)),
        ),
        (
            "one long attribute",
            format!("<a b='{}'>", "x".repeat(900_000)),
        ),
    ];
    for (name, page) in shapes {
        let (took, r) = check_one_page(&page);
        println!("SHAPE {name}: {} bytes, {took:.3}s", page.len());
        assert!(!r.has(Code::HtmlTooComplex), "{name}: {:#?}", r.findings);
        assert!(took < bound, "{name}: {took}s");
    }
}

#[test]
fn each_cap_has_its_own_plain_detail() {
    let (_, r) = check_one_page(&format!("<a {}>", "q ".repeat(1_000)));
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("attributes")));
    let (_, r) = check_one_page(&format!("<a x='{}'>", "v".repeat(2 * 1024 * 1024)));
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("value")));
    // Stray end tags are tokens but not elements (more than 5,000 elements is
    // its own cap, see the b2 tests).
    let (_, r) = check_one_page(&"</b>".repeat(400_000));
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("tokens")));
    let (_, r) = check_one_page(&"<b></b>".repeat(5_001));
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("elements")));
    let (_, r) = check_one_page(&"word ".repeat(25_001));
    assert!(r
        .findings
        .iter()
        .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("visible text")));
}

#[test]
fn the_token_budget_is_shared_by_the_whole_bundle() {
    let mut b = good();
    let page = "</b>".repeat(40_000); // 40,000 tokens
    for i in 0..60 {
        b.insert(format!("extra/p{i}.html"), page.clone().into_bytes());
    }
    let r = run(&b);
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("whole bundle")),
        "{:#?}",
        r.findings
    );
}

#[test]
fn ordinary_deep_pages_pass_and_absurd_ones_are_named() {
    let deep = |n: usize| {
        let mut b = good();
        edit(&mut b, "contact.html", |s| {
            s.replace(
                "</main>",
                &format!("{}x{}</main>", "<div>".repeat(n), "</div>".repeat(n)),
            )
        });
        run(&b)
    };
    assert!(deep(200).findings.is_empty());
    let r = deep(300);
    assert!(
        r.findings
            .iter()
            .any(|f| f.code == Code::HtmlTooComplex && f.detail.contains("nested")),
        "{:#?}",
        r.findings
    );
}

#[test]
fn character_references_cannot_hide_a_host() {
    for href in [
        "&#47;&#47;cdn.example.test/x.png",
        "&sol;&sol;cdn.example.test/x.png",
        "&#x2F;/cdn.example.test/x.png",
        "ht&Tab;tps://cdn.example.test/x.png",
        "https&colon;//cdn.example.test/x.png",
        "&#104;ttps://cdn.example.test/x.png",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace("</main>", &format!("<img src=\"{href}\" alt=\"x\"></main>"))
        });
        let r = run(&b);
        assert!(r.has(Code::HotlinkedImage), "{href}: {:#?}", r.findings);
    }
}
#[test]
fn character_references_cannot_hide_placeholder_text_or_the_name() {
    let mut b = good();
    edit(&mut b, "prices.html", |s| {
        s.replace("</main>", "<p>&#91;COMPANY NAME&#93;</p></main>")
    });
    assert_only(&b, Code::PlaceholderText);
    let mut b = good();
    edit_pages(&mut b, |s| s.replace("Sunrise Tyres", "Sunrise&nbsp;Tyres"));
    // A no-break space still counts as whitespace in the name.
    assert!(!run(&b).has(Code::NameMissing));
}

#[test]
fn svg_style_and_script_are_not_allowed_and_still_scanned() {
    for snippet in [
        "<svg><style>@import url(//cdn.example.test/a.css);</style></svg>",
        "<svg><script src=\"//cdn.example.test/a.js\"></script></svg>",
    ] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace("</main>", &format!("{snippet}</main>"))
        });
        let r = run(&b);
        assert!(r.has(Code::HtmlNotAllowed), "{snippet}: {:#?}", r.findings);
        assert!(
            r.has(Code::RemoteScript) || r.has(Code::HotlinkedImage),
            "{snippet}: {:#?}",
            r.findings
        );
    }
}
#[test]
fn an_inline_script_is_not_allowed_whatever_it_holds() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<script>document.write('<a href=\"/x\"><img src=\"//e.test/a.png\">')</script></main>",
        )
    });
    // Its body is never read as markup: only the one finding, no link findings.
    assert_only(&b, Code::HtmlNotAllowed);
}

#[test]
fn malformed_and_binary_html_never_panics() {
    let mut b = good();
    b.remove("contact.html");
    let mut junk = b"<a href=\"".to_vec();
    junk.extend((0u8..=255).cycle().take(100_000));
    junk.extend(b"<<<<>>>> <script src=\"</html>");
    b.insert("contact.html", junk);
    let _ = run(&b);
}

#[test]
fn deeply_nested_manifest_json_is_just_invalid() {
    let mut b = good();
    b.remove("manifest.json");
    let nest = "[".repeat(200_000);
    b.insert(
        "manifest.json",
        format!("{{\"extra\": {nest}}}").into_bytes(),
    );
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn oversized_manifest_is_refused_unparsed() {
    let mut b = good();
    b.remove("manifest.json");
    b.insert("manifest.json", vec![b' '; 2 * 1024 * 1024]);
    assert_only(&b, Code::ManifestInvalid);
}

#[test]
fn backslash_urls_are_read_the_way_browsers_read_them() {
    // A browser turns \\host into //host, so these are remote, not relative.
    for src in ["\\\\cdn.example.test\\x.png", "/\\cdn.example.test/x.png"] {
        let mut b = good();
        edit(&mut b, "index.html", |s| {
            s.replace("</main>", &format!("<img src=\"{src}\" alt=\"x\"></main>"))
        });
        let r = run(&b);
        assert!(r.has(Code::HotlinkedImage), "{src}: {:#?}", r.findings);
        assert!(r.has(Code::HtmlNotAllowed), "{src}: {:#?}", r.findings);
    }
}
#[test]
fn control_characters_inside_a_scheme_do_not_hide_it() {
    let mut b = good();
    edit(&mut b, "index.html", |s| {
        s.replace(
            "</main>",
            "<img src=\"ht\ttps://cdn.example.test/x.png\" alt=\"x\"></main>",
        )
    });
    let r = run(&b);
    assert!(r.has(Code::HotlinkedImage), "{:#?}", r.findings);
}
#[test]
fn findings_are_capped() {
    let mut b = good();
    let links: String = (0..5_000)
        .map(|i| format!("<a href=\"gone-{i}.html\">x</a>"))
        .collect();
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", &format!("{links}</main>"))
    });
    let r = run(&b);
    assert!(r.findings.len() <= ss_sitecheck::MAX_FINDINGS);
    assert!(r.truncated);
    assert!(r.has_blocking());
}

// ---------- speed ----------

/// A synthetic maximum bundle: 2,000 files and about 25 MB, most of it html.
fn maximum_bundle() -> Bundle {
    let mut b = good();
    let page = {
        let mut s = String::from(
            "<!doctype html><html><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\">\
             <title>Sunrise Tyres</title></head><body><main>",
        );
        while s.len() < 100_000 {
            s.push_str(
                "<div class=\"card\"><h2>Sunrise Tyres</h2><p>Fast fitting and balancing.</p>\
                 <a href=\"index.html\">Home</a><img src=\"assets/logo.png\" alt=\"logo\"></div>\n",
            );
        }
        s.push_str("</main></body></html>");
        s.into_bytes()
    };
    let mut i = 0;
    while b.entry_count() < 2_000 && b.total_bytes() + (page.len() as u64) < 12 * 1024 * 1024 {
        b.insert(format!("extra/page-{i}.html"), page.clone());
        i += 1;
    }
    let mut j = 0;
    while b.entry_count() < 2_000 {
        let remaining = 24 * 1024 * 1024 - b.total_bytes().min(24 * 1024 * 1024);
        let slots = (2_000 - b.entry_count()) as u64;
        let size = (remaining / slots).min(1_000_000) as usize;
        b.insert(format!("extra/img-{j}.png"), vec![7u8; size.max(1)]);
        j += 1;
    }
    b
}

#[test]
fn maximum_bundle_is_checked_quickly() {
    let b = maximum_bundle();
    assert_eq!(b.entry_count(), 2_000);
    assert!(b.total_bytes() <= 25 * 1024 * 1024);
    let started = Clock::start();
    let r = run(&b);
    let took = started.elapsed();
    println!(
        "maximum bundle: {} bytes, checked in {took:.3}s",
        b.total_bytes()
    );
    assert!(
        !r.has(Code::TooBig) && !r.has(Code::TooManyFiles),
        "{:#?}",
        r.findings
    );
    // The brief says 2 seconds. Test builds are unoptimised, so they get slack.
    let bound = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
    assert!(took < bound, "took {took}s");
}

#[test]
fn maximum_bundle_of_pure_html_is_checked_quickly() {
    // 12 MB of dense html in 120 files: about 1.6 million tokens, inside the
    // bundle budget of 2 million.
    let mut b = Bundle::new();
    let chunk = "<div class=\"a\"><p>Sunrise Tyres <a href=\"x.html\">link</a> <b>bold</b></p>\
                 <img src=\"x.png\" alt=\"i\"><ul><li>one</li><li>two</li></ul></div>\n";
    let mut page = String::from(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\"><title>Sunrise Tyres</title>\
         </head><body>",
    );
    while page.len() < 60_000 - chunk.len() {
        page.push_str(chunk);
    }
    page.push_str("</body></html>");
    for i in 0..175 {
        b.insert(format!("p{i}.html"), page.clone().into_bytes());
    }
    let started = Clock::start();
    let r = run(&b);
    let took = started.elapsed();
    println!(
        "pure html bundle: {} bytes, checked in {took:.3}s",
        b.total_bytes()
    );
    assert!(
        !r.has(Code::TooBig) && !r.has(Code::HtmlTooComplex),
        "{:#?}",
        r.findings
    );
    let bound = if cfg!(debug_assertions) { 30.0 } else { 2.0 };
    assert!(took < bound, "took {took}s");
}

// ---------- names: unicode, windows, caps ----------

#[test]
fn nfc_and_nfd_spellings_of_one_name_collide() {
    let mut b = good();
    b.insert("caf\u{e9}.html", b"<p>one</p>".to_vec());
    b.insert("cafe\u{301}.html", b"<p>two</p>".to_vec());
    let r = run(&b);
    let hits: Vec<_> = r
        .findings
        .iter()
        .filter(|f| f.code == Code::PathTraversal && f.detail.contains("case collision"))
        .collect();
    assert_eq!(hits.len(), 2, "{:#?}", r.findings);
    // Names differing in case and form at once also collide.
    let mut b = good();
    b.insert("CAFE\u{301}.png", vec![1]);
    b.insert("caf\u{e9}.png", vec![1]);
    assert!(run(&b).has(Code::PathTraversal));
}

#[test]
fn a_link_in_nfd_finds_a_file_stored_in_nfc() {
    let mut b = good();
    b.insert("caf\u{e9}.png", vec![1]);
    edit(&mut b, "index.html", |s| {
        s.replace("</main>", "<a href=\"cafe\u{301}.png\">x</a></main>")
    });
    assert!(run(&b).findings.is_empty());
}

#[test]
fn windows_names_are_refused() {
    for name in [
        "nul .html",
        "NUL.txt",
        "assets/CONIN$.png",
        "assets/conout$",
        "assets/COM\u{b9}.png",
        "assets/lpt\u{b2}.css",
        "assets/a<b.png",
        "assets/a>b.png",
        "assets/a\"b.png",
        "assets/a|b.png",
        "assets/a?b.png",
        "assets/a*b.png",
        "assets/a\u{202e}gnp.exe",
        "assets/a\u{200b}b.png",
        "assets/a\u{feff}b.png",
        "assets/a.png ",
        "assets/a.png.",
    ] {
        let mut b = good();
        b.insert(name, vec![1]);
        let r = run(&b);
        assert!(
            r.findings
                .iter()
                .any(|f| f.code == Code::PathTraversal && f.blocking),
            "{name:?}: {:#?}",
            r.findings
        );
    }
}

#[test]
fn the_bundle_never_holds_more_than_its_entry_cap() {
    let mut b = Bundle::new();
    for i in 0..50_000 {
        b.insert(format!("f{i}.txt"), vec![0u8; 10]);
    }
    for i in 0..50_000 {
        b.skip_oversize(format!("s{i}.png"), 100);
        b.reject(format!("r{i}"), "symlink");
    }
    assert_eq!(b.names().count(), 2_001);
    assert_eq!(b.entry_count(), 150_000);
    assert_eq!(b.total_bytes(), 50_000 * 10 + 50_000 * 100);
    let r = run(&b);
    assert_eq!(blocking(&r), BTreeSet::from([Code::TooManyFiles]));
    // A larger cap is opt in.
    let mut big = Bundle::with_entry_cap(10);
    for i in 0..20 {
        big.insert(format!("f{i}.txt"), vec![]);
    }
    assert_eq!(big.names().count(), 10);
    assert_eq!(big.entry_count(), 20);
}

// ---------- the command line tool ----------

#[test]
fn bin_checks_a_folder_and_prints_json() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_check"))
        .arg(fixtures().join("good"))
        .arg(fixtures().join("good-facts.json"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["findings"].as_array().unwrap().len(), 0);
}

#[test]
fn bin_exits_one_on_blocking_findings_and_two_on_bad_input() {
    let dir = std::env::temp_dir().join(format!("ss-sitecheck-bin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("x.exe"), b"x").unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_check"))
        .arg(&dir)
        .arg(fixtures().join("good-facts.json"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["code"] == "bad_extension"));
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_check"))
        .arg(dir.join("nope"))
        .arg(fixtures().join("good-facts.json"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn bin_never_follows_a_symlink() {
    let dir = std::env::temp_dir().join(format!("ss-sitecheck-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), b"<p>x</p>").unwrap();
    std::os::unix::fs::symlink("/etc/hosts", dir.join("hosts.txt")).unwrap();
    std::os::unix::fs::symlink("/etc", dir.join("etc")).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_check"))
        .arg(&dir)
        .arg(fixtures().join("good-facts.json"))
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let findings = v["findings"].as_array().unwrap();
    let links = findings
        .iter()
        .filter(|f| {
            f["code"] == "path_traversal" && f["detail"].as_str().unwrap().contains("symlink")
        })
        .count();
    assert_eq!(links, 2, "{findings:#?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
