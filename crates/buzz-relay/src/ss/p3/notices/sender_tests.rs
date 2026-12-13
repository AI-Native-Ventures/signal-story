//! Proofs for the WhatsApp sender (notices and sign-in codes).
//!
//! Meta is a local stub server that records every request, so what reaches "Graph" is what is
//! asserted, byte for byte. No real WhatsApp, no real key. The Postgres-backed proofs sit in
//! `postgres_tests` (they need `BUZZ_TEST_DATABASE_URL`).

use std::collections::{HashSet, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use ss_notices::NoticeKind;
use tower::ServiceExt;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::code_sender::{CodeSendError, CodeSender, InstalledCodeSender, WhatsappCodeSender};
use super::whatsapp_sender::{
    backoff_after, capture_of, template_payload, test_router, CachedLines, CaptureGraph, FixedLine,
    LineError, ReqwestTemplateGraph, SendAlerts, SendingLine, SendingLines, StopListCheck,
    TemplateGraph, TestModeCheck, TestOutbox, WhatsappCore, WhatsappNoticeSender,
};
use super::{NoticeSender, PortError, SendOutcome, SendRequest};

const TOKEN: &str = "EAAB-SECRET-GRAPH-TOKEN-0123456789";
const PHONE_ID: &str = "100200300400";
const THABO: &str = "27825550142";

// ---- the stub Meta ----------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Seen {
    path: String,
    authorization: String,
    body: Value,
}

enum Reply {
    /// 200 with a message id.
    Ok,
    /// Another status and body.
    Status(u16, Value),
    /// 400 whose Meta message repeats the Authorization header (a hostile or careless answer).
    EchoAuthorization,
    /// 200 with no message id.
    NoId,
    /// Never answers within the client's timeout.
    Hang,
}

#[derive(Clone, Default)]
struct StubState {
    seen: Arc<Mutex<Vec<Seen>>>,
    script: Arc<Mutex<VecDeque<Reply>>>,
}

async fn stub_handler(
    State(state): State<StubState>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let authorization = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    state.seen.lock().unwrap().push(Seen {
        path: uri.path().to_owned(),
        authorization: authorization.clone(),
        body,
    });
    let reply = state.script.lock().unwrap().pop_front();
    match reply.unwrap_or(Reply::Ok) {
        Reply::Ok => Json(json!({"messages": [{"id": "wamid.STUB1"}]})).into_response(),
        Reply::NoId => Json(json!({"messages": []})).into_response(),
        Reply::Status(code, body) => (StatusCode::from_u16(code).unwrap(), Json(body)).into_response(),
        Reply::EchoAuthorization => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": {"message": format!("bad credentials {authorization}"), "code": 100}})),
        )
            .into_response(),
        Reply::Hang => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Json(json!({"messages": [{"id": "late"}]})).into_response()
        }
    }
}

struct Stub {
    url: String,
    state: StubState,
}

impl Stub {
    async fn start() -> Self {
        let state = StubState::default();
        let app = Router::new()
            .route("/{version}/{phone}/messages", post(stub_handler))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self { url, state }
    }

    fn reply(&self, reply: Reply) {
        self.state.script.lock().unwrap().push_back(reply);
    }

    fn requests(&self) -> Vec<Seen> {
        self.state.seen.lock().unwrap().clone()
    }
}

// ---- fakes ---------------------------------------------------------------------------------

#[derive(Default)]
struct FakeLines {
    calls: AtomicUsize,
    forgets: AtomicUsize,
    none: AtomicBool,
}

#[async_trait]
impl SendingLines for FakeLines {
    async fn line(&self) -> Result<Arc<SendingLine>, LineError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.none.load(Ordering::SeqCst) {
            return Err(LineError::NoNumber);
        }
        Ok(Arc::new(SendingLine {
            phone_number_id: PHONE_ID.to_owned(),
            token: Zeroizing::new(TOKEN.to_owned()),
        }))
    }

    fn forget(&self) {
        self.forgets.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeStopList {
    stopped: Mutex<HashSet<String>>,
    broken: AtomicBool,
    asked: AtomicUsize,
}

#[async_trait]
impl StopListCheck for FakeStopList {
    async fn is_stop_listed(&self, person_key: &str) -> Result<bool, PortError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.broken.load(Ordering::SeqCst) {
            return Err("the stop list is down".into());
        }
        Ok(self.stopped.lock().unwrap().contains(person_key))
    }
}

#[derive(Default)]
struct FakeTestMode(AtomicBool);

#[async_trait]
impl TestModeCheck for FakeTestMode {
    async fn is_on(&self) -> Result<bool, PortError> {
        Ok(self.0.load(Ordering::SeqCst))
    }
}

#[derive(Default)]
struct RecordingAlerts {
    raised: Mutex<Vec<Value>>,
    cleared: AtomicUsize,
}

#[async_trait]
impl SendAlerts for RecordingAlerts {
    async fn raise(&self, detail: Value) {
        self.raised.lock().unwrap().push(detail);
    }

    async fn clear(&self) {
        self.cleared.fetch_add(1, Ordering::SeqCst);
    }
}

struct Rig {
    stub: Stub,
    lines: Arc<FakeLines>,
    stop: Arc<FakeStopList>,
    test_mode: Arc<FakeTestMode>,
    alerts: Arc<RecordingAlerts>,
    sender: WhatsappNoticeSender,
    codes: WhatsappCodeSender,
}

impl Rig {
    async fn new() -> Self {
        Self::with_timeout(Duration::from_secs(10)).await
    }

    async fn with_timeout(timeout: Duration) -> Self {
        let stub = Stub::start().await;
        let lines = Arc::new(FakeLines::default());
        let core = WhatsappCore {
            lines: Arc::clone(&lines) as Arc<dyn SendingLines>,
            graph: Arc::new(ReqwestTemplateGraph::with_base(&stub.url, timeout)),
        };
        let stop = Arc::new(FakeStopList::default());
        let test_mode = Arc::new(FakeTestMode::default());
        let alerts = Arc::new(RecordingAlerts::default());
        let sender = WhatsappNoticeSender::new(
            core.clone(),
            Arc::clone(&stop) as Arc<dyn StopListCheck>,
            Arc::clone(&test_mode) as Arc<dyn TestModeCheck>,
            Arc::clone(&alerts) as Arc<dyn SendAlerts>,
        );
        Self {
            stub,
            lines,
            stop,
            test_mode,
            alerts,
            sender,
            codes: WhatsappCodeSender::new(core),
        }
    }
}

fn preview_ready(attempt: i32) -> SendRequest {
    SendRequest {
        notice: Uuid::new_v4(),
        person_key: THABO.to_owned(),
        business_id: None,
        kind: NoticeKind::PreviewReady,
        template: "ss_preview_ready",
        vars: vec!["Thabo".into(), "Kasi Coals".into()],
        token: "LINK-TOKEN-abc123".into(),
        link: "https://my.example/n/LINK-TOKEN-abc123".into(),
        attempt,
    }
}

// ---- tests ---------------------------------------------------------------------------------

/// The Graph request for a preview-ready notice: template, language, the two body parameters and
/// the button's URL parameter, which is the notice link token. Sent with the bearer token to the
/// sending number's messages path.
#[tokio::test]
async fn preview_ready_reaches_graph_with_body_and_button_parameters() {
    let rig = Rig::new().await;
    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert_eq!(
        outcome,
        SendOutcome::Sent {
            provider_ref: Some("wamid.STUB1".into())
        }
    );
    let seen = rig.stub.requests();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].path, format!("/v23.0/{PHONE_ID}/messages"));
    assert_eq!(seen[0].authorization, format!("Bearer {TOKEN}"));
    assert_eq!(
        seen[0].body,
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": THABO,
            "type": "template",
            "template": {
                "name": "ss_preview_ready",
                "language": {"code": "en"},
                "components": [
                    {"type": "body", "parameters": [
                        {"type": "text", "text": "Thabo"},
                        {"type": "text", "text": "Kasi Coals"},
                    ]},
                    {"type": "button", "sub_type": "url", "index": "0", "parameters": [
                        {"type": "text", "text": "LINK-TOKEN-abc123"},
                    ]},
                ],
            },
        })
    );
}

/// A template with no button (the website-live one has one; a button-less template would not get
/// a button component) and the capture reader agree with the builder.
#[test]
fn the_button_component_is_added_only_when_there_is_a_parameter() {
    let template = ss_notices::template_for(NoticeKind::PreviewReady).unwrap();
    let with = template_payload(THABO, template, &["A".into(), "B".into()], Some("tok"));
    let without = template_payload(THABO, template, &["A".into(), "B".into()], None);
    assert_eq!(with["template"]["components"].as_array().unwrap().len(), 2);
    assert_eq!(
        without["template"]["components"].as_array().unwrap().len(),
        1
    );
    let captured = capture_of(&with).unwrap();
    assert_eq!(captured.button_parameter.as_deref(), Some("tok"));
    assert_eq!(captured.body_parameters, vec!["A", "B"]);
    assert_eq!(captured.template, "ss_preview_ready");
    assert_eq!(captured.language, "en");
    assert_eq!(capture_of(&without).unwrap().button_parameter, None);
}

/// A stop-listed number's notice never reaches Graph; the sign-in code to the same number does (the
/// person asked for it).
#[tokio::test]
async fn stop_listed_never_reaches_graph() {
    let rig = Rig::new().await;
    rig.stop.stopped.lock().unwrap().insert(THABO.to_owned());

    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert_eq!(
        outcome,
        SendOutcome::Skip {
            reason: "stop_list".into()
        }
    );
    assert_eq!(rig.stub.requests().len(), 0, "nothing reached Graph");

    rig.codes
        .send_code(THABO, "482913")
        .await
        .expect("a code goes to a stopped number");
    assert_eq!(rig.stub.requests().len(), 1, "the code reached Graph");
}

/// When the stop list cannot answer the notice is not sent on a guess: it waits and tries again.
#[tokio::test]
async fn a_stop_list_that_cannot_answer_is_not_a_yes() {
    let rig = Rig::new().await;
    rig.stop.broken.store(true, Ordering::SeqCst);
    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert!(
        matches!(&outcome, SendOutcome::Retry { after, .. } if *after == Duration::from_secs(60)),
        "{outcome:?}"
    );
    assert_eq!(rig.stub.requests().len(), 0);
    // And on the last attempt it fails visibly instead of waiting forever.
    let last = rig.sender.send(&preview_ready(5)).await;
    assert!(matches!(last, SendOutcome::Fail { .. }), "{last:?}");
    assert_eq!(rig.stub.requests().len(), 0);
}

/// Meta error 131026 (the number cannot receive WhatsApp): skipped as undeliverable, one Graph
/// call, no retry.
#[tokio::test]
async fn undeliverable_is_skipped_and_never_retried() {
    let rig = Rig::new().await;
    rig.stub.reply(Reply::Status(
        400,
        json!({"error": {"message": "Message undeliverable", "code": 131026}}),
    ));
    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert_eq!(
        outcome,
        SendOutcome::Skip {
            reason: "undeliverable".into()
        }
    );
    assert_eq!(rig.stub.requests().len(), 1);
    assert!(rig.alerts.raised.lock().unwrap().is_empty(), "not an alert");
}

/// HTTP 429 and 5xx retry with 1 minute, 5 minutes, 30 minutes, and the fifth attempt is the last:
/// it fails and raises the alert once.
#[tokio::test]
async fn busy_answers_retry_with_backoff_then_alert_on_the_fifth_attempt() {
    assert_eq!(backoff_after(1), Duration::from_secs(60));
    assert_eq!(backoff_after(2), Duration::from_secs(300));
    assert_eq!(backoff_after(3), Duration::from_secs(1800));
    assert_eq!(backoff_after(4), Duration::from_secs(1800));

    for status in [429_u16, 500, 502, 503] {
        let rig = Rig::new().await;
        for (attempt, minutes) in [(1, 1), (2, 5), (3, 30), (4, 30)] {
            rig.stub.reply(Reply::Status(status, json!({})));
            let outcome = rig.sender.send(&preview_ready(attempt)).await;
            match outcome {
                SendOutcome::Retry { after, error } => {
                    assert_eq!(
                        after,
                        Duration::from_secs(minutes * 60),
                        "{status} attempt {attempt}"
                    );
                    assert!(error.contains(&status.to_string()), "{error}");
                }
                other => panic!("{status} attempt {attempt}: {other:?}"),
            }
        }
        assert!(
            rig.alerts.raised.lock().unwrap().is_empty(),
            "no alert while retrying"
        );
        rig.stub.reply(Reply::Status(status, json!({})));
        let last = rig.sender.send(&preview_ready(5)).await;
        assert!(
            matches!(&last, SendOutcome::Fail { reason, .. } if reason == "attempts_exhausted"),
            "{last:?}"
        );
        let raised = rig.alerts.raised.lock().unwrap().clone();
        assert_eq!(raised.len(), 1, "one alert on the fifth failure");
        assert_eq!(raised[0]["reason"], "attempts_exhausted");
        assert_eq!(rig.stub.requests().len(), 5);
    }
}

/// A good send after an alert clears it, once; later good sends do not touch the table.
#[tokio::test]
async fn a_good_send_clears_the_alert_once() {
    let rig = Rig::new().await;
    rig.stub.reply(Reply::Status(500, json!({})));
    let _ = rig.sender.send(&preview_ready(5)).await;
    assert_eq!(rig.alerts.raised.lock().unwrap().len(), 1);
    for _ in 0..3 {
        assert!(matches!(
            rig.sender.send(&preview_ready(1)).await,
            SendOutcome::Sent { .. }
        ));
    }
    assert_eq!(rig.alerts.cleared.load(Ordering::SeqCst), 1);
}

/// Test mode: notices are skipped with `test_mode` and make zero Graph calls; a sign-in code is
/// still sent (a code is the person's own request, not agent work).
#[tokio::test]
async fn test_mode_suppresses_notices_not_codes() {
    let rig = Rig::new().await;
    rig.test_mode.0.store(true, Ordering::SeqCst);
    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert_eq!(
        outcome,
        SendOutcome::Skip {
            reason: "test_mode".into()
        }
    );
    assert_eq!(rig.stub.requests().len(), 0);
    rig.codes
        .send_code(THABO, "482913")
        .await
        .expect("the code still goes");
    assert_eq!(rig.stub.requests().len(), 1);
}

/// The code goes out as Meta's authentication template: the code is the body parameter and the
/// copy-code button's parameter.
#[tokio::test]
async fn the_code_uses_the_authentication_template() {
    let rig = Rig::new().await;
    rig.codes.send_code(THABO, "482913").await.unwrap();
    let seen = rig.stub.requests();
    assert_eq!(seen[0].authorization, format!("Bearer {TOKEN}"));
    assert_eq!(
        seen[0].body["template"],
        json!({
            "name": "ss_signin_code",
            "language": {"code": "en"},
            "components": [
                {"type": "body", "parameters": [{"type": "text", "text": "482913"}]},
                {"type": "button", "sub_type": "url", "index": "0",
                 "parameters": [{"type": "text", "text": "482913"}]},
            ],
        })
    );
    assert_eq!(seen[0].body["to"], THABO);
}

/// A code is tried once: a refusal or a busy Meta is an error to the caller, not a retry loop, and
/// the error never carries the code.
#[tokio::test]
async fn a_code_is_tried_once_and_its_error_never_holds_the_code() {
    let rig = Rig::new().await;
    rig.stub.reply(Reply::Status(503, json!({})));
    let error = rig.codes.send_code(THABO, "482913").await.unwrap_err();
    assert!(matches!(error, CodeSendError::NotSent(_)), "{error:?}");
    assert!(!format!("{error} {error:?}").contains("482913"));
    assert_eq!(rig.stub.requests().len(), 1);

    rig.stub.reply(Reply::Status(
        400,
        json!({"error": {"message": "Message undeliverable", "code": 131026}}),
    ));
    let error = rig.codes.send_code(THABO, "482913").await.unwrap_err();
    assert!(matches!(error, CodeSendError::NotSent(_)));
}

/// Without an installed sender nothing is sent and the caller is told so.
#[tokio::test]
async fn no_installed_sender_sends_nothing() {
    // `install` is process wide and nextest runs each test in its own process, so nothing is
    // installed here.
    let result = InstalledCodeSender.send_code(THABO, "123456").await;
    assert_eq!(result, Err(CodeSendError::NotConfigured));
}

/// The Graph token never appears in a log line, in a returned outcome or in an alert, even when
/// Meta's own error message repeats the Authorization header.
#[tokio::test]
async fn the_token_never_appears_in_logs_or_returned_bodies() {
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(sink.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let rig = Rig::new().await;
    let mut returned = String::new();
    // A refusal that echoes the header, a busy answer, an unreadable answer and a good send.
    rig.stub.reply(Reply::EchoAuthorization);
    returned += &format!("{:?}", rig.sender.send(&preview_ready(1)).await);
    returned += &format!("{:?}", rig.sender.send(&preview_ready(5)).await);
    rig.stub.reply(Reply::EchoAuthorization);
    returned += &format!("{:?}", rig.codes.send_code(THABO, "482913").await);
    rig.stub.reply(Reply::NoId);
    returned += &format!("{:?}", rig.sender.send(&preview_ready(1)).await);
    returned += &format!("{:?}", rig.sender.send(&preview_ready(1)).await);
    returned += &format!("{:?}", rig.alerts.raised.lock().unwrap());
    // The line and the request print without secrets.
    let line = SendingLine {
        phone_number_id: PHONE_ID.into(),
        token: Zeroizing::new(TOKEN.to_owned()),
    };
    returned += &format!("{line:?} {line:#?}");

    // The test would prove nothing if the token never had a chance to leak.
    assert!(
        rig.stub
            .requests()
            .iter()
            .any(|r| r.authorization.contains(TOKEN)),
        "the stub saw the token as the bearer"
    );
    assert!(!returned.contains(TOKEN), "returned: {returned}");
    let logs = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    assert!(!logs.contains(TOKEN), "logs: {logs}");
    assert!(!logs.contains("482913"), "the code is never logged: {logs}");
    assert!(returned.contains("[redacted]"));
}

/// A timeout may mean the message went: failed as unknown, never retried (a second WhatsApp to an
/// owner is worse than one a person can see). A connection that never opens did not send, so it
/// retries.
#[tokio::test]
async fn a_timeout_is_unknown_and_a_closed_port_retries() {
    let rig = Rig::with_timeout(Duration::from_millis(300)).await;
    rig.stub.reply(Reply::Hang);
    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert!(
        matches!(&outcome, SendOutcome::Fail { reason, .. } if reason == "outcome_unknown"),
        "{outcome:?}"
    );

    rig.stub.reply(Reply::NoId);
    let outcome = rig.sender.send(&preview_ready(1)).await;
    assert!(
        matches!(&outcome, SendOutcome::Fail { reason, .. } if reason == "outcome_unknown"),
        "{outcome:?}"
    );

    let core = WhatsappCore {
        lines: Arc::new(FakeLines::default()),
        graph: Arc::new(ReqwestTemplateGraph::with_base(
            "http://127.0.0.1:1",
            Duration::from_secs(2),
        )),
    };
    let sender = WhatsappNoticeSender::new(
        core,
        Arc::new(FakeStopList::default()),
        Arc::new(FakeTestMode::default()),
        Arc::new(RecordingAlerts::default()),
    );
    let outcome = sender.send(&preview_ready(1)).await;
    assert!(matches!(outcome, SendOutcome::Retry { .. }), "{outcome:?}");
}

/// A refused account, token or template stops the line: failed, one alert, and a refused token makes
/// the sender ask for the number again next time.
#[tokio::test]
async fn account_token_and_template_refusals_fail_and_alert() {
    for (code, reason) in [
        (131_042_i64, "account_paused"),
        (190, "token_expired"),
        (132_001, "template_unavailable"),
    ] {
        let rig = Rig::new().await;
        rig.stub.reply(Reply::Status(
            400,
            json!({"error": {"message": "refused", "code": code}}),
        ));
        let outcome = rig.sender.send(&preview_ready(1)).await;
        assert!(
            matches!(&outcome, SendOutcome::Fail { reason: r, .. } if r == reason),
            "{code}: {outcome:?}"
        );
        assert_eq!(rig.alerts.raised.lock().unwrap().len(), 1, "{code}");
        let expected_forgets = usize::from(code == 190);
        assert_eq!(
            rig.lines.forgets.load(Ordering::SeqCst),
            expected_forgets,
            "{code}"
        );
    }
}

/// Meta's throughput limit (130429) waits; a blocked recipient is skipped.
#[tokio::test]
async fn a_throughput_limit_waits_and_a_blocked_recipient_is_skipped() {
    let rig = Rig::new().await;
    rig.stub.reply(Reply::Status(
        400,
        json!({"error": {"message": "slow", "code": 130_429}}),
    ));
    assert!(matches!(
        rig.sender.send(&preview_ready(1)).await,
        SendOutcome::Retry { .. }
    ));
    rig.stub.reply(Reply::Status(
        400,
        json!({"error": {"message": "limit", "code": 131_049}}),
    ));
    assert_eq!(
        rig.sender.send(&preview_ready(1)).await,
        SendOutcome::Skip {
            reason: "contact_blocked".into()
        }
    );
}

/// No connected number: the notice waits like any other failed attempt and reaches no Graph.
#[tokio::test]
async fn no_connected_number_waits_and_sends_nothing() {
    let rig = Rig::new().await;
    rig.lines.none.store(true, Ordering::SeqCst);
    let outcome = rig.sender.send(&preview_ready(2)).await;
    assert!(
        matches!(&outcome, SendOutcome::Retry { after, .. } if *after == Duration::from_secs(300)),
        "{outcome:?}"
    );
    assert!(rig.stub.requests().is_empty());
}

/// A notice that cannot be worded is a failure, not a guess, and never reaches Graph: a variable
/// count that does not fit the template, an unknown template, and a template with a document header
/// (the receipt, which has no document to carry yet).
#[tokio::test]
async fn a_notice_that_cannot_be_worded_fails_without_a_graph_call() {
    let rig = Rig::new().await;
    let mut few = preview_ready(1);
    few.vars = vec!["Thabo".into()];
    assert!(matches!(
        rig.sender.send(&few).await,
        SendOutcome::Fail { reason, .. } if reason == "bad_variables"
    ));
    let mut unknown = preview_ready(1);
    unknown.template = "ss_not_a_template";
    assert!(matches!(
        rig.sender.send(&unknown).await,
        SendOutcome::Fail { reason, .. } if reason == "unknown_template"
    ));
    let mut receipt = preview_ready(1);
    receipt.kind = NoticeKind::Receipt;
    receipt.template = "ss_receipt";
    assert!(matches!(
        rig.sender.send(&receipt).await,
        SendOutcome::Fail { reason, .. } if reason == "document_header_unsupported"
    ));
    assert!(rig.stub.requests().is_empty());
}

/// The number is read once for a whole burst of sends, not once per notice.
#[tokio::test]
async fn the_number_is_read_once_for_a_burst() {
    let stub = Stub::start().await;
    let inner = Arc::new(FakeLines::default());
    let cached = Arc::new(CachedLines::new(Arc::clone(&inner) as Arc<dyn SendingLines>));
    let core = WhatsappCore {
        lines: cached.clone(),
        graph: Arc::new(ReqwestTemplateGraph::with_base(
            &stub.url,
            Duration::from_secs(5),
        )),
    };
    let sender = WhatsappNoticeSender::new(
        core,
        Arc::new(FakeStopList::default()),
        Arc::new(FakeTestMode::default()),
        Arc::new(RecordingAlerts::default()),
    );
    for _ in 0..25 {
        assert!(matches!(
            sender.send(&preview_ready(1)).await,
            SendOutcome::Sent { .. }
        ));
    }
    assert_eq!(inner.calls.load(Ordering::SeqCst), 1);
    cached.forget();
    let _ = sender.send(&preview_ready(1)).await;
    assert_eq!(
        inner.calls.load(Ordering::SeqCst),
        2,
        "forgotten, then read again"
    );
}

/// A number id that is not digits cannot change the Graph path.
#[tokio::test]
async fn a_hostile_number_id_never_reaches_the_network() {
    let stub = Stub::start().await;
    let graph = ReqwestTemplateGraph::with_base(&stub.url, Duration::from_secs(2));
    let line = SendingLine {
        phone_number_id: "1/../../admin".into(),
        token: Zeroizing::new(TOKEN.to_owned()),
    };
    let result = graph.send_template(&line, &json!({})).await;
    assert!(result.is_err());
    assert!(stub.requests().is_empty());
}

/// The dev relay's capture sends nothing and `GET /api/ss/test/last-whatsapp` returns the last send.
#[tokio::test]
async fn the_capture_and_its_test_endpoint() {
    let outbox = Arc::new(TestOutbox::default());
    let core = WhatsappCore {
        lines: Arc::new(FixedLine(Arc::new(SendingLine {
            phone_number_id: PHONE_ID.into(),
            token: Zeroizing::new(TOKEN.to_owned()),
        }))),
        graph: Arc::new(CaptureGraph::new(Arc::clone(&outbox))),
    };
    let codes = WhatsappCodeSender::new(core.clone());
    let sender = WhatsappNoticeSender::new(
        core,
        Arc::new(FakeStopList::default()),
        Arc::new(FakeTestMode::default()),
        Arc::new(RecordingAlerts::default()),
    );
    let app = test_router(Arc::clone(&outbox));
    let get = |uri: &'static str| {
        let app = app.clone();
        async move {
            let response = app
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
                .await
                .unwrap();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };
    let (status, _) = get("/api/ss/test/last-whatsapp").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let sent = sender.send(&preview_ready(1)).await;
    assert!(
        matches!(sent, SendOutcome::Sent { provider_ref: Some(ref id) } if id.starts_with("wamid.test-"))
    );
    let (status, body) = get("/api/ss/test/last-whatsapp").await;
    assert_eq!(status, StatusCode::OK);
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["to"], THABO);
    assert_eq!(json["template"], "ss_preview_ready");
    assert_eq!(json["language"], "en");
    assert_eq!(json["bodyParameters"], json!(["Thabo", "Kasi Coals"]));
    assert_eq!(json["buttonParameter"], "LINK-TOKEN-abc123");
    assert!(
        !body.contains(TOKEN),
        "the endpoint never returns the token"
    );

    codes.send_code("27825550199", "654321").await.unwrap();
    let (_, body) = get("/api/ss/test/last-whatsapp").await;
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["template"], "ss_signin_code");
    assert_eq!(json["bodyParameters"], json!(["654321"]));
    let (_, older) = get("/api/ss/test/last-whatsapp?to=27825550142").await;
    assert!(
        older.contains("ss_preview_ready"),
        "the newest to that number"
    );
    let (status, _) = get("/api/ss/test/last-whatsapp?to=27000000000").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ---- log capture ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

// ---- Postgres ------------------------------------------------------------------------------

mod postgres_tests {
    use super::*;
    use crate::ss::p3::notices::whatsapp_sender::{
        ColonyLines, PgAlerts, SEND_ALERT, SEND_ALERT_TARGET,
    };
    use crate::ss::test_support::TestDb;

    /// The alert row: raised once however many failures, cleared by the next good send.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_alert_is_one_row_raised_once_and_cleared() {
        let db = TestDb::new().await;
        let alerts = PgAlerts::new(db.app.clone());
        alerts.raise(json!({"reason": "attempts_exhausted"})).await;
        alerts.raise(json!({"reason": "attempts_exhausted"})).await;
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ss_alerts WHERE kind = $1 AND target = $2 AND cleared_at IS NULL",
        )
        .bind(SEND_ALERT)
        .bind(SEND_ALERT_TARGET)
        .fetch_one(&db.owner)
        .await
        .unwrap();
        assert_eq!(open, 1);
        alerts.clear().await;
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ss_alerts WHERE kind = $1 AND cleared_at IS NULL",
        )
        .bind(SEND_ALERT)
        .fetch_one(&db.owner)
        .await
        .unwrap();
        assert_eq!(open, 0);
        // Raised again after a clear: a new row.
        alerts.raise(json!({"reason": "again"})).await;
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_alerts WHERE kind = $1")
            .bind(SEND_ALERT)
            .fetch_one(&db.owner)
            .await
            .unwrap();
        assert_eq!(total, 2);
    }

    /// The sender reads the number and the sealed token Colony keeps, opens the token with the
    /// deployment key, skips a paused number, and sends nothing when none can send.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_line_is_colonys_number_with_its_sealed_token_opened() {
        use crate::whatsapp::secrets::{kek_id, seal, SecretField};
        use buzz_core::tenant::SS_COMMUNITY_ID;
        use buzz_core::CommunityId;

        let db = TestDb::new().await;
        let pool = db.app.clone();
        let kek = [0x42_u8; 32];
        let state =
            crate::state::tests::test_state_with_database_pool_and_config(pool.clone(), |config| {
                config.accounts =
                    crate::config::AccountConfig::test_config(Some(kek), None, vec![], None);
            })
            .await;
        let lines = ColonyLines::new(Arc::clone(&state));
        assert_eq!(lines.line().await.unwrap_err(), LineError::NoNumber);

        let connection_id = Uuid::new_v4();
        let sealed = seal(
            &kek,
            SS_COMMUNITY_ID,
            connection_id,
            SecretField::AccessToken,
            TOKEN,
        )
        .unwrap();
        let new = buzz_db::whatsapp::NewWhatsappConnection {
            id: connection_id,
            phone_number_id: PHONE_ID.to_owned(),
            waba_id: "999".to_owned(),
            display_phone_number: None,
            verified_name: None,
            quality_rating: "GREEN".to_owned(),
            phone_status: None,
            kek_id: kek_id(&kek),
            sealed_token: sealed.ciphertext,
            token_nonce: sealed.nonce.to_vec(),
            sealed_app_secret: vec![0; 32],
            app_secret_nonce: vec![0; 12],
            verify_token_hash: vec![0; 32],
            created_by: vec![0; 32],
        };
        assert!(state
            .db
            .whatsapp_insert_connection(CommunityId::from_uuid(SS_COMMUNITY_ID), &new)
            .await
            .unwrap());
        let line = lines.line().await.expect("the number can send");
        assert_eq!(line.phone_number_id, PHONE_ID);
        assert_eq!(line.token.as_str(), TOKEN);
        assert!(!format!("{line:?}").contains(TOKEN));

        sqlx::query(
            "UPDATE whatsapp_connections SET owner_paused = true, \
                 owner_paused_by = decode(repeat('01', 32), 'hex'), owner_paused_at = now()",
        )
        .execute(&db.owner)
        .await
        .unwrap();
        assert_eq!(lines.line().await.unwrap_err(), LineError::NoNumber);
    }
}
