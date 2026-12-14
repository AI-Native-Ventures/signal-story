//! Postgres and Redis backed proofs for applications, invites and approval (`apply.rs`,
//! `invites.rs`). Every test builds the real phase router (`team_router`) over a fresh database,
//! the real Redis, the recording fake ports, a stub S3 behind the relay's media storage (so the
//! voice store is wired exactly as production wires it) and a movable clock, so a refusal comes
//! from the code under test and not from the test.
//!
//! The harness here is shared with `joining_postgres_tests.rs` (the agreement, training and
//! practice proofs sign in through the same routes).
//!
//! Run locally with `BUZZ_TEST_DATABASE_URL` and `BUZZ_TEST_REDIS_URL` set and `--run-ignored all`.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::{to_bytes, Body, Bytes as AxumBytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::IntoResponse;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Role;
use buzz_db::ss_entrepreneurs::applications as store;
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use super::auth::{self, TeamAuth, TeamLimits};
use super::ports::{Fakes, JobRequest, NoticesCall, Ports};
use super::EntrepreneurState;
use crate::ss::activity::Actor;
use crate::ss::perf_bar::time_bar_ms;
use crate::ss::permission::CurrentAdmin;
use crate::ss::session::Delivery;
use crate::ss::settings;
use crate::ss::test_support::TestDb;

pub(super) const TEAM_HOST: &str = "team.example.test";
pub(super) const TEAM_ORIGIN: &str = "https://team.example.test";
const BOUNDARY: &str = "----ssTestBoundary7MA4YWxk";

fn redis_url() -> String {
    std::env::var("BUZZ_TEST_REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

/// A clock a test moves by hand.
pub(super) struct TestClock(Mutex<DateTime<Utc>>);

impl TestClock {
    pub(super) fn set(&self, at: DateTime<Utc>) {
        *self.0.lock().expect("clock") = at;
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock")
    }
}

/// What a request got back.
pub(super) struct Answer {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Answer {
    pub(super) fn error(&self) -> &str {
        self.body["error"].as_str().unwrap_or_default()
    }

    pub(super) fn cookie_token(&self) -> Option<String> {
        let line = self.headers.get("set-cookie")?.to_str().ok()?;
        let value = line.strip_prefix("ss_team=")?.split(';').next()?;
        (!value.is_empty()).then(|| value.to_owned())
    }
}

/// One part of a multipart form.
pub(super) struct Part<'a> {
    pub name: &'a str,
    pub content_type: Option<&'a str>,
    pub data: &'a [u8],
}

pub(super) fn multipart(parts: &[Part<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        out.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{}\"\r\n", part.name).as_bytes(),
        );
        if let Some(t) = part.content_type {
            out.extend_from_slice(format!("Content-Type: {t}\r\n").as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(part.data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    out
}

/// WebM-looking bytes of `len` bytes.
pub(super) fn webm(len: usize) -> Vec<u8> {
    let mut bytes = vec![0x1a, 0x45, 0xdf, 0xa3];
    bytes.resize(len, 0x42);
    bytes
}

/// The objects the stub S3 holds, by path. The voice tests count what was kept here.
type StubMap = Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>;

/// What the stub S3 kept, seen from the tests.
#[derive(Clone, Default)]
pub(super) struct StubVoices {
    map: StubMap,
}

impl StubVoices {
    /// How many notes the stub store holds.
    pub(super) fn len(&self) -> usize {
        self.map.lock().expect("stub voices").len()
    }

    /// Whether the stub store holds nothing.
    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One S3 request against the stub: PUT keeps, GET answers, HEAD says whether it is there.
/// Auth headers are ignored; rust-s3 still signs, so this also proves the signing fits.
async fn s3_stub(
    State(map): State<StubMap>,
    method: Method,
    uri: Uri,
    body: AxumBytes,
) -> axum::response::Response {
    let path = uri.path().to_owned();
    match method {
        Method::PUT => {
            map.lock().expect("stub voices").insert(path, body.to_vec());
            StatusCode::OK.into_response()
        }
        Method::GET => match map.lock().expect("stub voices").get(&path) {
            Some(bytes) => bytes.clone().into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        Method::HEAD => {
            let found = map.lock().expect("stub voices").get(&path).cloned();
            match found {
                Some(bytes) => {
                    let mut response = axum::response::Response::new(Body::empty());
                    response.headers_mut().insert(
                        "content-length",
                        bytes.len().to_string().parse().expect("length"),
                    );
                    response
                        .headers_mut()
                        .insert("content-type", "audio/webm".parse().expect("type"));
                    response
                }
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

/// A `MediaStorage` over a stub S3 on an ephemeral port (path style, dummy keys).
async fn stub_media(voices: &StubVoices) -> Arc<buzz_media::MediaStorage> {
    let app = axum::Router::new()
        .route("/{*key}", axum::routing::any(s3_stub))
        .with_state(voices.map.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("stub S3 listener");
    let endpoint = format!("http://{}", listener.local_addr().expect("stub S3 addr"));
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    let config = buzz_media::MediaConfig {
        s3_endpoint: endpoint,
        s3_access_key: "stub-access".to_owned(),
        s3_secret_key: "stub-secret".to_owned(),
        s3_bucket: "stub-bucket".to_owned(),
        s3_region: "us-east-1".to_owned(),
        s3_addressing_style: buzz_media::S3AddressingStyle::Path,
        max_image_bytes: 1,
        max_gif_bytes: 1,
        max_video_bytes: 1,
        max_file_bytes: 1,
        public_base_url: "http://localhost/media".to_owned(),
        upload_records_enabled: false,
        upload_ip_header: None,
        upload_port_header: None,
    };
    Arc::new(buzz_media::MediaStorage::new(&config).expect("stub media storage"))
}

pub(super) struct Harness {
    pub db: TestDb,
    pub router: axum::Router,
    pub team: Arc<TeamAuth>,
    pub fakes: Fakes,
    pub clock: Arc<TestClock>,
    pub voices: StubVoices,
    /// The state the router holds (the joining tests call the agent hand-over directly).
    pub state: EntrepreneurState,
    pub redis: deadpool_redis::Pool,
    /// A real admin row (the decision and invite columns point at `ss_admins`).
    pub admin: Uuid,
    next_ip: Mutex<u32>,
}

impl Harness {
    pub(super) async fn new() -> Self {
        let db = TestDb::new().await;
        let redis = deadpool_redis::Config::from_url(redis_url())
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        let hash_key = rand::random::<[u8; 32]>();
        let team = Arc::new(
            TeamAuth::new(redis.clone(), hash_key, TEAM_HOST, false)
                .with_delivery(Delivery::Inline)
                .with_limits(TeamLimits::default()),
        );
        let (ports, fakes) = Ports::fakes();
        let clock = Arc::new(TestClock(Mutex::new(Utc::now())));
        let state = EntrepreneurState::new(db.app.clone(), ports, clock.clone());
        let voices = StubVoices::default();
        // The production mounting, nothing layered on top in the test: team_router itself puts
        // the media voice store in every request.
        let router = auth::team_router(state.clone(), team.clone(), stub_media(&voices).await);
        let admin: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_admins (email, name, role) VALUES ('ada@example.test', 'Ada', 'everything') \
             RETURNING id",
        )
        .fetch_one(&db.owner)
        .await
        .expect("admin");
        Self {
            db,
            router,
            team,
            fakes,
            clock,
            voices,
            state,
            redis,
            admin,
            next_ip: Mutex::new(1),
        }
    }

    /// A fresh address for each request, so the address limits never get in the way.
    fn ip(&self) -> String {
        let mut n = self.next_ip.lock().expect("ip");
        *n += 1;
        format!("10.9.{}.{}", *n / 250, *n % 250)
    }

    async fn run(&self, request: Request) -> Answer {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 8 << 20).await.expect("body");
        Answer {
            status,
            headers,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// A request as the team site (origin and cookie), optionally with a JSON body.
    pub(super) async fn send(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Answer {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("fly-client-ip", self.ip())
            .header("origin", TEAM_ORIGIN);
        if let Some(token) = token {
            request = request.header("cookie", format!("other=1; ss_team={token}; theme=light"));
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.run(request.body(body).expect("request")).await
    }

    pub(super) async fn post(&self, uri: &str, body: Value) -> Answer {
        self.send(Method::POST, uri, Some(body), None).await
    }

    pub(super) async fn post_as(&self, uri: &str, body: Value, token: &str) -> Answer {
        self.send(Method::POST, uri, Some(body), Some(token)).await
    }

    /// A JSON POST from a fixed address (the flood limits count per address).
    pub(super) async fn post_from_ip(&self, uri: &str, body: Value, ip: &str) -> Answer {
        let request = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header("fly-client-ip", ip)
            .header("origin", TEAM_ORIGIN)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request");
        self.run(request).await
    }

    /// A GET as a signed-in admin of `role`, answering the raw bytes (voice playback).
    pub(super) async fn admin_get_bytes(
        &self,
        uri: &str,
        role: Option<Role>,
    ) -> (u16, HeaderMap, Vec<u8>) {
        let mut request = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .header("fly-client-ip", self.ip());
        if let Some(role) = role {
            request = request.extension(CurrentAdmin {
                id: self.admin,
                role,
                device_pubkey: "0".repeat(64),
            });
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 8 << 20).await.expect("body");
        (status, headers, bytes.to_vec())
    }

    pub(super) async fn get_as(&self, uri: &str, token: &str) -> Answer {
        self.send(Method::GET, uri, None, Some(token)).await
    }

    /// A multipart POST from a signed-in person.
    pub(super) async fn post_form(&self, uri: &str, body: Vec<u8>, token: &str) -> Answer {
        let request = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header("fly-client-ip", self.ip())
            .header("origin", TEAM_ORIGIN)
            .header("cookie", format!("ss_team={token}"))
            .header(
                "content-type",
                format!("multipart/form-data; boundary={BOUNDARY}"),
            )
            .body(Body::from(body))
            .expect("request");
        self.run(request).await
    }

    /// A request as a signed-in admin of `role` (the relay's admin layer puts the admin in the
    /// request; the test does the same). `None` is nobody signed in.
    pub(super) async fn admin_send(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        role: Option<Role>,
    ) -> Answer {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("fly-client-ip", self.ip());
        if let Some(role) = role {
            request = request.extension(CurrentAdmin {
                id: self.admin,
                role,
                device_pubkey: "0".repeat(64),
            });
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.run(request.body(body).expect("request")).await
    }

    pub(super) async fn admin_post(&self, uri: &str, body: Value, role: Role) -> Answer {
        self.admin_send(Method::POST, uri, Some(body), Some(role))
            .await
    }

    pub(super) async fn admin_get(&self, uri: &str, role: Role) -> Answer {
        self.admin_send(Method::GET, uri, None, Some(role)).await
    }

    /// The newest code sent to `cell`.
    pub(super) fn code_for(&self, cell: &str) -> Option<String> {
        self.fakes
            .notices
            .calls
            .calls()
            .into_iter()
            .rev()
            .find_map(|call| match call {
                NoticesCall::Code { cell: c, code, .. } if c == cell => Some(code),
                _ => None,
            })
    }

    /// Let the next code for `cell` through (the 30 second gap is real time).
    pub(super) async fn clear_gap(&self, cell: &str) {
        let mut conn = self.redis.get().await.expect("redis");
        let _: i64 = redis::cmd("DEL")
            .arg(self.team.gap_key_for(cell))
            .query_async(&mut *conn)
            .await
            .expect("del");
    }

    /// Sign a person on file in with a fresh code: the cookie token.
    pub(super) async fn sign_in(&self, cell: &str) -> String {
        self.clear_gap(cell).await;
        let asked = self
            .post("/api/ss/team/auth/code", json!({"cell": cell}))
            .await;
        assert_eq!(asked.status, 202, "{:?}", asked.body);
        let code = self.code_for(cell).expect("a code was sent");
        let verified = self
            .post(
                "/api/ss/team/auth/verify",
                json!({"cell": cell, "code": code}),
            )
            .await;
        assert_eq!(verified.status, 200, "{:?}", verified.body);
        verified.cookie_token().expect("a session cookie")
    }

    /// Set a setting the way an admin would.
    pub(super) async fn set(&self, key: &str, value: Value) {
        settings::set_in_tx(&self.db.app, key, value, Actor::admin(self.admin))
            .await
            .expect("set the setting");
    }

    /// A person on file with `status`. Returns `(person, application)`.
    pub(super) async fn person(
        &self,
        name: &str,
        cell: &str,
        status: &str,
        at: DateTime<Utc>,
    ) -> (Uuid, Uuid) {
        let person: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_entrepreneurs (name, cell, status, cell_confirmed_at, created_at) \
             VALUES ($1, $2, $3, $4, $4) RETURNING id",
        )
        .bind(name)
        .bind(cell)
        .bind(status)
        .bind(at)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the entrepreneur");
        let application: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_applications (entrepreneur_id, voice_media_id, voice_seconds, created_at) \
             VALUES ($1, gen_random_uuid(), 20, $2) RETURNING id",
        )
        .bind(person)
        .bind(at)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the application");
        (person, application)
    }

    pub(super) async fn status_of(&self, person: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM ss_entrepreneurs WHERE id = $1")
            .bind(person)
            .fetch_one(&self.db.owner)
            .await
            .expect("status")
    }

    pub(super) fn jobs(&self) -> Vec<JobRequest> {
        self.fakes
            .jobs
            .calls
            .calls()
            .into_iter()
            .map(|c| c.job)
            .collect()
    }

    /// Apply, confirm and return the session token of a new applicant.
    pub(super) async fn applicant(&self, name: &str, cell: &str) -> String {
        let applied = self
            .post(
                "/api/ss/team/apply",
                json!({"name": name, "cell": cell, "area": "Soweto",
                       "speaks": ["English", "Zulu"], "hoursPerWeek": "10_to_20"}),
            )
            .await;
        assert_eq!(applied.status, 202, "{:?}", applied.body);
        let normalized = auth::normalize_cell(cell).expect("a number");
        let code = self.code_for(&normalized).expect("a code");
        let confirmed = self
            .post(
                "/api/ss/team/apply/confirm",
                json!({"cell": cell, "code": code}),
            )
            .await;
        assert_eq!(confirmed.status, 200, "{:?}", confirmed.body);
        confirmed.cookie_token().expect("a session cookie")
    }
}

fn voice_form(seconds: &str, transcript: &str, audio: &[u8]) -> Vec<u8> {
    multipart(&[
        Part {
            name: "audio",
            content_type: Some("audio/webm"),
            data: audio,
        },
        Part {
            name: "seconds",
            content_type: None,
            data: seconds.as_bytes(),
        },
        Part {
            name: "peaks",
            content_type: None,
            data: b"[0.1,0.5,0.9,0.4]",
        },
        Part {
            name: "transcript",
            content_type: None,
            data: transcript.as_bytes(),
        },
    ])
}

// ---- the apply flow ---------------------------------------------------------------------------

/// Guard: a person who applied, confirmed the number and left a voice note is "applied" with the
/// seconds kept and one `entrepreneur.applied` line written by the entrepreneur; every refusal of
/// the note (too big, too long, not audio) keeps nothing.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_flow_makes_an_applied_person() {
    let h = Harness::new().await;
    let token = h.applicant("Lerato Mokoena", "073 555 0142").await;

    // No voice yet: nothing recorded, rating and queue empty.
    let status = h.get_as("/api/ss/team/apply/status", &token).await;
    assert_eq!(status.status, 200, "{:?}", status.body);
    assert_eq!(status.body["status"], "applied");
    assert_eq!(status.body["hasVoice"], false);

    // 2 MB is refused before anything is kept.
    let too_big = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("31", "hello", &webm(2 * 1024 * 1024)),
            &token,
        )
        .await;
    assert_eq!(too_big.status, 413, "{:?}", too_big.body);
    // 41 seconds is too long.
    let long = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("41", "hello", &webm(2048)),
            &token,
        )
        .await;
    assert_eq!(long.status, 422, "{:?}", long.body);
    assert_eq!(long.error(), "too_long");
    // Not audio: a page of HTML named as audio.
    let html = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("31", "hello", b"<html><script>alert(1)</script></html>"),
            &token,
        )
        .await;
    assert_eq!(html.status, 415, "{:?}", html.body);
    // A part that says it is not audio is refused too, whatever its bytes.
    let declared = h
        .post_form(
            "/api/ss/team/apply/voice",
            multipart(&[
                Part {
                    name: "audio",
                    content_type: Some("text/html"),
                    data: &webm(2048),
                },
                Part {
                    name: "seconds",
                    content_type: None,
                    data: b"31",
                },
            ]),
            &token,
        )
        .await;
    assert_eq!(declared.status, 415, "{:?}", declared.body);
    assert!(h.voices.is_empty(), "a refused note was kept");
    assert!(h.jobs().is_empty(), "a refused note queued a score");

    // 31 seconds is kept.
    let ok = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("31", "I sell to small shops in Soweto", &webm(4096)),
            &token,
        )
        .await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
    assert_eq!(h.voices.len(), 1);

    let status = h.get_as("/api/ss/team/apply/status", &token).await;
    assert_eq!(status.body["status"], "applied");
    assert_eq!(status.body["voiceSeconds"], 31);
    assert_eq!(status.body["hasVoice"], true);

    let line = h.db.last_activity().await;
    assert_eq!(line.action, "entrepreneur.applied");
    assert_eq!(line.actor_kind, "person");
    let person: Uuid = sqlx::query_scalar("SELECT id FROM ss_entrepreneurs")
        .fetch_one(&h.db.owner)
        .await
        .expect("one person");
    assert_eq!(line.actor_id, Some(person.to_string()));
    assert_eq!(line.target_id, person.to_string());

    // The score is queued once, and until it answers the rating is null.
    let application: Uuid = sqlx::query_scalar("SELECT id FROM ss_applications")
        .fetch_one(&h.db.owner)
        .await
        .expect("one application");
    assert_eq!(
        h.jobs(),
        vec![JobRequest::ScoreApplication {
            application_id: application
        }]
    );
    let rating: Option<String> = sqlx::query_scalar("SELECT rating FROM ss_applications")
        .fetch_one(&h.db.owner)
        .await
        .expect("rating");
    assert_eq!(rating, None);

    // A second note replaces the first and does not write a second "applied" line.
    let again = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("12", "second try", &webm(2048)),
            &token,
        )
        .await;
    assert_eq!(again.status, 200, "{:?}", again.body);
    let lines: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'entrepreneur.applied'")
            .fetch_one(&h.db.owner)
            .await
            .expect("count");
    assert_eq!(lines, 1);
}

/// Guard: an applicant needs a session and the right status; a person already approved cannot
/// leave a note.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_voice_needs_an_applied_session() {
    let h = Harness::new().await;
    let form = || voice_form("20", "hello", &webm(2048));
    let nobody = h
        .send(Method::POST, "/api/ss/team/apply/voice", None, None)
        .await;
    assert_eq!(nobody.status, 401);
    let approved = h
        .person(
            "Thabo M",
            "+27735550118",
            "approved",
            Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap(),
        )
        .await
        .0;
    let token = h.sign_in("+27735550118").await;
    let refused = h
        .post_form("/api/ss/team/apply/voice", form(), &token)
        .await;
    assert_eq!(refused.status, 403, "{:?}", refused.body);
    assert_eq!(h.status_of(approved).await, "approved");
}

/// Guard: `apply.who_can_apply = invited` closes the page to numbers nobody invited, and an
/// invited number still gets its code.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_closed_to_the_uninvited() {
    let h = Harness::new().await;
    h.set("apply.who_can_apply", json!("invited")).await;
    let body = json!({"name": "Zinhle D", "cell": "0735550166", "area": "Alex",
        "speaks": ["English"], "hoursPerWeek": "under_10"});
    let closed = h.post("/api/ss/team/apply", body.clone()).await;
    assert_eq!(closed.status, 403, "{:?}", closed.body);
    assert_eq!(closed.error(), "apply_closed");
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(made, 0, "a closed page made a person");
    assert!(h.code_for("+27735550166").is_none());

    // An admin invites the number: it may apply.
    let invited = h
        .admin_post(
            "/api/ss/entrepreneurs/invites",
            json!({"name": "Zinhle D", "cell": "0735550166", "area": "Alex",
                   "skipVoice": false, "skipWaiting": false}),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(invited.status, 201, "{:?}", invited.body);
    let open = h.post("/api/ss/team/apply", body).await;
    assert_eq!(open.status, 202, "{:?}", open.body);
    assert!(h.code_for("+27735550166").is_some());
}

/// Guard: bad answers are refused with a reason, a flood of the same number gets one code, and
/// the address limit of the code route applies here too.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_checks_the_answers() {
    let h = Harness::new().await;
    let good = json!({"name": "Lerato M", "cell": "0735550142", "area": "Soweto",
        "speaks": ["English"], "hoursPerWeek": "10_to_20"});
    for (field, value, code) in [
        ("name", json!("   "), "bad_name"),
        ("cell", json!("12345"), "bad_cell"),
        ("hoursPerWeek", json!("always"), "bad_hours"),
        ("speaks", json!([]), "bad_speaks"),
    ] {
        let mut body = good.clone();
        body[field] = value;
        let refused = h.post("/api/ss/team/apply", body).await;
        assert_eq!(refused.status, 422, "{field}: {:?}", refused.body);
        assert_eq!(refused.error(), code);
    }
    let made: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(made, 0, "a refused application made a person");
    // The wrong origin is refused like every team mutation.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/ss/team/apply")
        .header("fly-client-ip", "10.1.1.1")
        .header("origin", "https://evil.example.test")
        .header("content-type", "application/json")
        .body(Body::from(good.to_string()))
        .expect("request");
    let bad_origin = h.run(request).await;
    assert_eq!(bad_origin.status, 403);
}

// ---- approval -------------------------------------------------------------------------------

async fn applied_person(h: &Harness, name: &str, cell: &str, minutes_ago: i64) -> (Uuid, Uuid) {
    h.person(
        name,
        cell,
        "applied",
        Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap() - Duration::minutes(minutes_ago),
    )
    .await
}

async fn active_people(h: &Harness, n: usize) {
    for i in 0..n {
        h.person(
            &format!("Active {i}"),
            &format!("+2778000{i:04}"),
            "active",
            Utc.with_ymd_and_hms(2026, 11, 1, 9, 0, 0).unwrap(),
        )
        .await;
    }
}

/// Guard: approving checks `lifecycle::room`: cap 6 with 3 active approves, cap 3 with 3 active is
/// `409 full` (nothing changes), and a person invited with the waiting list skipped is approved
/// anyway. A person on the list is told their place: three waiting are 1, 2, 3.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn approve_with_room_and_full() {
    let h = Harness::new().await;
    active_people(&h, 3).await;
    let (a, a_app) = applied_person(&h, "Anele", "+27735550201", 5).await;
    let (b, b_app) = applied_person(&h, "Busi", "+27735550202", 4).await;
    let decide = |app: Uuid, role: Role, body: Value| {
        let h = &h;
        async move {
            h.admin_post(
                &format!("/api/ss/entrepreneurs/applications/{app}/decide"),
                body,
                role,
            )
            .await
        }
    };

    h.set("entrepreneurs.max_active", json!(6)).await;
    let ok = decide(a_app, Role::RunTheDay, json!({"decision": "approve"})).await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
    assert_eq!(ok.body["status"], "approved");
    assert_eq!(h.status_of(a).await, "approved");

    h.set("entrepreneurs.max_active", json!(3)).await;
    let full = decide(b_app, Role::RunTheDay, json!({"decision": "approve"})).await;
    assert_eq!(full.status, 409, "{:?}", full.body);
    assert_eq!(full.error(), "full");
    assert_eq!(
        h.status_of(b).await,
        "applied",
        "a refused approval changed the person"
    );

    // An invite that skipped the waiting list is approved over a full cap.
    let invite = h
        .admin_post(
            "/api/ss/entrepreneurs/invites",
            json!({"name": "Cebo", "cell": "0735550203", "area": "Tembisa",
                   "skipVoice": false, "skipWaiting": true}),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(invite.status, 201, "{:?}", invite.body);
    let c_app: Uuid = serde_json::from_value(invite.body["id"].clone()).expect("id");
    let skipped = decide(c_app, Role::RunTheDay, json!({"decision": "approve"})).await;
    assert_eq!(skipped.status, 200, "{:?}", skipped.body);
    assert_eq!(skipped.body["status"], "approved");

    // The line the admin wrote.
    let line = h.db.last_activity().await;
    assert_eq!(line.action, "entrepreneur.approved");
    assert_eq!(line.actor_kind, "person");
}

/// Guard: waiting people are numbered by when they applied, from 1.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn approve_waiting_list_positions() {
    let h = Harness::new().await;
    let (_, first) = applied_person(&h, "First", "+27735550211", 30).await;
    let (_, second) = applied_person(&h, "Second", "+27735550212", 20).await;
    let (_, third) = applied_person(&h, "Third", "+27735550213", 10).await;
    let mut places = Vec::new();
    for app in [first, second, third] {
        let put = h
            .admin_post(
                &format!("/api/ss/entrepreneurs/applications/{app}/decide"),
                json!({"decision": "waiting_list"}),
                Role::RunTheDay,
            )
            .await;
        assert_eq!(put.status, 200, "{:?}", put.body);
        places.push(put.body["waitingPosition"].as_i64());
    }
    assert_eq!(places, vec![Some(1), Some(2), Some(3)]);
    let listed = h
        .admin_get(
            "/api/ss/entrepreneurs/applications?state=waiting",
            Role::RunTheDay,
        )
        .await;
    assert_eq!(listed.status, 200, "{:?}", listed.body);
    let positions: Vec<Option<i64>> = listed.body["applicants"]
        .as_array()
        .expect("list")
        .iter()
        .map(|a| a["waitingPosition"].as_i64())
        .collect();
    // Newest first.
    assert_eq!(positions, vec![Some(3), Some(2), Some(1)]);
    // A decided application is decided: the second decision is refused.
    let twice = h
        .admin_post(
            &format!("/api/ss/entrepreneurs/applications/{first}/decide"),
            json!({"decision": "waiting_list"}),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(twice.status, 409, "{:?}", twice.body);
    assert_eq!(twice.error(), "already_decided");
}

/// Guard: a decline stores `applyAgainFrom` (30 days on), applying earlier is `409 too_soon`, and
/// the permission is `ApproveEntrepreneurs`: See money only is refused, Run the day is not.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn decline_sets_apply_again() {
    let h = Harness::new().await;
    let (person, app) = applied_person(&h, "Dumisani", "+27735550221", 5).await;
    let uri = format!("/api/ss/entrepreneurs/applications/{app}/decide");

    let refused = h
        .admin_post(&uri, json!({"decision": "decline"}), Role::SeeMoney)
        .await;
    assert_eq!(refused.status, 403, "{:?}", refused.body);
    assert_eq!(refused.error(), "not_allowed");
    assert_eq!(h.status_of(person).await, "applied");
    let nobody = h
        .admin_send(
            Method::POST,
            &uri,
            Some(json!({"decision": "decline"})),
            None,
        )
        .await;
    assert!(
        nobody.status == 401 || nobody.status == 403,
        "{}",
        nobody.status
    );

    h.clock
        .set(Utc.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap());
    let declined = h
        .admin_post(
            &uri,
            json!({"decision": "decline", "reason": "Not enough hours"}),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(declined.status, 200, "{:?}", declined.body);
    assert_eq!(declined.body["status"], "declined");
    assert_eq!(declined.body["applyAgainFrom"], "2027-01-08");
    let stored: (Option<chrono::NaiveDate>, Option<String>) = sqlx::query_as(
        "SELECT e.apply_again_from, a.decline_reason FROM ss_entrepreneurs e \
         JOIN ss_applications a ON a.entrepreneur_id = e.id WHERE e.id = $1",
    )
    .bind(person)
    .fetch_one(&h.db.owner)
    .await
    .expect("stored");
    assert_eq!(stored.0, chrono::NaiveDate::from_ymd_opt(2027, 1, 8));
    assert_eq!(stored.1.as_deref(), Some("Not enough hours"));

    // On 1 January it is too soon.
    h.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 1, 8, 0, 0).unwrap());
    let body = json!({"name": "Dumisani", "cell": "+27735550221", "area": "Alex",
        "speaks": ["English"], "hoursPerWeek": "over_20"});
    let soon = h.post("/api/ss/team/apply", body.clone()).await;
    assert_eq!(soon.status, 409, "{:?}", soon.body);
    assert_eq!(soon.error(), "too_soon");
    assert_eq!(soon.body["applyAgainFrom"], "2027-01-08");
    assert!(
        h.code_for("+27735550221").is_none(),
        "a code was sent too soon"
    );
    assert_eq!(h.status_of(person).await, "declined");

    // On the day itself the person may apply again, and the old decision is gone: the
    // application reads as undecided with no voice note and nothing to clear later.
    h.clock
        .set(Utc.with_ymd_and_hms(2027, 1, 8, 8, 0, 0).unwrap());
    let again = h.post("/api/ss/team/apply", body).await;
    assert_eq!(again.status, 202, "{:?}", again.body);
    assert_eq!(h.status_of(person).await, "applied");
    let cleared: (Option<String>, Option<String>, Option<Uuid>, Option<i32>) = sqlx::query_as(
        "SELECT a.decision, a.decline_reason, a.voice_media_id, a.voice_seconds \
         FROM ss_applications a WHERE a.entrepreneur_id = $1",
    )
    .bind(person)
    .fetch_one(&h.db.owner)
    .await
    .expect("application after reapply");
    assert_eq!(
        cleared,
        (None, None, None, None),
        "the reapply kept the old decision or voice note"
    );
    let fresh: (Option<DateTime<Utc>>, Option<chrono::NaiveDate>) = sqlx::query_as(
        "SELECT cell_confirmed_at, apply_again_from FROM ss_entrepreneurs WHERE id = $1",
    )
    .bind(person)
    .fetch_one(&h.db.owner)
    .await
    .expect("person after reapply");
    assert_eq!(
        fresh,
        (None, None),
        "the reapply kept the confirmation or the wait"
    );
}

/// Guard: an invite with the voice note skipped is approved at once and answers the cap like any
/// approval; one that is refused leaves no one behind; a number already on file is refused.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_invite_skip_voice_and_full() {
    let h = Harness::new().await;
    active_people(&h, 3).await;
    h.set("entrepreneurs.max_active", json!(3)).await;
    let body = |cell: &str, skip_waiting: bool| {
        json!({"name": "Mpho K", "cell": cell, "area": "Diepsloot",
               "skipVoice": true, "skipWaiting": skip_waiting})
    };
    let full = h
        .admin_post(
            "/api/ss/entrepreneurs/invites",
            body("0735550231", false),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(full.status, 409, "{:?}", full.body);
    assert_eq!(full.error(), "full");
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs WHERE cell = '+27735550231'")
            .fetch_one(&h.db.owner)
            .await
            .expect("count");
    assert_eq!(left, 0, "a refused invite left a person behind");
    assert!(
        !h.fakes
            .notices
            .calls
            .calls()
            .iter()
            .any(|c| matches!(c, NoticesCall::Invite { .. })),
        "a refused invite was sent"
    );

    let sent = h
        .admin_post(
            "/api/ss/entrepreneurs/invites",
            body("0735550231", true),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(sent.status, 201, "{:?}", sent.body);
    assert_eq!(sent.body["status"], "approved");
    assert_eq!(sent.body["sent"], true);
    let invites: Vec<(String, String)> = h
        .fakes
        .notices
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            NoticesCall::Invite { cell, link, .. } => Some((cell, link)),
            _ => None,
        })
        .collect();
    assert_eq!(
        invites,
        vec![("+27735550231".to_owned(), format!("{TEAM_ORIGIN}/join"))]
    );

    let twice = h
        .admin_post(
            "/api/ss/entrepreneurs/invites",
            body("0735550231", true),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(twice.status, 409, "{:?}", twice.body);
    assert_eq!(twice.error(), "already_on_file");
    let see_money = h
        .admin_post(
            "/api/ss/entrepreneurs/invites",
            body("0735550232", true),
            Role::SeeMoney,
        )
        .await;
    assert_eq!(see_money.status, 403);
}

/// Guard: the nudge says the next step to someone who is joining, and only to them.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_nudge_names_the_next_step() {
    let h = Harness::new().await;
    let (joining, joining_app) = h
        .person(
            "Joiner",
            "+27735550241",
            "approved",
            Utc.with_ymd_and_hms(2026, 12, 8, 9, 0, 0).unwrap(),
        )
        .await;
    let (_, applied_app) = applied_person(&h, "Waiter", "+27735550242", 5).await;
    let uri = |app: Uuid| format!("/api/ss/entrepreneurs/applications/{app}/nudge");
    let sent = h
        .admin_post(&uri(joining_app), json!({}), Role::RunTheDay)
        .await;
    assert_eq!(sent.status, 200, "{:?}", sent.body);
    let notices: Vec<(Uuid, String)> = h
        .fakes
        .notices
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            NoticesCall::Notice {
                entrepreneur_id,
                text,
                ..
            } => Some((entrepreneur_id, text)),
            _ => None,
        })
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].0, joining);
    assert!(notices[0].1.contains("agreement"), "{}", notices[0].1);
    let not_joining = h
        .admin_post(&uri(applied_app), json!({}), Role::RunTheDay)
        .await;
    assert_eq!(not_joining.status, 409);
    let denied = h
        .admin_post(&uri(joining_app), json!({}), Role::SeeMoney)
        .await;
    assert_eq!(denied.status, 403);
}

// ---- the list --------------------------------------------------------------------------------

async fn seed_many(pool: &PgPool, n: i64, status: &str, prefix: i64, same_instant: bool) {
    // `n` people (confirmed, with a voice note) and their applications, in two statements.
    sqlx::query(
        "INSERT INTO ss_entrepreneurs (name, cell, status, cell_confirmed_at, area, speaks, \
                                       hours_per_week, created_at) \
         SELECT 'Person ' || i, '+2771' || lpad((($2::bigint * 1000000) + i)::text, 9, '0'), $1, \
                now(), 'Soweto', ARRAY['English'], '10_to_20', \
                CASE WHEN $3 THEN timestamptz '2026-12-08 09:00:00+00' \
                     ELSE timestamptz '2026-12-08 09:00:00+00' - i * interval '1 minute' END \
         FROM generate_series(1, $4::bigint) i",
    )
    .bind(status)
    .bind(prefix)
    .bind(same_instant)
    .bind(n)
    .execute(pool)
    .await
    .expect("seed people");
    sqlx::query(
        "INSERT INTO ss_applications (entrepreneur_id, voice_media_id, voice_seconds, created_at) \
         SELECT e.id, gen_random_uuid(), 25, e.created_at FROM ss_entrepreneurs e \
         WHERE NOT EXISTS (SELECT 1 FROM ss_applications a WHERE a.entrepreneur_id = e.id)",
    )
    .execute(pool)
    .await
    .expect("seed applications");
}

fn plan_text(rows: &[(String,)]) -> String {
    rows.iter()
        .map(|r| r.0.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

async fn explain(pool: &PgPool, sql: &str, binds: &[Option<&str>]) -> (String, f64) {
    // EXPLAIN cannot take bind parameters, so the values are inlined as literals for the plan.
    let mut text = sql.to_owned();
    for (i, bind) in binds.iter().enumerate().rev() {
        let n = i + 1;
        let literal = match bind {
            Some(v) => (*v).to_owned(),
            None => "NULL".to_owned(),
        };
        text = text.replace(&format!("${n}"), &literal);
    }
    let rows: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS, COSTS OFF) {text}"
    )))
    .fetch_all(pool)
    .await
    .expect("explain");
    let plan = plan_text(&rows);
    let ms = plan
        .lines()
        .find_map(|l| l.trim().strip_prefix("Execution Time: "))
        .and_then(|l| l.trim_end_matches(" ms").parse::<f64>().ok())
        .expect("execution time");
    (plan, ms)
}

/// Guard: the four tab counts come from ONE grouped statement; a page is a keyset read: five rows
/// that applied at the same instant page by two without a repeat or a gap; and at 1,000
/// applicants (then 5,000) the page reads the status index with no sort and no table scan of the
/// people, inside the time bar.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn applications_list_is_one_query_and_keyset() {
    let h = Harness::new().await;

    // Five at the same instant, through the route, two at a time.
    seed_many(&h.db.owner, 5, "applied", 1, true).await;
    seed_many(&h.db.owner, 2, "approved", 2, false).await;
    seed_many(&h.db.owner, 1, "trial", 3, false).await;
    seed_many(&h.db.owner, 3, "waiting", 4, false).await;
    seed_many(&h.db.owner, 4, "declined", 5, false).await;
    let first = h
        .admin_get(
            "/api/ss/entrepreneurs/applications?state=new&limit=2",
            Role::RunTheDay,
        )
        .await;
    assert_eq!(first.status, 200, "{:?}", first.body);
    assert_eq!(first.body["counts"]["new"], 5);
    assert_eq!(first.body["counts"]["joining"], 3);
    assert_eq!(first.body["counts"]["waiting"], 3);
    assert_eq!(first.body["counts"]["declined"], 4);
    assert_eq!(first.body["needsCount"], 5);
    let mut seen: Vec<String> = Vec::new();
    let mut body = first.body;
    let mut pages = 0;
    loop {
        pages += 1;
        for row in body["applicants"].as_array().expect("rows") {
            seen.push(row["id"].as_str().expect("id").to_owned());
        }
        let Some(cursor) = body["nextCursor"].as_str() else {
            break;
        };
        assert!(pages < 10, "the pages never end");
        let next = h
            .admin_get(
                &format!("/api/ss/entrepreneurs/applications?state=new&limit=2&cursor={cursor}"),
                Role::RunTheDay,
            )
            .await;
        assert_eq!(next.status, 200, "{:?}", next.body);
        body = next.body;
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), 5, "{seen:?}");
    let unique: std::collections::HashSet<&String> = seen.iter().collect();
    assert_eq!(unique.len(), 5, "a row came twice: {seen:?}");
    let bad = h
        .admin_get(
            "/api/ss/entrepreneurs/applications?state=new&cursor=not-a-cursor",
            Role::RunTheDay,
        )
        .await;
    assert_eq!(bad.status, 422);
    let see_money = h
        .admin_get("/api/ss/entrepreneurs/applications", Role::SeeMoney)
        .await;
    assert_eq!(see_money.status, 403);

    // One statement for the four counts: one scan of the people in the plan.
    let (counts_plan, _) = explain(&h.db.owner, &store::counts_sql(), &[]).await;
    assert_eq!(
        counts_plan.matches("on ss_entrepreneurs").count(),
        1,
        "the counts read the people more than once:\n{counts_plan}"
    );

    // At 1,000 applicants, then 5,000 (ten times the expected load, 5x the bar).
    for (total, label) in [(1_000_i64, "1,000"), (5_000, "5,000")] {
        let have: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs WHERE status = 'applied'")
                .fetch_one(&h.db.owner)
                .await
                .expect("count");
        // Prefixes stay under 100 so prefix * 1,000,000 + i fits the 9-digit lpad (lpad truncates
        // a longer string, which would collapse every cell onto one number).
        let prefix = if total == 1_000 { 90 } else { 91 };
        seed_many(&h.db.owner, total - have, "applied", prefix, false).await;
        sqlx::query("ANALYZE ss_entrepreneurs")
            .execute(&h.db.owner)
            .await
            .expect("analyze");
        sqlx::query("ANALYZE ss_applications")
            .execute(&h.db.owner)
            .await
            .expect("analyze");
        let after = "2026-12-07 09:00:00+00";
        let (plan, ms) = explain(
            &h.db.owner,
            &store::page_sql(store::Tab::New),
            &[
                Some(&format!("'{after}'::timestamptz")),
                Some("'ffffffff-ffff-ffff-ffff-ffffffffffff'::uuid"),
                Some("51"),
            ],
        )
        .await;
        eprintln!("applications page at {label} applicants: {ms} ms\n{plan}");
        assert!(
            plan.contains("ss_entrepreneurs_status_idx"),
            "the page does not use the status index:\n{plan}"
        );
        assert!(
            !plan.contains("Seq Scan on ss_entrepreneurs"),
            "the page scans the people:\n{plan}"
        );
        assert!(!plan.contains("Sort"), "the page sorts:\n{plan}");
        assert!(
            ms < time_bar_ms(50.0),
            "page took {ms} ms at {label} applicants:\n{plan}"
        );
        // A real read of the same page, through the store, for the clock.
        let mut conn = h.db.app.acquire().await.expect("conn");
        let started = Instant::now();
        let rows = store::page(&mut conn, store::Tab::New, None, 51)
            .await
            .expect("page");
        eprintln!("page via store at {label}: {:?}", started.elapsed());
        assert_eq!(rows.len(), 51);
        let (counts_plan, counts_ms) = explain(&h.db.owner, &store::counts_sql(), &[]).await;
        eprintln!("counts at {label} applicants: {counts_ms} ms\n{counts_plan}");
        assert!(
            counts_ms < time_bar_ms(100.0),
            "counts took {counts_ms} ms at {label}:\n{counts_plan}"
        );
    }
}

// ---- fix round 1: the score job, playback, flood limits, referral, refresh --------------------;

/// Guard: the score job is queued after every voice upload, transcript or not (the phone's
/// speech recognition hearing nothing does not stop the application being scored). Until the
/// job answers the rating stays null either way.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn voice_note_without_words_still_queues_the_score() {
    let h = Harness::new().await;
    let token = h.applicant("NoWords", "0735550311").await;
    let empty = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("9", "", &webm(2048)),
            &token,
        )
        .await;
    assert_eq!(empty.status, 200, "{:?}", empty.body);
    let application: Uuid = sqlx::query_scalar("SELECT id FROM ss_applications")
        .fetch_one(&h.db.owner)
        .await
        .expect("one application");
    assert_eq!(
        h.jobs(),
        vec![JobRequest::ScoreApplication {
            application_id: application
        }],
        "an upload with no transcript queued no score"
    );
    let rating: Option<String> = sqlx::query_scalar("SELECT rating FROM ss_applications")
        .fetch_one(&h.db.owner)
        .await
        .expect("rating");
    assert_eq!(rating, None);
    let line = h.db.last_activity().await;
    assert_eq!(line.action, "entrepreneur.applied");
    assert_eq!(line.details["hasTranscript"], false);
}

/// Guard: the admin detail answers over HTTP with the answers, the voice note src and the
/// current canApprove (false when the room is full or the application is decided), and the
/// voice route plays the kept bytes back to ApproveEntrepreneurs only. Both routes refuse
/// See money; an unknown application is a 404 on both.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn admin_detail_and_voice_playback_over_http() {
    let h = Harness::new().await;
    let token = h.applicant("Detail Person", "0735550321").await;
    let audio = webm(4096);
    let uploaded = h
        .post_form(
            "/api/ss/team/apply/voice",
            voice_form("31", "I sell to small shops in Soweto", &audio),
            &token,
        )
        .await;
    assert_eq!(uploaded.status, 200, "{:?}", uploaded.body);
    let application: Uuid = sqlx::query_scalar("SELECT id FROM ss_applications")
        .fetch_one(&h.db.owner)
        .await
        .expect("one application");
    let detail_uri = format!("/api/ss/entrepreneurs/applications/{application}");

    h.set("entrepreneurs.max_active", json!(6)).await;
    let detail = h.admin_get(&detail_uri, Role::RunTheDay).await;
    assert_eq!(detail.status, 200, "{:?}", detail.body);
    assert_eq!(detail.body["name"], "Detail Person");
    assert_eq!(
        detail.body["voice"]["src"],
        format!("/api/ss/entrepreneurs/applications/{application}/voice")
    );
    assert_eq!(detail.body["voice"]["seconds"], 31);
    assert_eq!(detail.body["transcript"], "I sell to small shops in Soweto");
    assert_eq!(detail.body["answers"]["whatsapp"]["number"], "+27735550321");
    assert_eq!(detail.body["answers"]["whatsapp"]["confirmed"], true);
    assert_eq!(detail.body["canApprove"], true);

    // The room full: approval is not offered (the decide route would refuse it anyway).
    h.set("entrepreneurs.max_active", json!(1)).await;
    h.person(
        "Active One",
        "+27735550329",
        "active",
        Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap(),
    )
    .await;
    let full = h.admin_get(&detail_uri, Role::RunTheDay).await;
    assert_eq!(full.body["canApprove"], false, "{:?}", full.body);
    h.set("entrepreneurs.max_active", json!(6)).await;

    // Playback: the exact bytes, as audio.
    let (status, headers, bytes) = h
        .admin_get_bytes(&format!("{detail_uri}/voice"), Some(Role::RunTheDay))
        .await;
    assert_eq!(status, 200);
    assert_eq!(bytes, audio);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("audio/webm")
    );

    // See money may not read the detail or hear the note.
    let denied = h.admin_get(&detail_uri, Role::SeeMoney).await;
    assert_eq!(denied.status, 403, "{:?}", denied.body);
    let (denied_status, _, _) = h
        .admin_get_bytes(&format!("{detail_uri}/voice"), Some(Role::SeeMoney))
        .await;
    assert_eq!(denied_status, 403);

    // An unknown application is a 404 on both routes.
    let unknown = Uuid::new_v4();
    let missing = h
        .admin_get(
            &format!("/api/ss/entrepreneurs/applications/{unknown}"),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(missing.status, 404, "{:?}", missing.body);
    let (missing_voice, _, _) = h
        .admin_get_bytes(
            &format!("/api/ss/entrepreneurs/applications/{unknown}/voice"),
            Some(Role::RunTheDay),
        )
        .await;
    assert_eq!(missing_voice, 404);

    // Decided: nothing more to approve.
    let decided = h
        .admin_post(
            &format!("{detail_uri}/decide"),
            json!({"decision": "approve"}),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(decided.status, 200, "{:?}", decided.body);
    let after = h.admin_get(&detail_uri, Role::RunTheDay).await;
    assert_eq!(after.body["canApprove"], false, "{:?}", after.body);
}

/// Guard: a flood of code requests is limited like `/auth/code`: the same number asked twice
/// inside the gap gets one code and a 429, and the sixth number from one address inside the
/// hour is refused before any row for it is made.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_code_flood_is_limited() {
    let h = Harness::new().await;
    let body = |cell: &str| {
        json!({"name": "Flood Person", "cell": cell, "area": "Soweto",
               "speaks": ["English"], "hoursPerWeek": "10_to_20"})
    };
    let first = h.post("/api/ss/team/apply", body("0735550331")).await;
    assert_eq!(first.status, 202, "{:?}", first.body);
    let again = h.post("/api/ss/team/apply", body("0735550331")).await;
    assert_eq!(again.status, 429, "{:?}", again.body);
    assert_eq!(again.error(), "too_soon");
    let codes = h
        .fakes
        .notices
        .calls
        .calls()
        .iter()
        .filter(|c| matches!(c, NoticesCall::Code { cell, .. } if cell == "+27735550331"))
        .count();
    assert_eq!(codes, 1, "the flood sent a second code");

    // One address asking for many numbers: the address cap refuses the sixth.
    let ip = "10.77.0.9";
    for i in 0..5 {
        let cell = format!("073555034{}", i);
        let ok = h.post_from_ip("/api/ss/team/apply", body(&cell), ip).await;
        assert_eq!(ok.status, 202, "ask {i}: {:?}", ok.body);
    }
    let sixth_cell = "0735550355";
    let sixth = h
        .post_from_ip("/api/ss/team/apply", body(sixth_cell), ip)
        .await;
    assert_eq!(sixth.status, 429, "{:?}", sixth.body);
    let made: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs WHERE cell = '+27735550355'")
            .fetch_one(&h.db.owner)
            .await
            .expect("count");
    assert_eq!(made, 0, "a refused flood ask made a person");
}

/// Guard: `ref` naming a referrer's start link sends the application in as brought by that
/// person; an unknown slug sends it in as an ordinary application, still accepted.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_with_a_referral_names_the_referrer() {
    let h = Harness::new().await;
    let (referrer, _) = h
        .person(
            "Referrer",
            "+27735550371",
            "active",
            Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap(),
        )
        .await;
    sqlx::query("UPDATE ss_entrepreneurs SET link_slug = 'referrer7' WHERE id = $1")
        .bind(referrer)
        .execute(&h.db.owner)
        .await
        .expect("slug");
    let applied = h
        .post(
            "/api/ss/team/apply",
            json!({"name": "Referred", "cell": "0735550372", "area": "Alex",
                   "speaks": ["English"], "hoursPerWeek": "over_20", "ref": "referrer7"}),
        )
        .await;
    assert_eq!(applied.status, 202, "{:?}", applied.body);
    let who: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT source, source_entrepreneur_id FROM ss_entrepreneurs WHERE cell = '+27735550372'",
    )
    .fetch_one(&h.db.owner)
    .await
    .expect("person");
    assert_eq!(who, ("entrepreneur".to_owned(), Some(referrer)));

    let unknown = h
        .post(
            "/api/ss/team/apply",
            json!({"name": "Unknown Ref", "cell": "0735550373", "area": "Alex",
                   "speaks": ["English"], "hoursPerWeek": "over_20", "ref": "nobody9"}),
        )
        .await;
    assert_eq!(unknown.status, 202, "{:?}", unknown.body);
    let who: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT source, source_entrepreneur_id FROM ss_entrepreneurs WHERE cell = '+27735550373'",
    )
    .fetch_one(&h.db.owner)
    .await
    .expect("person");
    assert_eq!(who, ("apply_page".to_owned(), None));
}

/// Guard: applying again before the number is confirmed rewrites the answers on the one row;
/// once the number is confirmed, a later apply changes nothing.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn apply_before_confirming_refreshes_the_answers() {
    let h = Harness::new().await;
    let cell = "0735550381";
    let normalized = "+27735550381";
    let first = h
        .post(
            "/api/ss/team/apply",
            json!({"name": "First Name", "cell": cell, "area": "Soweto",
                   "speaks": ["English"], "hoursPerWeek": "under_10"}),
        )
        .await;
    assert_eq!(first.status, 202, "{:?}", first.body);
    h.clear_gap(normalized).await;
    let second = h
        .post(
            "/api/ss/team/apply",
            json!({"name": "Second Name", "cell": cell, "area": "Alex",
                   "speaks": ["English", "Sotho"], "hoursPerWeek": "over_20"}),
        )
        .await;
    assert_eq!(second.status, 202, "{:?}", second.body);
    let row = sqlx::query(
        "SELECT name, area, speaks, hours_per_week, cell_confirmed_at \
             FROM ss_entrepreneurs WHERE cell = $1",
    )
    .bind(normalized)
    .fetch_one(&h.db.owner)
    .await
    .expect("person");
    use sqlx::Row as _;
    assert_eq!(
        (
            row.try_get::<String, _>(0).expect("name"),
            row.try_get::<Option<String>, _>(1).expect("area"),
            row.try_get::<Vec<String>, _>(2).expect("speaks"),
            row.try_get::<Option<String>, _>(3).expect("hours"),
            row.try_get::<Option<DateTime<Utc>>, _>(4)
                .expect("confirmed"),
        ),
        (
            "Second Name".to_owned(),
            Some("Alex".to_owned()),
            vec!["English".to_owned(), "Sotho".to_owned()],
            Some("over_20".to_owned()),
            None
        ),
        "the unconfirmed answers were not refreshed"
    );
    let people: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(people, 1, "the refresh made a second person");

    // Confirm, then apply again: the confirmed answers stand.
    let code = h.code_for(normalized).expect("a code");
    let confirmed = h
        .post(
            "/api/ss/team/apply/confirm",
            json!({"cell": cell, "code": code}),
        )
        .await;
    assert_eq!(confirmed.status, 200, "{:?}", confirmed.body);
    h.clear_gap(normalized).await;
    let third = h
        .post(
            "/api/ss/team/apply",
            json!({"name": "Third Name", "cell": cell, "area": "Tembisa",
                   "speaks": ["Zulu"], "hoursPerWeek": "under_10"}),
        )
        .await;
    assert_eq!(third.status, 202, "{:?}", third.body);
    let row: (String, Option<String>) =
        sqlx::query_as("SELECT name, area FROM ss_entrepreneurs WHERE cell = $1")
            .bind(normalized)
            .fetch_one(&h.db.owner)
            .await
            .expect("person");
    assert_eq!(
        row,
        ("Second Name".to_owned(), Some("Alex".to_owned())),
        "an apply rewrote a confirmed person's answers"
    );

    // The store's own guard, called directly: the route dispatch already looks at the
    // confirmation, so only a direct call binds the `cell_confirmed_at IS NULL` in the UPDATE.
    let person: Uuid = sqlx::query_scalar("SELECT id FROM ss_entrepreneurs WHERE cell = $1")
        .bind(normalized)
        .fetch_one(&h.db.owner)
        .await
        .expect("person id");
    let speaks = vec!["Zulu".to_owned()];
    let mut conn = h.db.app.acquire().await.expect("conn");
    let changed = store::refresh_unconfirmed(
        &mut conn,
        person,
        &store::NewApplicant {
            name: "Store Name",
            cell: normalized,
            area: Some("Elsewhere"),
            speaks: &speaks,
            hours_per_week: Some("under_10"),
            source: "apply_page",
            source_entrepreneur_id: None,
            invited_by: None,
            skip_voice: false,
            skip_waiting: false,
            language: "en",
        },
    )
    .await
    .expect("refresh");
    assert!(
        !changed,
        "the refresh rewrote a confirmed person at the store"
    );
    let row: String = sqlx::query_scalar("SELECT name FROM ss_entrepreneurs WHERE id = $1")
        .bind(person)
        .fetch_one(&h.db.owner)
        .await
        .expect("person");
    assert_eq!(row, "Second Name");
}
