//! Proofs for the preview site origin (P3-T16): the host guard, the token, the files of the
//! current version, the headers and the refusals, over the restricted `ss_app` pool and an
//! in-memory site store.
//!
//! The Postgres tests are `#[ignore = "requires Postgres"]`; locally set `BUZZ_TEST_DATABASE_URL`
//! and pass `--run-ignored all`.

mod postgres_tests {
    use std::sync::Arc;

    use axum::body::{to_bytes, Body};
    use axum::http::header::{
        ACCEPT_RANGES, ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
        COOKIE, HOST, LOCATION, RANGE, REFERRER_POLICY, SET_COOKIE,
    };
    use axum::http::{HeaderMap, Method, Request, StatusCode};
    use axum::Router;
    use buzz_db::ss_previews as db;
    use chrono::{DateTime, TimeZone, Utc};
    use serde_json::json;
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::ss::activity::Actor;
    use crate::ss::p3::fakes::Fakes;
    use crate::ss::p3::previews::origin::{guard, PreviewOrigin, CSP};
    use crate::ss::p3::previews::token::{self, RevokeReason};
    use crate::ss::p3::previews::versions::{version_key, MemorySiteStore, SiteStore};
    use crate::ss::p3::previews::{self, store};
    use crate::ss::test_support::TestDb;

    const HOST_NAME: &str = "preview.example.test";

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
            .single()
            .unwrap()
    }

    /// A preview with a current version and a link.
    struct Site {
        preview: Uuid,
        website: Uuid,
        token: String,
    }

    struct Rig {
        t: TestDb,
        fakes: Fakes,
        files: MemorySiteStore,
        app: Router,
    }

    async fn rig() -> Rig {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let files = MemorySiteStore::default();
        let origin = PreviewOrigin::new(HOST_NAME, t.app.clone(), Arc::new(files.clone()));
        let inner = Router::new().fallback(|| async { "inner router" });
        let app = guard(inner, Some(origin));
        Rig {
            t,
            fakes,
            files,
            app,
        }
    }

    /// A business with a preview, a version `n` holding `files` that is current, and one link.
    async fn site(rig: &Rig, name: &str, files: &[(&str, &str)]) -> Site {
        let business = rig.fakes.business.add(name, "Owner", "27831234567");
        let ports = rig.fakes.ports();
        let mut conn = rig.t.app.acquire().await.unwrap();
        let preview = previews::start(&mut conn, &ports, business, &Actor::system())
            .await
            .unwrap();
        let website = store::get(&mut conn, preview)
            .await
            .unwrap()
            .unwrap()
            .website_id;
        add_version(rig, website, files).await;
        let token = token::issue(&mut conn, ports.clock.as_ref(), preview)
            .await
            .unwrap();
        Site {
            preview,
            website,
            token,
        }
    }

    /// Add the next version of a website with these files and make it the current one.
    async fn add_version(rig: &Rig, website: Uuid, files: &[(&str, &str)]) -> i32 {
        let mut conn = rig.t.app.acquire().await.unwrap();
        let sha = rand::random::<[u8; 32]>();
        let (version, created) = db::insert_version(
            &mut conn,
            website,
            &sha,
            files.len() as i32,
            100,
            &json!({}),
            &json!([]),
            1,
            t0(),
        )
        .await
        .unwrap();
        assert!(created);
        for (path, text) in files {
            let ctype = crate::ss::p3::previews::versions::content_type_for_path(path).unwrap();
            rig.files
                .put(
                    &version_key(website, version.n, path),
                    text.as_bytes().to_vec(),
                    ctype,
                )
                .await
                .unwrap();
        }
        db::set_current_version(&mut conn, website, version.id, t0())
            .await
            .unwrap();
        version.n
    }

    async fn get(rig: &Rig, method: Method, path: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        request(rig, method, HOST_NAME, path, &[]).await
    }

    async fn request(
        rig: &Rig,
        method: Method,
        host: &str,
        path: &str,
        extra: &[(&str, &str)],
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, host);
        for (name, value) in extra {
            builder = builder.header(*name, *value);
        }
        let response = rig
            .app
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        (status, headers, body)
    }

    fn header(headers: &HeaderMap, name: impl axum::http::header::AsHeaderName) -> &str {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    }

    const INDEX: &str = "<a href=\"prices.html\">Prices</a><img src=\"assets/p1.jpg\">";

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_relative_links_work_under_token_prefix() {
        let rig = rig().await;
        let s = site(
            &rig,
            "Zodwa Hair Studio",
            &[
                ("index.html", INDEX),
                ("prices.html", "<p>R120</p>"),
                ("assets/p1.jpg", "jpeg bytes"),
            ],
        )
        .await;
        let base = format!("/{}", s.token);
        // The page, by folder and by name.
        let (status, headers, body) = get(&rig, Method::GET, &format!("{base}/")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(String::from_utf8(body).unwrap(), INDEX);
        assert_eq!(header(&headers, CONTENT_TYPE), "text/html; charset=utf-8");
        let (status, _, _) = get(&rig, Method::GET, &format!("{base}/index.html")).await;
        assert_eq!(status, StatusCode::OK);
        // What its relative links name, resolved against the same prefix.
        let (status, headers, body) = get(&rig, Method::GET, &format!("{base}/prices.html")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"<p>R120</p>");
        assert_eq!(header(&headers, CONTENT_TYPE), "text/html; charset=utf-8");
        let (status, headers, body) =
            get(&rig, Method::GET, &format!("{base}/assets/p1.jpg")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"jpeg bytes");
        assert_eq!(header(&headers, CONTENT_TYPE), "image/jpeg");
        // The token alone goes to the folder, so relative links keep the token.
        let (status, headers, _) = get(&rig, Method::GET, &base).await;
        assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
        assert_eq!(header(&headers, LOCATION), format!("{base}/"));
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_revoked_410_unknown_404() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "a")]).await;
        let (status, _, _) = get(&rig, Method::GET, &format!("/{}/", s.token)).await;
        assert_eq!(status, StatusCode::OK);

        // Never made: well-shaped but unknown, and not shaped like a token.
        let unknown = token::mint();
        let (status, _, _) = get(&rig, Method::GET, &format!("/{unknown}/")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = get(&rig, Method::GET, "/short/index.html").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = get(&rig, Method::GET, "/").await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        // Revoked: 410, for the page and for every file.
        let mut conn = rig.t.app.acquire().await.unwrap();
        token::revoke_all(
            &mut conn,
            rig.fakes.ports().clock.as_ref(),
            s.preview,
            RevokeReason::Admin,
        )
        .await
        .unwrap();
        drop(conn);
        for path in ["/", "/index.html", "/missing.html"] {
            let (status, headers, _) = get(&rig, Method::GET, &format!("/{}{path}", s.token)).await;
            assert_eq!(status, StatusCode::GONE, "{path}");
            assert_eq!(header(&headers, CACHE_CONTROL), "no-store");
        }
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_a_closed_preview_is_gone_even_with_a_working_link() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "a")]).await;
        sqlx::query("UPDATE ss_previews SET state = 'closed' WHERE id = $1")
            .bind(s.preview)
            .execute(&rig.t.owner)
            .await
            .unwrap();
        let (status, _, _) = get(&rig, Method::GET, &format!("/{}/", s.token)).await;
        assert_eq!(status, StatusCode::GONE);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_held_back_preview_is_not_served_even_with_a_current_version() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "a")]).await;
        let (status, _, _) = get(&rig, Method::GET, &format!("/{}/", s.token)).await;
        assert_eq!(status, StatusCode::OK);
        sqlx::query(
            "UPDATE ss_previews SET state = 'held_back', held_reason = 'spot_check' WHERE id = $1",
        )
        .bind(s.preview)
        .execute(&rig.t.owner)
        .await
        .unwrap();
        for path in ["/", "/index.html"] {
            let (status, _, body) = get(&rig, Method::GET, &format!("/{}{path}", s.token)).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_ne!(body, b"a", "nothing of the site is served while held back");
        }
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_no_set_cookie_on_any_response() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "a")]).await;
        let unknown = token::mint();
        let paths = [
            format!("/{}/", s.token),
            format!("/{}", s.token),
            format!("/{}/missing.html", s.token),
            format!("/{unknown}/"),
            "/".to_owned(),
            "/nonsense".to_owned(),
        ];
        for path in &paths {
            for method in [Method::GET, Method::HEAD, Method::POST] {
                // A request that carries a cookie changes nothing and is not echoed or set.
                let (_, headers, _) = request(
                    &rig,
                    method.clone(),
                    HOST_NAME,
                    path,
                    &[("cookie", "session=abc; theme=dark")],
                )
                .await;
                assert!(
                    headers.get(SET_COOKIE).is_none(),
                    "{method} {path} set a cookie"
                );
            }
        }
        // The Cookie header is never read: the same answer with and without it.
        let with = request(
            &rig,
            Method::GET,
            HOST_NAME,
            &format!("/{}/", s.token),
            &[(COOKIE.as_str(), "a=b")],
        )
        .await;
        let without = get(&rig, Method::GET, &format!("/{}/", s.token)).await;
        assert_eq!((with.0, with.2), (without.0, without.2));
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_csp_header_exact() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "a")]).await;
        assert_eq!(
            CSP,
            "default-src 'self' data:; script-src 'self'; connect-src 'none'; form-action 'none'; frame-ancestors 'none'"
        );
        let unknown = token::mint();
        // The same headers on a file, a 404, a 410's sibling, a redirect and a 405.
        for (method, path) in [
            (Method::GET, format!("/{}/", s.token)),
            (Method::GET, format!("/{}/nope.html", s.token)),
            (Method::GET, format!("/{unknown}/")),
            (Method::GET, format!("/{}", s.token)),
            (Method::POST, format!("/{}/", s.token)),
            (Method::GET, "/".to_owned()),
        ] {
            let (_, headers, _) = get(&rig, method.clone(), &path).await;
            assert_eq!(
                header(&headers, CONTENT_SECURITY_POLICY),
                CSP,
                "{method} {path}"
            );
            assert_eq!(header(&headers, "x-robots-tag"), "noindex", "{path}");
            assert_eq!(header(&headers, REFERRER_POLICY), "no-referrer", "{path}");
            assert_eq!(
                header(&headers, "x-content-type-options"),
                "nosniff",
                "{path}"
            );
        }
        let (_, headers, _) = get(&rig, Method::GET, &format!("/{}/", s.token)).await;
        assert_eq!(header(&headers, CACHE_CONTROL), "private, max-age=60");
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_path_traversal_404() {
        let rig = rig().await;
        let a = site(&rig, "A", &[("index.html", "secret of A")]).await;
        let b = site(
            &rig,
            "B",
            &[("index.html", "secret of B"), ("private.html", "b only")],
        )
        .await;
        // Token A can never read B's files, however the path is spelled.
        let attempts = [
            format!("/{}/../{}/index.html", a.token, b.token),
            format!("/{}/%2e%2e/{}/index.html", a.token, b.token),
            format!("/{}/%2E%2E/{}/index.html", a.token, b.token),
            format!("/{}/.%2e/{}/index.html", a.token, b.token),
            format!("/{}/..%2f{}/index.html", a.token, b.token),
            format!("/{}/%2e%2e%2f{}/index.html", a.token, b.token),
            format!("/{}/..%5c{}/index.html", a.token, b.token),
            format!("/{}//{}/index.html", a.token, b.token),
            format!("/{}/./index.html", a.token),
            format!("/{}/..", a.token),
            format!("/{}/../", a.token),
            format!("/{}/%00", a.token),
            format!("/{}/index.html%00.png", a.token),
        ];
        for path in attempts {
            let (status, _, body) = get(&rig, Method::GET, &path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(!String::from_utf8_lossy(&body).contains("secret"), "{path}");
        }
        // And each token still reads its own.
        let (_, _, body) = get(&rig, Method::GET, &format!("/{}/", a.token)).await;
        assert_eq!(body, b"secret of A");
        let (_, _, body) = get(&rig, Method::GET, &format!("/{}/", b.token)).await;
        assert_eq!(body, b"secret of B");
        // A's version holds no private.html: B's file is not served under A's token.
        let (status, _, _) = get(&rig, Method::GET, &format!("/{}/private.html", a.token)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_only_current_version_served() {
        let rig = rig().await;
        let s = site(
            &rig,
            "A",
            &[("index.html", "one"), ("old-only.html", "only in v1")],
        )
        .await;
        let (status, _, body) =
            get(&rig, Method::GET, &format!("/{}/old-only.html", s.token)).await;
        assert_eq!(
            (status, body.as_slice()),
            (StatusCode::OK, b"only in v1".as_slice())
        );
        let n = add_version(&rig, s.website, &[("index.html", "two")]).await;
        assert_eq!(n, 2);
        let (status, _, body) = get(&rig, Method::GET, &format!("/{}/", s.token)).await;
        assert_eq!(
            (status, body.as_slice()),
            (StatusCode::OK, b"two".as_slice())
        );
        let (status, _, _) = get(&rig, Method::GET, &format!("/{}/old-only.html", s.token)).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "a file only in version 1 is not served"
        );
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_head_and_range() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "twelve bytes")]).await;
        let path = format!("/{}/index.html", s.token);
        let (status, get_headers, body) = get(&rig, Method::GET, &path).await;
        assert_eq!((status, body.len()), (StatusCode::OK, 12));
        // HEAD: the headers of the GET, no body.
        let (status, head_headers, body) = get(&rig, Method::HEAD, &path).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.is_empty());
        assert_eq!(header(&head_headers, CONTENT_LENGTH), "12");
        for name in [CONTENT_TYPE, CACHE_CONTROL, CONTENT_SECURITY_POLICY] {
            assert_eq!(header(&head_headers, &name), header(&get_headers, &name));
        }
        // Range is not supported: the whole file answers and the host says so.
        let (status, headers, body) = request(
            &rig,
            Method::GET,
            HOST_NAME,
            &path,
            &[(RANGE.as_str(), "bytes=0-3")],
        )
        .await;
        assert_eq!((status, body.len()), (StatusCode::OK, 12));
        assert_eq!(header(&headers, ACCEPT_RANGES), "none");
        // Any other method is 405 and names what is allowed.
        for method in [
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::PATCH,
            Method::OPTIONS,
        ] {
            let (status, headers, _) = get(&rig, method.clone(), &path).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
            assert_eq!(header(&headers, ALLOW), "GET, HEAD");
        }
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_only_allowlisted_extensions_and_other_hosts_are_untouched() {
        let rig = rig().await;
        let s = site(&rig, "A", &[("index.html", "a")]).await;
        // A file with an extension off the allowlist is never served, even if it is in the store.
        rig.files.seed(
            &version_key(s.website, 1, "run.js"),
            b"alert(1)",
            "application/javascript",
        );
        let (status, _, _) = get(&rig, Method::GET, &format!("/{}/run.js", s.token)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // The host name matches like the configured hosts (case, default port, trailing dot).
        for host in [
            "PREVIEW.example.test",
            "preview.example.test:443",
            "preview.example.test.",
        ] {
            let (status, _, _) =
                request(&rig, Method::GET, host, &format!("/{}/", s.token), &[]).await;
            assert_eq!(status, StatusCode::OK, "{host}");
        }
        // Another host never reaches the origin: the inner router answers, no preview headers.
        let (status, headers, body) = request(
            &rig,
            Method::GET,
            "other.example.test",
            &format!("/{}/", s.token),
            &[],
        )
        .await;
        assert_eq!(
            (status, body.as_slice()),
            (StatusCode::OK, b"inner router".as_slice())
        );
        assert!(headers.get(CONTENT_SECURITY_POLICY).is_none());
        // And the preview host never reaches the inner router.
        let (status, _, body) = get(&rig, Method::GET, "/api/ss/anything").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_ne!(body, b"inner router");
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_a_preview_without_a_version_is_404() {
        let rig = rig().await;
        let business = rig.fakes.business.add("A", "Owner", "27831234567");
        let ports = rig.fakes.ports();
        let mut conn = rig.t.app.acquire().await.unwrap();
        let preview = previews::start(&mut conn, &ports, business, &Actor::system())
            .await
            .unwrap();
        let token = token::issue(&mut conn, ports.clock.as_ref(), preview)
            .await
            .unwrap();
        drop(conn);
        let (status, _, _) = get(&rig, Method::GET, &format!("/{token}/")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    /// The link lookup at 10 times launch size: 5,000 websites, previews and links (with versions),
    /// measured with EXPLAIN (ANALYZE, BUFFERS) on the real statement. Four primary-key probes, no
    /// Seq Scan, a handful of shared buffers.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn origin_lookup_cost_shape_at_ten_times_launch_size() {
        let t = TestDb::new().await;
        t.seed_websites(5_000).await;
        t.seed_previews(5_000).await;
        sqlx::query(
            "UPDATE ss_websites w SET current_version_id = v.id \
             FROM ss_website_versions v WHERE v.website_id = w.id",
        )
        .execute(&t.owner)
        .await
        .unwrap();
        sqlx::query("VACUUM (ANALYZE) ss_websites")
            .execute(&t.owner)
            .await
            .unwrap();
        let id: String =
            sqlx::query_scalar("SELECT id::text FROM ss_previews WHERE state = 'sent' LIMIT 1")
                .fetch_one(&t.owner)
                .await
                .unwrap();
        let hash = token::hash(&id).to_vec();
        let mut conn = t.owner.acquire().await.unwrap();
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS, FORMAT TEXT) {}",
            crate::ss::p3::previews::origin::ORIGIN_LOOKUP_SQL
        )))
        .bind(hash)
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        let plan = lines.join("\n");
        let ms = lines
            .iter()
            .find_map(|l| l.strip_prefix("Execution Time: "))
            .and_then(|l| l.strip_suffix(" ms"))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(f64::MAX);
        println!("--- origin lookup: {ms} ms\n{plan}");
        assert!(
            !plan.contains("Seq Scan"),
            "the lookup scans a table:\n{plan}"
        );
        assert!(plan.contains("ss_preview_tokens_pkey"), "{plan}");
        let hit: u64 = plan
            .lines()
            .find_map(|l| l.trim().strip_prefix("Buffers: shared hit="))
            .and_then(|l| l.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        assert!(hit < 40, "the lookup touched {hit} buffers:\n{plan}");
        let bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(ms < bar, "the lookup took {ms} ms (bar {bar} ms)");
    }
}
