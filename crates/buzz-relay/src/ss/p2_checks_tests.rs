//! P2-T33: the Outscraper and Logo.dev checks against a local mock server (no real API, no real key).
//!
//! The Postgres test (two failures, one alert) sits in the `postgres_tests` module and is
//! `#[ignore = "requires Postgres"]`: the Postgres lane runs it with `--run-ignored ignored-only`.

use std::time::{Duration, Instant};

use serde_json::json;

use super::connections::logo_dev::{self, LogoDevCheck};
use super::connections::outscraper::OutscraperCheck;
use super::connections::probe::mock::{self, Answer};
use super::connections::{CheckResult, ConnectionKind, HealthCheck};

const KEY: &str = "os-secret-key-0123456789";
const TOKEN: &str = "pk_logo_secret_token_0123";

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

fn balance(amount: f64) -> Answer {
    Answer::json(
        200,
        json!({"balance": amount, "account_status": "valid", "upcoming_invoice": {}}),
    )
}

async fn outscraper(answer: Answer) -> (CheckResult, mock::Mock) {
    let (base, mock) = mock::start().await;
    mock.on("GET /profile/balance", answer);
    let result = OutscraperCheck::with_base(&base)
        .check(Some(KEY), &json!({}))
        .await;
    (result, mock)
}

async fn logo(answer: Answer) -> (CheckResult, mock::Mock) {
    let (base, mock) = mock::start().await;
    mock.on(&format!("GET /{}", logo_dev::CHECK_DOMAIN), answer);
    let result = LogoDevCheck::with_base(&base)
        .check(Some(TOKEN), &json!({}))
        .await;
    (result, mock)
}

/// Guard: every failure code of the two checks, produced by its own mock reply, and a healthy
/// account for each.
#[tokio::test]
async fn check_codes() {
    // Outscraper.
    let (ok, mock) = outscraper(balance(41.5)).await;
    assert_eq!(
        ok,
        CheckResult::Ok {
            detail: json!({"balance": 41.5})
        }
    );
    let seen = mock.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].method, "GET");
    assert_eq!(seen[0].uri, "/profile/balance");
    assert_eq!(mock.count("POST"), 0, "an account read starts no search");
    for status in [401, 403] {
        let (result, _) = outscraper(Answer::json(status, json!({"error": true}))).await;
        assert_eq!(result, failed("key_rejected"), "{status}");
    }
    for amount in [0.0, -3.0] {
        let (result, _) = outscraper(balance(amount)).await;
        assert_eq!(result, failed("no_balance"), "{amount}");
    }
    for status in [429, 500, 503] {
        let (result, _) = outscraper(Answer::json(status, json!({}))).await;
        assert_eq!(result, failed("unreachable"), "{status}");
    }
    let (result, _) = outscraper(Answer::json(200, json!({"nothing": true}))).await;
    assert_eq!(result, failed("unreachable"), "no readable balance");
    // A postpaid account is billed by invoice: a zero or missing balance is fine, not "no_balance".
    for body in [
        json!({"balance": 0, "account_status": "active", "upcoming_invoice": {"amount_due": 1200}}),
        json!({"balance": 0.0, "account_status": "valid", "collection_method": "send_invoice"}),
        json!({"account_status": "Active", "collection_method": "charge_automatically"}),
        json!({"account_status": "active"}),
    ] {
        let (result, _) = outscraper(Answer::json(200, body.clone())).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"postpaid": true})
            },
            "{body}"
        );
    }
    // A prepaid account at zero is still out of money, even with an account status.
    let (result, _) = outscraper(Answer::json(
        200,
        json!({"balance": 0, "account_status": "active"}),
    ))
    .await;
    assert_eq!(result, failed("no_balance"));
    let (result, _) = outscraper(Answer::json(404, json!({}))).await;
    assert_eq!(result, failed("unreachable"), "an odd answer");
    // A status that is not an active one is not healthy, prepaid or postpaid, with or without a balance.
    for body in [
        json!({"balance": 41.5, "account_status": "suspended"}),
        json!({"balance": 41.5, "account_status": "closed"}),
        json!({"balance": 41.5, "account_status": "something_new"}),
        json!({"account_status": "suspended"}),
        json!({"balance": 0, "account_status": "closed", "upcoming_invoice": {"amount_due": 1200}}),
        json!({"balance": 0, "account_status": "unknown", "collection_method": "send_invoice"}),
    ] {
        let (result, _) = outscraper(Answer::json(200, body.clone())).await;
        assert_eq!(result, failed("account_not_active"), "{body}");
    }
    // Postpaid with no status at all is not trusted either.
    for body in [
        json!({"balance": 0, "upcoming_invoice": {"amount_due": 1200}}),
        json!({"collection_method": "send_invoice"}),
    ] {
        let (result, _) = outscraper(Answer::json(200, body.clone())).await;
        assert_eq!(result, failed("account_not_active"), "{body}");
    }

    // Logo.dev.
    let (ok, mock) = logo(Answer::json(200, json!({}))).await;
    assert_eq!(
        ok,
        CheckResult::Ok {
            detail: json!({"domain": logo_dev::CHECK_DOMAIN})
        }
    );
    assert_eq!(mock.requests().len(), 1);
    for status in [401, 403] {
        let (result, _) = logo(Answer::json(status, json!({}))).await;
        assert_eq!(result, failed("token_rejected"), "{status}");
    }
    for status in [429, 500, 503, 404] {
        let (result, _) = logo(Answer::json(status, json!({}))).await;
        assert_eq!(result, failed("unreachable"), "{status}");
    }
}

/// Guard: no answer in time is `unreachable`, and the real wait is ten seconds.
#[tokio::test]
async fn ten_seconds_without_an_answer_is_unreachable() {
    let (base, mock) = mock::start().await;
    mock.on("GET /profile/balance", Answer::hang());
    mock.on(&format!("GET /{}", logo_dev::CHECK_DOMAIN), Answer::hang());
    let short = Duration::from_millis(200);
    let started = Instant::now();
    let o = OutscraperCheck::with_base(&base).with_timeout(short);
    assert_eq!(o.check(Some(KEY), &json!({})).await, failed("unreachable"));
    let l = LogoDevCheck::with_base(&base).with_timeout(short);
    assert_eq!(
        l.check(Some(TOKEN), &json!({})).await,
        failed("unreachable")
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        OutscraperCheck::with_base(&base).timeout(),
        Duration::from_secs(10)
    );
    assert_eq!(
        LogoDevCheck::with_base(&base).timeout(),
        Duration::from_secs(10)
    );
}

/// Guard: a refused connection is `unreachable`, a refused base address makes no request and fails
/// closed.
#[tokio::test]
async fn refused_connections_and_bad_bases_fail_closed() {
    assert_eq!(
        OutscraperCheck::with_base("http://127.0.0.1:1")
            .check(Some(KEY), &json!({}))
            .await,
        failed("unreachable")
    );
    assert_eq!(
        LogoDevCheck::with_base("http://127.0.0.1:1")
            .check(Some(TOKEN), &json!({}))
            .await,
        failed("unreachable")
    );
    for bad in ["http://example.test", "ftp://example.test", "not a url"] {
        assert_eq!(
            OutscraperCheck::with_base(bad)
                .check(Some(KEY), &json!({}))
                .await,
            failed("base_url_invalid")
        );
        assert_eq!(
            LogoDevCheck::with_base(bad)
                .check(Some(TOKEN), &json!({}))
                .await,
            failed("base_url_invalid")
        );
    }
}

/// Guard: Outscraper's key travels in a header only; Logo.dev's token is in the URL it asks (that is
/// how Logo.dev takes it) and nowhere else.
#[tokio::test]
async fn the_key_is_in_the_header_and_the_token_in_the_logo_url_only() {
    let (_, mock) = outscraper(balance(5.0)).await;
    for seen in mock.requests() {
        assert!(!seen.uri.contains(KEY), "{}", seen.uri);
        assert!(!seen.body.contains(KEY));
    }
    let (_, mock) = logo(Answer::json(200, json!({}))).await;
    let seen = mock.requests();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].uri.contains(&format!("token={TOKEN}")),
        "{}",
        seen[0].uri
    );
    assert!(!seen[0].body.contains(TOKEN));
}

/// Guard: a redirect is not followed, so the key is never replayed to another host.
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let (base, mock) = mock::start().await;
    let (other, other_mock) = mock::start().await;
    mock.on(
        "GET /profile/balance",
        Answer::redirect(&format!("{other}/profile/balance")),
    );
    other_mock.on("GET /profile/balance", balance(9.0));
    let result = OutscraperCheck::with_base(&base)
        .check(Some(KEY), &json!({}))
        .await;
    assert_ne!(
        result,
        CheckResult::Ok {
            detail: json!({"balance": 9.0})
        }
    );
    assert!(other_mock.requests().is_empty());
}

#[test]
fn the_kinds_are_outscraper_and_logo_dev() {
    assert_eq!(
        OutscraperCheck::with_base("https://example.test").kind(),
        ConnectionKind::Outscraper
    );
    assert_eq!(
        LogoDevCheck::with_base("https://example.test").kind(),
        ConnectionKind::LogoDev
    );
}

#[test]
fn the_base_variables_are_read_in_p2_config() {
    use super::connections::probe::base_from;
    use super::p2_config::*;
    let none = |_: &str| None;
    assert_eq!(
        base_from(none, OUTSCRAPER_BASE_VAR, OUTSCRAPER_DEFAULT_BASE).as_deref(),
        Some("https://api.outscraper.com")
    );
    assert_eq!(
        base_from(none, LOGO_DEV_BASE_VAR, LOGO_DEV_DEFAULT_BASE).as_deref(),
        Some("https://img.logo.dev")
    );
    let set = |_: &str| Some("http://127.0.0.1:9999/".to_owned());
    assert_eq!(
        base_from(set, LOGO_DEV_BASE_VAR, LOGO_DEV_DEFAULT_BASE).as_deref(),
        Some("http://127.0.0.1:9999")
    );
    let bad = |_: &str| Some("http://evil.example".to_owned());
    assert_eq!(
        base_from(bad, OUTSCRAPER_BASE_VAR, OUTSCRAPER_DEFAULT_BASE),
        None
    );
    assert_eq!(OUTSCRAPER_BASE_VAR, "SS_OUTSCRAPER_API_BASE");
    assert_eq!(LOGO_DEV_BASE_VAR, "SS_LOGO_DEV_BASE");
}

mod postgres_tests {
    use std::sync::Arc;

    use sqlx::Row;

    use super::*;
    use crate::ss::connections::scheduler::Scheduler;
    use crate::ss::connections::{save, Checks};
    use crate::ss::test_support::TestApp;

    async fn count_alerts(t: &TestApp, kind: &str) -> i64 {
        sqlx::query(
            "SELECT count(*) AS n FROM ss_alerts \
             WHERE kind = 'connection_needs_attention' AND target = $1",
        )
        .bind(kind)
        .fetch_one(&t.db.owner)
        .await
        .expect("count alerts")
        .get("n")
    }

    async fn status(t: &TestApp, kind: &str) -> (String, i32) {
        let row =
            sqlx::query("SELECT status, consecutive_failures FROM ss_connections WHERE kind = $1")
                .bind(kind)
                .fetch_one(&t.db.owner)
                .await
                .expect("read the account");
        (row.get("status"), row.get("consecutive_failures"))
    }

    async fn tick_when_due(t: &TestApp) {
        sqlx::query(
            "UPDATE ss_connections SET last_checked_at = now() - interval '1 day' \
             WHERE status <> 'not_connected'",
        )
        .execute(&t.db.owner)
        .await
        .expect("make the accounts due");
        Scheduler::new(Arc::clone(&t.connections))
            .tick()
            .await
            .expect("a tick");
    }

    /// Guard: the real checks, through the Phase 1 scheduler, record the failure threshold and open
    /// exactly one "needs attention" alert (and one activity line) for each account, however many more
    /// checks fail after it.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn two_failures_need_attention_once() {
        let (base, mock) = mock::start().await;
        mock.on(
            "GET /profile/balance",
            Answer::json(401, json!({"error": true})),
        );
        mock.on(
            &format!("GET /{}", logo_dev::CHECK_DOMAIN),
            Answer::json(401, json!({})),
        );
        let checks = Checks::new()
            .with(Arc::new(OutscraperCheck::with_base(&base)))
            .with(Arc::new(LogoDevCheck::with_base(&base)));
        let t = TestApp::with_checks(checks).await;
        for (kind, key) in [
            (ConnectionKind::Outscraper, KEY),
            (ConnectionKind::LogoDev, TOKEN),
        ] {
            save(&t.connections, t.owner_admin.id, kind, Some(key), None)
                .await
                .expect("save a key");
        }

        tick_when_due(&t).await;
        for kind in ["outscraper", "logo_dev"] {
            assert_eq!(status(&t, kind).await, ("checking".to_owned(), 1), "{kind}");
            assert_eq!(count_alerts(&t, kind).await, 0, "{kind}");
        }
        tick_when_due(&t).await;
        tick_when_due(&t).await;
        for (kind, code) in [
            ("outscraper", "key_rejected"),
            ("logo_dev", "token_rejected"),
        ] {
            let (state, failures) = status(&t, kind).await;
            assert_eq!(state, "needs_attention", "{kind}");
            assert_eq!(failures, 3, "{kind}");
            assert_eq!(
                count_alerts(&t, kind).await,
                1,
                "{kind}: one alert, not one per failure"
            );
            let code_now: Option<String> =
                sqlx::query_scalar("SELECT last_error_code FROM ss_connections WHERE kind = $1")
                    .bind(kind)
                    .fetch_one(&t.db.owner)
                    .await
                    .expect("code");
            assert_eq!(code_now.as_deref(), Some(code));
            let lines: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM audit_log \
                 WHERE action = 'connection.needs_attention' AND target_id = $1",
            )
            .bind(kind)
            .fetch_one(&t.db.owner)
            .await
            .expect("lines");
            assert_eq!(lines, 1, "{kind}: one activity line");
        }
    }
}

/// Guard: the Outscraper key header is marked sensitive (so a debug print of the request never shows
/// it), and a key a header cannot carry is a rejected key rather than a panic.
#[test]
fn the_outscraper_key_header_is_sensitive() {
    let header = super::connections::outscraper::key_header(KEY).expect("a header");
    assert!(header.is_sensitive());
    assert_eq!(header.to_str().unwrap(), KEY);
    assert!(super::connections::outscraper::key_header("bad\nkey").is_none());
}
