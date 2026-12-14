//! Applications, the voice note and the waiting list.
//!
//! Portal routes (`/api/ss/team`, the team host; the first two need no session):
//!
//! * `POST /apply { name, cell, area, speaks[], hoursPerWeek, ref? }`: puts the person on file as
//!   `applied` and sends a code to the number, `202` (the same answer and the same limits as
//!   `/auth/code`). A number already on file is not changed once its owner has confirmed it; it is
//!   only sent a code. `apply.who_can_apply = invited` answers `403 apply_closed` to a number no
//!   admin invited. A declined person is sent away with `409 too_soon` until `applyAgainFrom`.
//! * `POST /apply/confirm { cell, code }`: the code check and sign-in of `/auth/verify`, the session
//!   cookie and `{ status, nextStep }` (so an applicant is signed in as "applied").
//! * `POST /apply/voice` (multipart: `audio` up to 1.5 MB, `seconds` up to 40, `peaks`,
//!   `transcript`): keeps the note, writes `entrepreneur.applied` (actor: the entrepreneur) and queues
//!   the `score_application` job in the same transaction. Until the job answers the rating is null.
//! * `GET /apply/status`: where the application stands, and the place in the queue when waiting.
//!
//! Admin routes (`/api/ss/entrepreneurs`, need `ApproveEntrepreneurs`):
//!
//! * `GET /applications?state=new|joining|waiting|declined&cursor=&limit=`: the figures, the four
//!   tab counts (one grouped query) and one keyset page of the chosen tab;
//! * `GET /applications/{id}`, `GET /applications/{id}/voice`;
//! * `POST /applications/{id}/decide { decision, reason? }`: `approve`, `waiting_list` or
//!   `decline`; approving with the cap full answers `409 full` unless the person was invited with
//!   the waiting list skipped; declining stores `applyAgainFrom`;
//! * `POST /applications/{id}/nudge`: a WhatsApp reminder of the next step (see `invites.rs` for
//!   `POST /invites`).
//!
//! The ids of the admin API are application ids; `entrepreneurId` names the person.
//!
//! ## Rules kept here
//!
//! * The cap counts people with status `active` only ([`lifecycle::room`], ruling 3); the check and
//!   the approval happen under one advisory lock, so two admins cannot both take the last place.
//! * The voice note's audio is kept through the [`VoiceStore`] the relay puts in the request
//!   (Colony's media store in production, memory in tests); the server never decodes it. The phone
//!   sends the seconds and the words its speech recognition heard; both are bounded here. The
//!   `score_application` job is queued after every upload, transcript or not; until it answers
//!   the rating is null.
//! * Time comes from the [`Clock`](buzz_core::ss::clock::Clock) in the state. South Africa has no
//!   daylight saving, so the Johannesburg day is the instant plus two hours.
//!
//! ## Cost shapes
//!
//! See `buzz_db::ss_entrepreneurs::applications`: every statement is an index probe by cell,
//! application id or person id, the four counts are one grouped pass over the people table, and a
//! page is one keyset read of `ss_entrepreneurs_status_idx`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss::roles::Permission;
use buzz_core::ss_entrepreneurs::lifecycle::{self, Event, NextStep, Status};
use buzz_db::ss_entrepreneurs::applications::{
    self as store, After, Decision, ListRow, NewApplicant, Tab,
};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::auth::{
    self, code_limits, deliver_code, normalize_cell, CurrentEntrepreneur, Team, TeamError,
};
use super::jobs::Job;
use super::ports::JobRequest;
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::auth_link::{body_refused, unavailable, ClientIp};
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::session::error_response;
use crate::ss::settings;

/// The activity actions this module writes.
pub const ACTIONS: [&str; 6] = [
    "entrepreneur.applied",
    "entrepreneur.approved",
    "entrepreneur.waitlisted",
    "entrepreneur.declined",
    "entrepreneur.invited",
    "entrepreneur.nudged",
];

/// The permission every admin route here needs.
pub const PERMISSION: Permission = Permission::ApproveEntrepreneurs;

/// The largest audio a voice note may be: 1.5 MB.
pub const MAX_AUDIO_BYTES: usize = 1_572_864;
/// The longest a voice note may be, in seconds.
pub const MAX_VOICE_SECONDS: i32 = 40;
/// Room for the other fields and the multipart framing beside the audio.
const MULTIPART_OVERHEAD: usize = 64 * 1024;
/// The largest JSON body these routes read.
const MAX_JSON_BYTES: usize = 8 * 1024;
/// Most characters of a transcript.
const MAX_TRANSCRIPT_CHARS: usize = 4000;
/// Most bars of a waveform.
const MAX_PEAKS: usize = 200;
/// Rows in a page when the caller does not say.
const DEFAULT_LIMIT: i64 = 50;
/// The most rows one page may hold.
const MAX_LIMIT: i64 = 100;

// ---- the voice store -----------------------------------------------------------------------

/// Where voice notes are kept. The relay puts one in each request (an [`Extension`]); without one
/// the voice routes answer `503`. Production wraps Colony's media store ([`MediaVoiceStore`]).
#[async_trait]
pub trait VoiceStore: Send + Sync {
    /// Keep `bytes` under `id`.
    async fn put(&self, id: Uuid, bytes: Bytes) -> Result<(), String>;
    /// The bytes kept under `id`, if any.
    async fn get(&self, id: Uuid) -> Result<Option<Bytes>, String>;
}

/// What the relay puts in a request so the voice routes find the store.
#[derive(Clone)]
pub struct VoiceStoreHandle(pub Arc<dyn VoiceStore>);

/// A [`VoiceStore`] in memory: for tests and the canary harness.
#[derive(Debug, Clone, Default)]
pub struct MemoryVoiceStore {
    notes: Arc<Mutex<HashMap<Uuid, Bytes>>>,
    fail: Arc<Mutex<bool>>,
}

impl MemoryVoiceStore {
    /// Make every later call fail (a test of what the routes do when storage is down).
    pub fn set_failing(&self, failing: bool) {
        *self.fail.lock().unwrap_or_else(PoisonError::into_inner) = failing;
    }

    /// How many notes are kept.
    pub fn len(&self) -> usize {
        self.notes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether nothing is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn failing(&self) -> bool {
        *self.fail.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl VoiceStore for MemoryVoiceStore {
    async fn put(&self, id: Uuid, bytes: Bytes) -> Result<(), String> {
        if self.failing() {
            return Err("storage is down".to_owned());
        }
        self.notes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, bytes);
        Ok(())
    }

    async fn get(&self, id: Uuid) -> Result<Option<Bytes>, String> {
        if self.failing() {
            return Err("storage is down".to_owned());
        }
        Ok(self
            .notes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned())
    }
}

/// The adapter over Colony's media store (S3 or MinIO). Notes live under `ss/voice/<id>`.
#[derive(Clone)]
pub struct MediaVoiceStore(pub Arc<buzz_media::MediaStorage>);

impl MediaVoiceStore {
    fn key(id: Uuid) -> String {
        format!("ss/voice/{id}")
    }
}

#[async_trait]
impl VoiceStore for MediaVoiceStore {
    async fn put(&self, id: Uuid, bytes: Bytes) -> Result<(), String> {
        let mime = audio_mime(&bytes).unwrap_or("application/octet-stream");
        self.0
            .put(&Self::key(id), &bytes, mime)
            .await
            .map_err(|e| e.to_string())
    }

    async fn get(&self, id: Uuid) -> Result<Option<Bytes>, String> {
        let key = Self::key(id);
        if !self.0.head(&key).await.map_err(|e| e.to_string())? {
            return Ok(None);
        }
        self.0
            .get(&key)
            .await
            .map(|bytes| Some(Bytes::from(bytes)))
            .map_err(|e| e.to_string())
    }
}

/// The audio type of `bytes` by their first bytes, or `None` when they are not audio we take.
/// The part's declared type is checked as well; a caller cannot name its way past this.
pub fn audio_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        Some("audio/webm")
    } else if bytes.starts_with(b"OggS") {
        Some("audio/ogg")
    } else if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        Some("audio/mp4")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE" {
        Some("audio/wav")
    } else if bytes.starts_with(b"ID3")
        || (bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0)
    {
        Some("audio/mpeg")
    } else {
        None
    }
}

// ---- a small multipart reader --------------------------------------------------------------

/// One field of a multipart form.
#[derive(Debug)]
struct Field {
    name: String,
    content_type: Option<String>,
    data: Vec<u8>,
}

/// Why a form could not be read.
#[derive(Debug, PartialEq, Eq)]
enum FormError {
    /// Not a form we can read.
    Malformed,
}

/// The boundary of a `multipart/form-data` content type.
fn boundary_of(content_type: &str) -> Option<String> {
    let mut parts = content_type.split(';');
    if !parts
        .next()?
        .trim()
        .eq_ignore_ascii_case("multipart/form-data")
    {
        return None;
    }
    parts.find_map(|p| {
        let (key, value) = p.trim().split_once('=')?;
        if !key.trim().eq_ignore_ascii_case("boundary") {
            return None;
        }
        let value = value.trim().trim_matches('"');
        (!value.is_empty()
            && value.len() <= 70
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"'()+_,-./:=? ".contains(&b)))
        .then(|| value.to_owned())
    })
}

/// Where `needle` first occurs in `hay` at or after `from`.
fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() || from > hay.len() - needle.len() {
        return None;
    }
    let first = needle[0];
    let mut at = from;
    let last = hay.len() - needle.len();
    while at <= last {
        let step = hay[at..=last].iter().position(|b| *b == first)?;
        at += step;
        if &hay[at..at + needle.len()] == needle {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// Read a form: at most 8 fields, each with a unique name, headers of at most 2 KB.
fn read_form(body: &[u8], boundary: &str) -> Result<Vec<Field>, FormError> {
    const MAX_FIELDS: usize = 8;
    const MAX_HEADER: usize = 2048;
    let delimiter = format!("--{boundary}").into_bytes();
    let separator = format!("\r\n--{boundary}").into_bytes();
    if !body.starts_with(&delimiter) {
        return Err(FormError::Malformed);
    }
    let mut fields: Vec<Field> = Vec::new();
    let mut at = delimiter.len();
    loop {
        // After a delimiter: "--" ends the form, CRLF starts a field.
        match body.get(at..at + 2) {
            Some(b"--") => return Ok(fields),
            Some(b"\r\n") => at += 2,
            _ => return Err(FormError::Malformed),
        }
        if fields.len() >= MAX_FIELDS {
            return Err(FormError::Malformed);
        }
        let head_end = find(body, b"\r\n\r\n", at).ok_or(FormError::Malformed)?;
        if head_end - at > MAX_HEADER {
            return Err(FormError::Malformed);
        }
        let head = std::str::from_utf8(&body[at..head_end]).map_err(|_| FormError::Malformed)?;
        let data_start = head_end + 4;
        let data_end = find(body, &separator, data_start).ok_or(FormError::Malformed)?;
        let mut name = None;
        let mut content_type = None;
        for line in head.split("\r\n") {
            let (key, value) = line.split_once(':').ok_or(FormError::Malformed)?;
            if key.trim().eq_ignore_ascii_case("content-disposition") {
                name = value.split(';').find_map(|p| {
                    let (k, v) = p.trim().split_once('=')?;
                    (k.trim() == "name").then(|| v.trim().trim_matches('"').to_owned())
                });
            } else if key.trim().eq_ignore_ascii_case("content-type") {
                content_type = Some(value.trim().to_owned());
            }
        }
        let name = name.ok_or(FormError::Malformed)?;
        if fields.iter().any(|f| f.name == name) {
            return Err(FormError::Malformed);
        }
        fields.push(Field {
            name,
            content_type,
            data: body[data_start..data_end].to_vec(),
        });
        at = data_end + separator.len();
    }
}

// ---- small helpers -------------------------------------------------------------------------

/// The Johannesburg calendar day of an instant (South Africa has no daylight saving).
pub(crate) fn jhb_date(at: DateTime<Utc>) -> NaiveDate {
    (at + Duration::hours(2)).date_naive()
}

fn db_down(error: &sqlx::Error, what: &str) -> Response {
    tracing::error!(error = %error, "entrepreneur applications: {what} failed");
    unavailable()
}

fn activity_down(error: &activity::ActivityError, what: &str) -> Response {
    tracing::error!(error = %error, "entrepreneur applications: {what} activity line failed");
    unavailable()
}

pub(crate) fn refusal(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    error_response(status, code, message)
}

pub(crate) fn bad_body() -> Response {
    refusal(
        StatusCode::BAD_REQUEST,
        "bad_request",
        "That request was not understood.",
    )
}

/// A whole number setting, or the answer to send when it cannot be read.
pub(crate) async fn int_setting(pool: &sqlx::PgPool, key: &'static str) -> Result<i64, Response> {
    match settings::get(pool, key).await {
        Ok(value) => value.as_i64().ok_or_else(|| {
            tracing::error!(key, "setting is not a whole number");
            unavailable()
        }),
        Err(error) => {
            tracing::error!(error = %error, key, "setting could not be read");
            Err(unavailable())
        }
    }
}

/// A text setting, or the answer to send when it cannot be read.
async fn text_setting(pool: &sqlx::PgPool, key: &'static str) -> Result<String, Response> {
    match settings::get(pool, key).await {
        Ok(Value::String(text)) => Ok(text),
        Ok(_) => {
            tracing::error!(key, "setting is not text");
            Err(unavailable())
        }
        Err(error) => {
            tracing::error!(error = %error, key, "setting could not be read");
            Err(unavailable())
        }
    }
}

/// What a person gave about themselves, checked.
#[derive(Debug, Clone)]
pub(crate) struct Answers {
    pub name: String,
    pub cell: String,
    pub area: Option<String>,
    pub speaks: Vec<String>,
    pub hours_per_week: Option<String>,
    pub referrer: Option<String>,
}

/// A refusal with a status and a code, as the validators give it.
pub(crate) type Refusal = (StatusCode, &'static str, &'static str);

pub(crate) fn clean_text(raw: &str, max: usize) -> Option<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (text.chars().count() <= max && !text.chars().any(char::is_control)).then_some(text)
}

pub(crate) fn clean_name(raw: &str) -> Result<String, Refusal> {
    clean_text(raw, 100).filter(|n| !n.is_empty()).ok_or((
        StatusCode::UNPROCESSABLE_ENTITY,
        "bad_name",
        "Tell us your name.",
    ))
}

pub(crate) fn clean_cell(raw: &str) -> Result<String, Refusal> {
    normalize_cell(raw).ok_or((
        StatusCode::UNPROCESSABLE_ENTITY,
        "bad_cell",
        "That WhatsApp number does not look right.",
    ))
}

pub(crate) fn clean_area(raw: Option<&str>) -> Result<Option<String>, Refusal> {
    match raw {
        None => Ok(None),
        Some(raw) => clean_text(raw, 80)
            .map(|a| (!a.is_empty()).then_some(a))
            .ok_or((
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_area",
                "That place name does not look right.",
            )),
    }
}

fn clean_speaks(raw: &[String]) -> Result<Vec<String>, Refusal> {
    let bad = (
        StatusCode::UNPROCESSABLE_ENTITY,
        "bad_speaks",
        "Pick the languages you speak.",
    );
    if raw.is_empty() || raw.len() > 11 {
        return Err(bad);
    }
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let item = clean_text(item, 30).filter(|i| !i.is_empty()).ok_or(bad)?;
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&item)) {
            out.push(item);
        }
    }
    Ok(out)
}

fn clean_hours(raw: &str) -> Result<String, Refusal> {
    match raw {
        "under_10" | "10_to_20" | "over_20" => Ok(raw.to_owned()),
        _ => Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_hours",
            "Pick the hours a week you can give.",
        )),
    }
}

fn refuse(r: Refusal) -> Response {
    refusal(r.0, r.1, r.2)
}

// ---- POST /apply ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyBody {
    name: String,
    cell: String,
    #[serde(default)]
    area: Option<String>,
    speaks: Vec<String>,
    hours_per_week: String,
    #[serde(default, rename = "ref")]
    referrer: Option<String>,
}

#[allow(clippy::result_large_err)] // Response is the natural error type for axum handlers
fn parse_apply(body: &[u8]) -> Result<Answers, Response> {
    let body: ApplyBody = serde_json::from_slice(body).map_err(|_| bad_body())?;
    let referrer = body
        .referrer
        .as_deref()
        .and_then(|r| clean_text(r, 64))
        .filter(|r| !r.is_empty());
    Ok(Answers {
        name: clean_name(&body.name).map_err(refuse)?,
        cell: clean_cell(&body.cell).map_err(refuse)?,
        area: clean_area(body.area.as_deref()).map_err(refuse)?,
        speaks: clean_speaks(&body.speaks).map_err(refuse)?,
        hours_per_week: Some(clean_hours(&body.hours_per_week).map_err(refuse)?),
        referrer,
    })
}

async fn apply(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if !team.origin_ok(&headers) {
        return TeamError::BadOrigin.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let answers = match parse_apply(&body) {
        Ok(answers) => answers,
        Err(response) => return response,
    };
    let cell = answers.cell.clone();

    // Who may apply, and a declined person's wait: both answered before a code is made.
    let who = match text_setting(&state.pool, "apply.who_can_apply").await {
        Ok(who) => who,
        Err(response) => return response,
    };
    let head = {
        let mut conn = match state.pool.acquire().await {
            Ok(conn) => conn,
            Err(error) => return db_down(&error, "pool"),
        };
        match store::head_by_cell(&mut conn, &cell).await {
            Ok(head) => head,
            Err(error) => return db_down(&error, "lookup by cell"),
        }
    };
    if who == "invited" && head.as_ref().is_none_or(|h| h.source != "invite") {
        return refusal(
            StatusCode::FORBIDDEN,
            "apply_closed",
            "We are only taking people we invite right now.",
        );
    }
    let today = jhb_date(state.clock.now());
    if let Some(h) = &head {
        if h.status == "declined" && h.apply_again_from.is_some_and(|from| today < from) {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "too_soon",
                    "message": "You can apply again later.",
                    "applyAgainFrom": h.apply_again_from,
                })),
            )
                .into_response();
        }
    }

    // The limits of a code request, before a row is made, so a flood of numbers makes no rows.
    if let Err(response) = code_limits(&team, ip, &cell).await {
        return response;
    }

    if let Err(response) = put_on_file(&state, &answers, head.as_ref()).await {
        return response;
    }
    deliver_code(&state, &team, &cell, Some(&cell)).await
}

/// Make or refresh the person's row, in one transaction.
async fn put_on_file(
    state: &EntrepreneurState,
    answers: &Answers,
    head: Option<&store::ApplicantHead>,
) -> Result<(), Response> {
    let mut tx = state.pool.begin().await.map_err(|e| db_down(&e, "begin"))?;
    let referrer = match &answers.referrer {
        Some(slug) => store::referrer_by_slug(&mut tx, slug)
            .await
            .map_err(|e| db_down(&e, "referrer lookup"))?,
        None => None,
    };
    let applicant = NewApplicant {
        name: &answers.name,
        cell: &answers.cell,
        area: answers.area.as_deref(),
        speaks: &answers.speaks,
        hours_per_week: answers.hours_per_week.as_deref(),
        source: if referrer.is_some() {
            "entrepreneur"
        } else {
            "apply_page"
        },
        source_entrepreneur_id: referrer,
        invited_by: None,
        skip_voice: false,
        skip_waiting: false,
        language: "en",
    };
    match head {
        None => {
            // A second request for the same new number can win the insert: then it is on file
            // and nothing is written.
            store::insert_applicant(&mut tx, &applicant, state.clock.now())
                .await
                .map_err(|e| db_down(&e, "insert"))?;
        }
        Some(h) if h.status == "declined" => {
            store::reapply_declined(&mut tx, h.id, &applicant)
                .await
                .map_err(|e| db_down(&e, "apply again"))?;
        }
        Some(h) if h.status == "applied" && h.cell_confirmed_at.is_none() => {
            store::refresh_unconfirmed(&mut tx, h.id, &applicant)
                .await
                .map_err(|e| db_down(&e, "refresh"))?;
        }
        Some(_) => {}
    }
    tx.commit().await.map_err(|e| db_down(&e, "commit"))
}

// ---- POST /apply/voice ---------------------------------------------------------------------

/// The fields of the voice form, checked.
#[derive(Debug)]
struct VoiceForm {
    audio: Vec<u8>,
    seconds: i32,
    peaks: Value,
    transcript: Option<String>,
}

fn form_text(fields: &[Field], name: &str) -> Option<String> {
    let field = fields.iter().find(|f| f.name == name)?;
    String::from_utf8(field.data.clone()).ok()
}

#[allow(clippy::result_large_err)] // Response is the natural error type for axum handlers
fn parse_voice(headers: &HeaderMap, body: &[u8]) -> Result<VoiceForm, Response> {
    let boundary = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(boundary_of)
        .ok_or_else(bad_body)?;
    let fields = read_form(body, &boundary).map_err(|_| bad_body())?;
    let audio = fields.iter().find(|f| f.name == "audio").ok_or_else(|| {
        refusal(
            StatusCode::BAD_REQUEST,
            "no_audio",
            "Record your voice note first.",
        )
    })?;
    if audio.data.len() > MAX_AUDIO_BYTES {
        return Err(refusal(
            StatusCode::PAYLOAD_TOO_LARGE,
            "audio_too_big",
            "That recording is too big.",
        ));
    }
    let declared_audio = audio
        .content_type
        .as_deref()
        .is_some_and(|t| t.trim().to_ascii_lowercase().starts_with("audio/"));
    if !declared_audio || audio_mime(&audio.data).is_none() {
        return Err(refusal(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "not_audio",
            "That is not an audio recording.",
        ));
    }
    let bad_seconds = || {
        refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_seconds",
            "We could not read how long the recording is.",
        )
    };
    let seconds: f64 = form_text(&fields, "seconds")
        .and_then(|t| t.trim().parse().ok())
        .filter(|s: &f64| s.is_finite() && *s > 0.0 && *s < 1.0e6)
        .ok_or_else(bad_seconds)?;
    let seconds = seconds.ceil() as i32;
    if seconds > MAX_VOICE_SECONDS {
        return Err(refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_long",
            "Keep your voice note to 40 seconds.",
        ));
    }
    let peaks = match form_text(&fields, "peaks") {
        None => json!([]),
        Some(text) => {
            let value: Value = serde_json::from_str(&text).map_err(|_| bad_peaks())?;
            let ok = value.as_array().is_some_and(|bars| {
                bars.len() <= MAX_PEAKS
                    && bars
                        .iter()
                        .all(|b| b.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)))
            });
            if !ok {
                return Err(bad_peaks());
            }
            value
        }
    };
    let transcript = match form_text(&fields, "transcript") {
        None => None,
        Some(text) => {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.chars().count() > MAX_TRANSCRIPT_CHARS {
                return Err(refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "transcript_too_long",
                    "That transcript is too long.",
                ));
            }
            (!text.is_empty()).then_some(text)
        }
    };
    Ok(VoiceForm {
        audio: audio.data.clone(),
        seconds,
        peaks,
        transcript,
    })
}

fn bad_peaks() -> Response {
    refusal(
        StatusCode::UNPROCESSABLE_ENTITY,
        "bad_peaks",
        "We could not read the waveform.",
    )
}

async fn upload_voice(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    voices: Option<Extension<VoiceStoreHandle>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(e) = me.require_status(&[Status::Applied]) {
        return e.into_response();
    }
    let Some(Extension(VoiceStoreHandle(voices))) = voices else {
        tracing::error!("voice note route reached without a voice store");
        return unavailable();
    };
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let form = match parse_voice(&headers, &body) {
        Ok(form) => form,
        Err(response) => return response,
    };
    let media_id = Uuid::new_v4();
    if let Err(error) = voices.put(media_id, Bytes::from(form.audio)).await {
        tracing::error!(error = %error, "voice note could not be stored");
        return unavailable();
    }
    let transcript = form.transcript.clone();
    let result: Result<Option<store::VoiceSaved>, Response> = async {
        let mut tx = state
            .pool
            .begin()
            .await
            .map_err(|e| db_down(&e, "begin"))?;
        let saved = store::save_voice(
            &mut tx,
            me.id,
            &store::VoiceNote {
                media_id,
                seconds: form.seconds,
                peaks: &form.peaks,
                transcript: transcript.as_deref(),
            },
        )
        .await
        .map_err(|e| db_down(&e, "save voice"))?;
        let Some(saved) = saved else {
            return Ok(None);
        };
        if saved.first {
            activity::record(
                &mut tx,
                Entry {
                    actor: Actor::Entrepreneur(me.id),
                    action: "entrepreneur.applied",
                    target: Target::new("entrepreneur", me.id),
                    details: json!({"voiceSeconds": form.seconds, "hasTranscript": transcript.is_some()}),
                },
            )
            .await
            .map_err(|e| activity_down(&e, "applied"))?;
        }
        // The one place the score job is queued: after every voice upload, transcript or not
        // (the phone's speech recognition hearing nothing does not stop the scoring).
        state
            .ports
            .jobs
            .enqueue(
                &mut tx,
                JobRequest::ScoreApplication {
                    application_id: saved.application_id,
                },
            )
            .await
            .map_err(|error| {
                tracing::error!(error = %error, "could not queue the voice note score");
                unavailable()
            })?;
        tx.commit().await.map_err(|e| db_down(&e, "commit"))?;
        Ok(Some(saved))
    }
    .await;
    match result {
        Ok(Some(_)) => Json(json!({
            "status": "applied",
            "voiceSeconds": form.seconds,
            "scored": false,
        }))
        .into_response(),
        Ok(None) => refusal(
            StatusCode::CONFLICT,
            "already_decided",
            "Your application has already been looked at.",
        ),
        Err(response) => response,
    }
}

// ---- GET /apply/status ---------------------------------------------------------------------

async fn apply_status(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    let found: Result<_, sqlx::Error> = async {
        let mut conn = state.pool.acquire().await?;
        let head: Option<(Option<i32>, bool, Option<NaiveDate>)> = sqlx::query_as(
            "SELECT a.voice_seconds, a.voice_media_id IS NOT NULL, e.apply_again_from \
             FROM ss_entrepreneurs e LEFT JOIN ss_applications a ON a.entrepreneur_id = e.id \
             WHERE e.id = $1",
        )
        .bind(me.id)
        .fetch_optional(&mut *conn)
        .await?;
        let position = if me.status == Status::Waiting {
            store::waiting_position(&mut conn, me.id).await?
        } else {
            None
        };
        Ok((head, position))
    }
    .await;
    match found {
        Ok((Some((seconds, has_voice, again)), position)) => Json(json!({
            "status": me.status.as_str(),
            "hasVoice": has_voice,
            "voiceSeconds": seconds,
            "applyAgainFrom": again,
            "waitingPosition": position,
        }))
        .into_response(),
        Ok((None, _)) => error_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is nothing there.",
        ),
        Err(error) => db_down(&error, "status"),
    }
}

// ---- admin: the list -----------------------------------------------------------------------

#[derive(Deserialize)]
struct ListQuery {
    state: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

fn encode_cursor(row: &ListRow) -> String {
    URL_SAFE_NO_PAD.encode(format!(
        "{}.{}",
        row.created_at.timestamp_micros(),
        row.entrepreneur_id
    ))
}

fn decode_cursor(text: &str) -> Option<After> {
    let raw = String::from_utf8(URL_SAFE_NO_PAD.decode(text).ok()?).ok()?;
    let (micros, id) = raw.split_once('.')?;
    Some(After {
        created_at: Utc.timestamp_micros(micros.parse().ok()?).single()?,
        id: id.parse().ok()?,
    })
}

fn source_json(row_source: &str, name: Option<&str>) -> Value {
    match row_source {
        "invite" => json!({"kind": "invite"}),
        "entrepreneur" => json!({"kind": "person", "name": name}),
        _ => json!({"kind": "apply"}),
    }
}

fn progress_json(p: &store::JoiningProgress) -> Value {
    json!({
        "agreementSignedAt": p.signed_at,
        "lessonsDone": p.lessons_done,
        "quizPassed": p.quiz_passed,
        "practicePassed": p.practice_passed,
        "trialCalls": p.trial_calls,
        "payoutDetails": p.bank_saved,
    })
}

async fn list_applications(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Query(query): Query<ListQuery>,
) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let tab = match query.state.as_deref() {
        None => Tab::New,
        Some(text) => match Tab::parse(text) {
            Some(tab) => tab,
            None => {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "bad_state",
                    "That group does not exist.",
                )
            }
        },
    };
    let after = match query.cursor.as_deref() {
        None => None,
        Some(text) => match decode_cursor(text) {
            Some(after) => Some(after),
            None => {
                return refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "bad_cursor",
                    "That page marker is not one of ours.",
                )
            }
        },
    };
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let max_active = match int_setting(&state.pool, "entrepreneurs.max_active").await {
        Ok(n) => n,
        Err(response) => return response,
    };
    let built: Result<Value, sqlx::Error> = async {
        let mut conn = state.pool.acquire().await?;
        let counts = store::counts(&mut conn).await?;
        let mut rows = store::page(&mut conn, tab, after, limit + 1).await?;
        let has_more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
        rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        let next_cursor = has_more.then(|| rows.last().map(encode_cursor)).flatten();
        let ids: Vec<Uuid> = rows.iter().map(|r| r.entrepreneur_id).collect();
        let progress = if tab == Tab::Joining {
            Some(store::joining_progress(&mut conn, &ids).await?)
        } else {
            None
        };
        let positions = if tab == Tab::Waiting {
            Some(store::waiting_positions(&mut conn, &ids).await?)
        } else {
            None
        };
        let applicants: Vec<Value> = rows
            .iter()
            .map(|r| {
                let mut row = json!({
                    "id": r.application_id,
                    "entrepreneurId": r.entrepreneur_id,
                    "name": r.name,
                    "area": r.area,
                    "source": source_json(&r.source, r.source_name.as_deref()),
                    "speaks": r.speaks,
                    "hoursPerWeek": r.hours_per_week,
                    "rating": r.rating,
                    "voiceSeconds": r.voice_seconds,
                    "status": r.status,
                    "appliedAt": r.created_at,
                    "approvedAt": r.approved_at,
                    "applyAgainFrom": r.apply_again_from,
                });
                if let Some(progress) = &progress {
                    if let Some(p) = progress.get(&r.entrepreneur_id) {
                        row["progress"] = progress_json(p);
                    }
                }
                if let Some(positions) = &positions {
                    row["waitingPosition"] = json!(positions.get(&r.entrepreneur_id));
                }
                row
            })
            .collect();
        Ok(json!({
            "needsCount": counts.new,
            "tiles": {
                "new": counts.new,
                "oldestNewAt": counts.oldest_new,
                "joining": counts.joining,
                "onTrialCalls": counts.on_trial,
                "active": counts.active,
                "maxActive": max_active,
                "waitingList": counts.waiting,
            },
            "counts": {
                "new": counts.new,
                "joining": counts.joining,
                "waiting": counts.waiting,
                "declined": counts.declined,
            },
            "state": query.state.as_deref().unwrap_or("new"),
            "applicants": applicants,
            "nextCursor": next_cursor,
        }))
    }
    .await;
    match built {
        Ok(body) => Json(body).into_response(),
        Err(error) => db_down(&error, "list"),
    }
}

// ---- admin: one application ----------------------------------------------------------------

fn voice_url(application_id: Uuid) -> String {
    format!("/api/ss/entrepreneurs/applications/{application_id}/voice")
}

async fn one_application(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let max_active = match int_setting(&state.pool, "entrepreneurs.max_active").await {
        Ok(n) => n,
        Err(response) => return response,
    };
    let built: Result<Option<Value>, sqlx::Error> = async {
        let mut conn = state.pool.acquire().await?;
        let Some(d) = store::detail(&mut conn, id).await? else {
            return Ok(None);
        };
        let progress = store::joining_progress(&mut conn, &[d.entrepreneur_id]).await?;
        let active = store::count_active(&mut conn).await?;
        let position = if d.status == "waiting" {
            store::waiting_position(&mut conn, d.entrepreneur_id).await?
        } else {
            None
        };
        let progress = progress.get(&d.entrepreneur_id).map(progress_json);
        // Approvable exactly when the decide route would take an approval: undecided, and
        // (room left, or the waiting list was skipped for this person).
        let can_approve = d.decision.is_none() && (d.skip_waiting || active < max_active);
        Ok(Some(json!({
            "id": d.application_id,
            "entrepreneurId": d.entrepreneur_id,
            "name": d.name,
            "status": d.status,
            "appliedAt": d.created_at,
            "rating": d.rating,
            "voice": d.voice_media_id.map(|_| json!({
                "src": voice_url(d.application_id),
                "seconds": d.voice_seconds,
                "peaks": d.peaks,
            })),
            "transcript": d.transcript,
            "checks": d.checks,
            "answers": {
                "area": d.area,
                "speaks": d.speaks,
                "hoursPerWeek": d.hours_per_week,
                "whatsapp": {"number": d.cell, "confirmed": d.cell_confirmed_at.is_some()},
                "source": source_json(&d.source, d.source_name.as_deref()),
            },
            "skipVoice": d.skip_voice,
            "skipWaiting": d.skip_waiting,
            "decision": d.decision.map(|decision| json!({
                "decision": decision,
                "decidedAt": d.decided_at,
                "reason": d.decline_reason,
            })),
            "applyAgainFrom": d.apply_again_from,
            "waitingPosition": position,
            "progress": progress,
            "room": {"active": active, "maxActive": max_active},
            "canApprove": can_approve,
        })))
    }
    .await;
    match built {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => refusal(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is nothing there.",
        ),
        Err(error) => db_down(&error, "detail"),
    }
}

async fn voice_audio(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    voices: Option<Extension<VoiceStoreHandle>>,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let Some(Extension(VoiceStoreHandle(voices))) = voices else {
        return unavailable();
    };
    let media = async {
        let mut conn = state.pool.acquire().await?;
        store::voice_media(&mut conn, id).await
    }
    .await;
    let media = match media {
        Ok(Some(media)) => media,
        Ok(None) => {
            return refusal(
                StatusCode::NOT_FOUND,
                "not_found",
                "There is nothing there.",
            )
        }
        Err(error) => return db_down(&error, "voice lookup"),
    };
    match voices.get(media).await {
        Ok(Some(bytes)) => {
            let mime = audio_mime(&bytes).unwrap_or("application/octet-stream");
            let mut response = bytes.into_response();
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            response
        }
        Ok(None) => refusal(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is nothing there.",
        ),
        Err(error) => {
            tracing::error!(error = %error, "voice note could not be read");
            unavailable()
        }
    }
}

// ---- admin: decide -------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecideBody {
    decision: String,
    #[serde(default)]
    reason: Option<String>,
}

/// Whether there is room for one more active person, under the room lock the caller holds.
/// `Err` holds the `409 full` answer.
pub(crate) async fn check_room(
    conn: &mut PgConnection,
    cap: i64,
) -> Result<Result<(), Response>, sqlx::Error> {
    let active = store::count_active(conn).await?;
    let room = lifecycle::room(
        u32::try_from(cap.max(0)).unwrap_or(u32::MAX),
        u32::try_from(active.max(0)).unwrap_or(u32::MAX),
    );
    if room == 0 {
        return Ok(Err((
            StatusCode::CONFLICT,
            Json(json!({
                "error": "full",
                "message": "There is no room for another person right now.",
                "maxActive": cap,
                "active": active,
            })),
        )
            .into_response()));
    }
    Ok(Ok(()))
}

async fn decide(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<DecideBody>(&body) else {
        return bad_body();
    };
    let (decision, event, action) = match request.decision.as_str() {
        "approve" => (Decision::Approve, Event::Approve, "entrepreneur.approved"),
        "waiting_list" => (
            Decision::WaitingList,
            Event::Waitlist,
            "entrepreneur.waitlisted",
        ),
        "decline" => (Decision::Decline, Event::Decline, "entrepreneur.declined"),
        _ => {
            return refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_decision",
                "Choose approve, waiting list or decline.",
            )
        }
    };
    let reason = match request.reason.as_deref().map(|r| clean_text(r, 500)) {
        None => None,
        Some(Some(text)) => Some(text).filter(|t| !t.is_empty()),
        Some(None) => {
            return refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_reason",
                "That reason is too long.",
            )
        }
    };
    let cap = match int_setting(&state.pool, "entrepreneurs.max_active").await {
        Ok(n) => n,
        Err(response) => return response,
    };
    let again_days = match int_setting(&state.pool, "apply.again_after_days").await {
        Ok(n) => u32::try_from(n.max(0)).unwrap_or(u32::MAX),
        Err(response) => return response,
    };
    let now = state.clock.now();
    let done: Result<Result<Value, Response>, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        let Some(d) = store::detail_for_update(&mut tx, id).await? else {
            return Ok(Err(refusal(
                StatusCode::NOT_FOUND,
                "not_found",
                "There is nothing there.",
            )));
        };
        let from = Status::parse(&d.status).unwrap_or(Status::Left);
        let to = match lifecycle::transition(from, event) {
            Ok(to) => to,
            Err(_) => {
                return Ok(Err((
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "already_decided",
                        "message": "This application has already been decided.",
                        "status": d.status,
                    })),
                )
                    .into_response()))
            }
        };
        if decision == Decision::Approve {
            store::lock_room(&mut tx).await?;
            if !d.skip_waiting {
                if let Err(full) = check_room(&mut tx, cap).await? {
                    return Ok(Err(full));
                }
            }
        }
        let again = (decision == Decision::Decline)
            .then(|| lifecycle::apply_again_from(jhb_date(now), again_days));
        store::record_decision(
            &mut tx,
            d.application_id,
            d.entrepreneur_id,
            decision,
            to.as_str(),
            admin.id,
            reason.as_deref(),
            again,
            now,
        )
        .await?;
        let line = activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(admin.id),
                action,
                target: Target::new("entrepreneur", d.entrepreneur_id),
                details: json!({"applicationId": d.application_id, "from": from.as_str()}),
            },
        )
        .await;
        if let Err(error) = line {
            return Ok(Err(activity_down(&error, "decision")));
        }
        let position = if to == Status::Waiting {
            store::waiting_position(&mut tx, d.entrepreneur_id).await?
        } else {
            None
        };
        tx.commit().await?;
        Ok(Ok(json!({
            "id": d.application_id,
            "entrepreneurId": d.entrepreneur_id,
            "status": to.as_str(),
            "decision": decision.as_str(),
            "applyAgainFrom": again,
            "waitingPosition": position,
            "nextStep": (to == Status::Approved).then_some(NextStep::Agreement.as_str()),
        })))
    }
    .await;
    match done {
        Ok(Ok(body)) => {
            tell_person(&state, &body, decision).await;
            Json(body).into_response()
        }
        Ok(Err(response)) => response,
        Err(error) => db_down(&error, "decision"),
    }
}

/// Tell the person what was decided, after it is saved. A failed notice is logged and does not
/// undo the decision: the person sees the same on their next sign-in.
async fn tell_person(state: &EntrepreneurState, body: &Value, decision: Decision) {
    let Some(person) = body
        .get("entrepreneurId")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<Uuid>().ok())
    else {
        return;
    };
    let (kind, text) = match decision {
        Decision::Approve => (
            "application_approved",
            "You are in. Open Signal Story to read and sign your agreement.".to_owned(),
        ),
        Decision::WaitingList => (
            "application_waitlisted",
            "You are on the waiting list. We will message you when there is room.".to_owned(),
        ),
        Decision::Decline => {
            let from = body
                .get("applyAgainFrom")
                .and_then(Value::as_str)
                .unwrap_or_default();
            (
                "application_declined",
                format!("Thank you for applying. You can apply again from {from}."),
            )
        }
    };
    if let Err(error) = state
        .ports
        .notices
        .notify_entrepreneur(person, kind, &text)
        .await
    {
        tracing::warn!(error = %error, kind, "the decision notice was not sent");
    }
}

// ---- admin: nudge --------------------------------------------------------------------------

async fn nudge(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let found: Result<Option<(Uuid, String, store::JoiningProgress)>, sqlx::Error> = async {
        let mut conn = state.pool.acquire().await?;
        let Some(person) = store::person_of_application(&mut conn, id).await? else {
            return Ok(None);
        };
        let progress = store::joining_progress(&mut conn, &[person.id]).await?;
        Ok(Some((
            person.id,
            person.status,
            progress.get(&person.id).cloned().unwrap_or_default(),
        )))
    }
    .await;
    let (person, status, progress) = match found {
        Ok(Some(found)) => found,
        Ok(None) => {
            return refusal(
                StatusCode::NOT_FOUND,
                "not_found",
                "There is nothing there.",
            )
        }
        Err(error) => return db_down(&error, "nudge lookup"),
    };
    if status != "approved" && status != "trial" {
        return refusal(
            StatusCode::CONFLICT,
            "not_joining",
            "Only people who are joining can be nudged.",
        );
    }
    let text = if progress.signed_at.is_none() {
        "Your agreement is waiting. Open Signal Story to read and sign it."
    } else if progress.lessons_done < 3 {
        "Your training is waiting. It takes about 10 minutes on your phone."
    } else if !progress.quiz_passed {
        "Your quiz is waiting. You need 6 of 8 to pass."
    } else if !progress.practice_passed {
        "Your practice call is waiting. An agent plays the owner."
    } else {
        "Your trial calls are waiting. Open Signal Story to make them."
    };
    if let Err(error) = state
        .ports
        .notices
        .notify_entrepreneur(person, "joining_nudge", text)
        .await
    {
        tracing::warn!(error = %error, "the nudge was not sent");
        return refusal(
            StatusCode::BAD_GATEWAY,
            "not_sent",
            "We could not send that message. Try again.",
        );
    }
    let line = async {
        let mut tx = state.pool.begin().await?;
        let line = activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(admin.id),
                action: "entrepreneur.nudged",
                target: Target::new("entrepreneur", person),
                details: json!({"applicationId": id}),
            },
        )
        .await;
        if let Err(error) = line {
            return Ok(Err(error));
        }
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Ok(()))
    }
    .await;
    match line {
        Ok(Ok(())) => Json(json!({"sent": true})).into_response(),
        Ok(Err(error)) => activity_down(&error, "nudge"),
        Err(error) => db_down(&error, "nudge activity"),
    }
}

// ---- registration --------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    let json_routes = Router::new()
        .route("/api/ss/team/apply", post(apply))
        .route("/api/ss/team/apply/confirm", post(auth::verify_code))
        .route("/api/ss/team/apply/status", get(apply_status))
        .route("/api/ss/entrepreneurs/applications", get(list_applications))
        .route(
            "/api/ss/entrepreneurs/applications/{id}",
            get(one_application),
        )
        .route(
            "/api/ss/entrepreneurs/applications/{id}/voice",
            get(voice_audio),
        )
        .route(
            "/api/ss/entrepreneurs/applications/{id}/decide",
            post(decide),
        )
        .route("/api/ss/entrepreneurs/applications/{id}/nudge", post(nudge))
        .layer(DefaultBodyLimit::max(MAX_JSON_BYTES));
    // The voice form is the only body of this size; its limit is checked while the body is read.
    let voice_routes = Router::new()
        .route("/api/ss/team/apply/voice", post(upload_voice))
        .layer(DefaultBodyLimit::max(MAX_AUDIO_BYTES + MULTIPART_OVERHEAD));
    json_routes.merge(voice_routes)
}

/// The scheduled jobs of this module (none: a decision and a voice note are made by a person).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(boundary: &str, parts: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, ctype, data) in parts {
            out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n").as_bytes(),
            );
            if let Some(ctype) = ctype {
                out.extend_from_slice(format!("Content-Type: {ctype}\r\n").as_bytes());
            }
            out.extend_from_slice(b"\r\n");
            out.extend_from_slice(data);
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        out
    }

    #[test]
    fn a_form_reads_back_field_by_field() {
        let body = form(
            "xyz",
            &[
                ("seconds", None, b"31"),
                (
                    "audio",
                    Some("audio/webm"),
                    b"\x1a\x45\xdf\xa3\r\n--xy not the end",
                ),
            ],
        );
        let fields = read_form(&body, "xyz").expect("reads");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "seconds");
        assert_eq!(fields[0].data, b"31");
        assert_eq!(fields[1].content_type.as_deref(), Some("audio/webm"));
        assert_eq!(fields[1].data, b"\x1a\x45\xdf\xa3\r\n--xy not the end");
    }

    #[test]
    fn a_broken_form_is_refused() {
        assert_eq!(
            read_form(b"nonsense", "xyz").unwrap_err(),
            FormError::Malformed
        );
        // No closing delimiter.
        assert!(read_form(
            b"--xyz\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\nx",
            "xyz"
        )
        .is_err());
        // The same name twice.
        let twice = form("b", &[("a", None, b"1"), ("a", None, b"2")]);
        assert!(read_form(&twice, "b").is_err());
        // Too many fields.
        let many: Vec<(String, Vec<u8>)> = (0..9).map(|i| (format!("f{i}"), vec![b'x'])).collect();
        let parts: Vec<(&str, Option<&str>, &[u8])> = many
            .iter()
            .map(|(n, d)| (n.as_str(), None, d.as_slice()))
            .collect();
        assert!(read_form(&form("b", &parts), "b").is_err());
    }

    #[test]
    fn the_boundary_is_read_from_the_content_type() {
        assert_eq!(
            boundary_of("multipart/form-data; boundary=----abc123").as_deref(),
            Some("----abc123")
        );
        assert_eq!(
            boundary_of("multipart/form-data; charset=utf-8; boundary=\"q w\"").as_deref(),
            Some("q w")
        );
        assert_eq!(boundary_of("application/json"), None);
        assert_eq!(boundary_of("multipart/form-data"), None);
    }

    #[test]
    fn audio_is_known_by_its_first_bytes() {
        assert_eq!(audio_mime(b"\x1a\x45\xdf\xa3rest"), Some("audio/webm"));
        assert_eq!(audio_mime(b"OggSrest"), Some("audio/ogg"));
        assert_eq!(audio_mime(b"\0\0\0\x20ftypM4A rest"), Some("audio/mp4"));
        assert_eq!(audio_mime(b"RIFF\0\0\0\0WAVEfmt "), Some("audio/wav"));
        assert_eq!(audio_mime(b"ID3\x04rest"), Some("audio/mpeg"));
        assert_eq!(audio_mime(b"\xff\xfbrest"), Some("audio/mpeg"));
        assert_eq!(audio_mime(b"<html>not audio"), None);
        assert_eq!(audio_mime(b""), None);
    }

    #[test]
    fn the_johannesburg_day_is_two_hours_ahead() {
        let at = Utc.with_ymd_and_hms(2026, 12, 8, 22, 30, 0).unwrap();
        assert_eq!(jhb_date(at), NaiveDate::from_ymd_opt(2026, 12, 9).unwrap());
    }

    #[test]
    fn a_cursor_survives_the_round_trip() {
        let after = After {
            created_at: Utc.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap(),
            id: Uuid::new_v4(),
        };
        let text = URL_SAFE_NO_PAD.encode(format!(
            "{}.{}",
            after.created_at.timestamp_micros(),
            after.id
        ));
        assert_eq!(decode_cursor(&text), Some(after));
        assert_eq!(decode_cursor("not a cursor"), None);
    }
}
