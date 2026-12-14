//! The agreement, training, quiz and practice call.
//!
//! Portal routes (`/api/ss/team`, a person who is approved or working; the guide routes are in
//! `content.rs`):
//!
//! * `GET /agreement`, `POST /agreement/code`, `POST /agreement/sign { code }`: the newest text,
//!   a WhatsApp code to the person's own number, and the signature. A signature keeps the version,
//!   the time and the id of the code check as evidence (never the code). Signing the same version
//!   twice changes nothing. A new version makes `needsSignature` true for everyone who signed an
//!   older one, and the training routes answer `409 sign_again` until they sign.
//! * `GET /training`, `GET /training/steps/{slug}`, `POST /training/steps/{slug}/done`: the five
//!   steps in portal order, a lesson's content, and marking a lesson done.
//! * `GET /quiz` (no key), `POST /quiz { answers[] }`: 8 questions, marked by
//!   [`lifecycle::quiz`]; the pass mark is `training.quiz_pass_mark` (6). A try that fails answers
//!   with the wrong topics and their answers; every try is kept.
//! * `POST /practice`, `GET /practice/{id}`, `POST /practice/{id}/turn { text }`,
//!   `POST /practice/{id}/end`: a practice call with an agent that plays the owner.
//!
//! Admin routes (`/api/ss/entrepreneurs`, `ApproveEntrepreneurs`): `GET /training` and
//! `GET /agreements`.
//!
//! ## The practice call
//!
//! It needs the signed agreement, the lessons and the quiz (each as far as `training.must_pass.*`
//! says), else `409 not_yet` with what is missing; and a Mac to answer: with no online home
//! computer for the Support agent it is `503 agents_offline`. The phone sends each line as text
//! (`/turn`, at most 600 characters and 30 turns a call); the turn is stored and a `practice_turn`
//! job is queued in the same transaction. The Mac's answer arrives through [`record_agent_turn`]
//! (Task 40 calls it): the owner's line, a hint, and four claimed checks.
//!
//! **No AI text passes anyone.** A claimed check counts only when its quote is word for word inside
//! a single line the entrepreneur said (a line of the stored transcript, never the owner's) AND the
//! quote holds the phrase of its rule: `said_who` "Signal Story", `said_why` "website" or
//! "preview", `sent_link` "link", `asked_next_step` "start". A tick that fails either is dropped. The
//! server counts the verified checks; at `training.practice_pass_checks` (3 of 4) the call is
//! passed, the person moves from `approved` to `trial` and `practice.passed` is written.
//!
//! ## Cost shapes
//!
//! Everything reads one person, one practice call (primary key) or the five-row step table; see
//! `buzz_db::ss_entrepreneurs::training`. Each route first probes the seed (three tiny
//! reads, see `content.rs`). The Mac check is one primary key read of the Support agent joined to
//! its home computer.

use std::collections::{HashMap, HashSet};

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use buzz_core::ss_entrepreneurs::lifecycle::{self, Status};
use buzz_db::ss_entrepreneurs::training::{self as store, PracticeRow, StepRow};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

use super::auth::{
    capped_refusal, code_limits, deliver_code, note_capped, wrong_code, Checked,
    CurrentEntrepreneur, Team,
};
use super::content::{self, ensure_seeded, public_body, quiz_questions};
use super::jobs::Job;
use super::ports::JobRequest;
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::auth_link::{body_refused, unavailable, ClientIp};
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::session::error_response;
use crate::ss::settings;

/// The activity actions this module writes.
pub const ACTIONS: [&str; 4] = [
    "agreement.signed",
    "training.step_done",
    "quiz.result",
    "practice.passed",
];

/// The permission the admin routes need.
pub const PERMISSION: Permission = Permission::ApproveEntrepreneurs;

/// Turns (lines the entrepreneur says) one practice call may hold.
pub const MAX_TURNS: usize = 30;
/// Characters one turn may hold.
pub const MAX_TURN_CHARS: usize = 600;
/// Characters of the owner's line and hint that are kept.
const MAX_OWNER_CHARS: usize = 240;
/// The largest body these routes read.
const MAX_BODY_BYTES: usize = 8 * 1024;

/// People who sign the agreement and train: approved, then every working status (a working person
/// signs a new version too and may read the lessons again).
const JOINING: [Status; 5] = [
    Status::Approved,
    Status::Trial,
    Status::Active,
    Status::OnBreak,
    Status::Paused,
];
/// People who may start a practice call.
const PRACTISING: [Status; 3] = [Status::Approved, Status::Trial, Status::Active];

/// The four checks of the practice call and the words each must hold, in the order of the board.
pub const PRACTICE_CHECKS: [(&str, &[&str]); 4] = [
    ("said_who", &["signal story"]),
    ("said_why", &["website", "preview"]),
    ("sent_link", &["link"]),
    ("asked_next_step", &["start"]),
];

// ---- the evidence rule ---------------------------------------------------------------------

/// A check the agent says it saw: its name, whether it saw it and the words it points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimedCheck {
    /// `said_who`, `said_why`, `sent_link` or `asked_next_step`.
    pub id: String,
    /// What the agent says.
    pub done: bool,
    /// The words it points at.
    pub quote: Option<String>,
}

/// The words of `text`, lowercased, with everything that is not a letter or a digit dropped
/// out between them ("link." is the word "link").
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether any of `phrases` is in `quote` as whole words: "blink" does not hold "link" and
/// "restart" does not hold "start"; "Signal Story" holds only as those two words in order.
fn phrase_held(quote: &str, phrases: &[&str]) -> bool {
    let words = words_of(quote);
    phrases.iter().any(|phrase| {
        let wanted = words_of(phrase);
        !wanted.is_empty()
            && words
                .windows(wanted.len())
                .any(|window| window == wanted.as_slice())
    })
}

/// Whether a claimed check holds: it is one of the four, it says done, and its quote is word for
/// word inside ONE of `spoken` (the lines the entrepreneur said) and holds its rule's phrase
/// as whole words.
pub fn check_holds(claim: &ClaimedCheck, spoken: &[&str]) -> bool {
    let Some((_, phrases)) = PRACTICE_CHECKS.iter().find(|(id, _)| *id == claim.id) else {
        return false;
    };
    if !claim.done {
        return false;
    }
    let Some(quote) = claim.quote.as_deref().map(str::trim) else {
        return false;
    };
    if quote.is_empty() || quote.chars().count() > MAX_TURN_CHARS {
        return false;
    }
    if !spoken.iter().any(|line| line.contains(quote)) {
        return false;
    }
    phrase_held(quote, phrases)
}

/// The checks that hold, merged with those that already held (a verified check stays verified):
/// `{ id: { done: true, quote, turnNo } }`.
pub fn verified_checks(
    transcript: &Value,
    already: &Value,
    claims: &[ClaimedCheck],
    turn_no: u32,
) -> Value {
    let spoken: Vec<&str> = transcript
        .as_array()
        .map(|turns| {
            turns
                .iter()
                .filter(|t| t.get("role").and_then(Value::as_str) == Some("entrepreneur"))
                .filter_map(|t| t.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let mut out: Map<String, Value> = already.as_object().cloned().unwrap_or_default();
    for claim in claims {
        if !out.contains_key(&claim.id) && check_holds(claim, &spoken) {
            out.insert(
                claim.id.clone(),
                json!({"done": true, "quote": claim.quote.as_deref().map(str::trim), "turnNo": turn_no}),
            );
        }
    }
    Value::Object(out)
}

fn ticked(checks: &Value) -> usize {
    PRACTICE_CHECKS
        .iter()
        .filter(|(id, _)| {
            checks
                .get(*id)
                .and_then(|c| c.get("done"))
                .and_then(Value::as_bool)
                == Some(true)
        })
        .count()
}

fn spoken_turns(transcript: &Value) -> usize {
    transcript
        .as_array()
        .map(|turns| {
            turns
                .iter()
                .filter(|t| t.get("role").and_then(Value::as_str) == Some("entrepreneur"))
                .count()
        })
        .unwrap_or(0)
}

// ---- small helpers -------------------------------------------------------------------------

fn db_down(error: &sqlx::Error, what: &str) -> Response {
    tracing::error!(error = %error, "entrepreneur joining: {what} failed");
    unavailable()
}

fn activity_down(error: &activity::ActivityError, what: &str) -> Response {
    tracing::error!(error = %error, "entrepreneur joining: {what} activity line failed");
    unavailable()
}

fn not_found() -> Response {
    error_response(
        StatusCode::NOT_FOUND,
        "not_found",
        "There is nothing there.",
    )
}

fn bad_body() -> Response {
    error_response(
        StatusCode::BAD_REQUEST,
        "bad_request",
        "That request was not understood.",
    )
}

fn sign_again() -> Response {
    error_response(
        StatusCode::CONFLICT,
        "sign_again",
        "We changed the agreement. Please read it and sign again.",
    )
}

async fn seeded(state: &EntrepreneurState) -> Result<(), Response> {
    ensure_seeded(&state.pool)
        .await
        .map_err(|e| db_down(&e, "seed"))
}

/// The newest agreement version and whether this person has signed it.
async fn signed_latest(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(i32, Option<DateTime<Utc>>)>, sqlx::Error> {
    let Some(latest) = store::latest_agreement(conn).await? else {
        return Ok(None);
    };
    let at = store::signature_at(conn, id, latest.version).await?;
    Ok(Some((latest.version, at)))
}

/// `Some(response)` when the person has not signed the newest agreement (`409 sign_again`).
async fn must_sign(state: &EntrepreneurState, id: Uuid) -> Result<(), Response> {
    let found = async {
        let mut conn = state.pool.acquire().await?;
        signed_latest(&mut conn, id).await
    }
    .await;
    match found {
        Ok(Some((_, None))) => Err(sign_again()),
        Ok(_) => Ok(()),
        Err(error) => Err(db_down(&error, "signature check")),
    }
}

async fn bool_setting(state: &EntrepreneurState, key: &'static str) -> Result<bool, Response> {
    match settings::get(&state.pool, key).await {
        Ok(Value::Bool(b)) => Ok(b),
        Ok(_) | Err(_) => {
            tracing::error!(key, "setting could not be read as a switch");
            Err(unavailable())
        }
    }
}

async fn int_setting(state: &EntrepreneurState, key: &'static str) -> Result<i64, Response> {
    super::apply::int_setting(&state.pool, key).await
}

fn step_title(step: &StepRow) -> Value {
    step.body.get("title").cloned().unwrap_or(Value::Null)
}

// ---- the agreement -------------------------------------------------------------------------

async fn get_agreement(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    let found = async {
        let mut conn = state.pool.acquire().await?;
        let Some(latest) = store::latest_agreement(&mut conn).await? else {
            return Ok(None);
        };
        let signed_at = store::signature_at(&mut conn, me.id, latest.version).await?;
        Ok::<_, sqlx::Error>(Some((latest, signed_at)))
    }
    .await;
    match found {
        Ok(Some((latest, signed_at))) => Json(json!({
            "version": latest.version,
            "lines": latest.lines,
            "signed": signed_at.is_some(),
            "signedAt": signed_at,
            "needsSignature": signed_at.is_none(),
        }))
        .into_response(),
        Ok(None) => unavailable(),
        Err(error) => db_down(&error, "agreement read"),
    }
}

async fn agreement_code(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    ClientIp(ip): ClientIp,
    me: CurrentEntrepreneur,
) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    let cell: Result<Option<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT cell FROM ss_entrepreneurs WHERE id = $1")
            .bind(me.id)
            .fetch_optional(&state.pool)
            .await;
    let cell = match cell {
        Ok(Some(cell)) => cell,
        Ok(None) => return not_found(),
        Err(error) => return db_down(&error, "cell lookup"),
    };
    // The same gap and hourly limits as every other code request for this number.
    if let Err(refusal) = code_limits(&team, ip, &cell).await {
        return refusal;
    }
    deliver_code(&state, &team, &cell, Some(&cell)).await
}

#[derive(Deserialize)]
struct SignBody {
    code: String,
    #[serde(default)]
    version: Option<i32>,
}

async fn sign_agreement(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    me: CurrentEntrepreneur,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<SignBody>(&body) else {
        return bad_body();
    };
    if let Err(r) = seeded(&state).await {
        return r;
    }
    let latest = async {
        let mut conn = state.pool.acquire().await?;
        let Some(latest) = store::latest_agreement(&mut conn).await? else {
            return Ok(None);
        };
        let signed_at = store::signature_at(&mut conn, me.id, latest.version).await?;
        let cell: String = sqlx::query_scalar("SELECT cell FROM ss_entrepreneurs WHERE id = $1")
            .bind(me.id)
            .fetch_one(&mut *conn)
            .await?;
        Ok::<_, sqlx::Error>(Some((latest, signed_at, cell)))
    }
    .await;
    let (latest, signed_at, cell) = match latest {
        Ok(Some(found)) => found,
        Ok(None) => return unavailable(),
        Err(error) => return db_down(&error, "agreement read"),
    };
    // Signing twice is idempotent: nothing is checked, nothing changes.
    if let Some(at) = signed_at {
        return Json(
            json!({"signed": true, "version": latest.version, "signedAt": at, "already": true}),
        )
        .into_response();
    }
    if request.version.is_some_and(|v| v != latest.version) {
        return error_response(
            StatusCode::CONFLICT,
            "version_changed",
            "The agreement changed while you were reading it. Read it again.",
        );
    }
    let code = request.code.trim();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return wrong_code();
    }
    match team.check_code(&cell, code).await {
        Ok(Checked::Right) => {}
        Ok(Checked::Wrong) => return wrong_code(),
        Ok(Checked::Capped) => {
            let (state2, team2, cell2) = (state.clone(), team.clone(), cell.clone());
            super::auth::after_answer(&team, async move {
                note_capped(state2, team2, cell2, "wrong_tries").await
            })
            .await;
            return capped_refusal();
        }
        Err(()) => return unavailable(),
    }
    let now = state.clock.now();
    let lines_hash = hex::encode(Sha256::digest(latest.lines.to_string().as_bytes()));
    let evidence = json!({
        "method": "whatsapp_code",
        "checkId": Uuid::new_v4(),
        "verifiedAt": now,
        "linesSha256": lines_hash,
    });
    let saved: Result<Result<DateTime<Utc>, Response>, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        let inserted =
            store::insert_signature(&mut tx, me.id, latest.version, &evidence, now).await?;
        if inserted {
            let line = activity::record(
                &mut tx,
                Entry {
                    actor: Actor::Entrepreneur(me.id),
                    action: "agreement.signed",
                    target: Target::new("entrepreneur", me.id),
                    details: json!({"version": latest.version}),
                },
            )
            .await;
            if let Err(error) = line {
                return Ok(Err(activity_down(&error, "signature")));
            }
        }
        // Whoever signed first (this request or a parallel one) fixed the time.
        let at = store::signature_at(&mut tx, me.id, latest.version)
            .await?
            .unwrap_or(now);
        tx.commit().await?;
        Ok(Ok(at))
    }
    .await;
    match saved {
        Ok(Ok(at)) => {
            Json(json!({"signed": true, "version": latest.version, "signedAt": at})).into_response()
        }
        Ok(Err(response)) => response,
        Err(error) => db_down(&error, "signature"),
    }
}

// ---- training ------------------------------------------------------------------------------

async fn get_training(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    if let Err(r) = must_sign(&state, me.id).await {
        return r;
    }
    let found = async {
        let mut conn = state.pool.acquire().await?;
        let steps = store::steps(&mut conn).await?;
        let done = store::done_slugs(&mut conn, me.id).await?;
        Ok::<_, sqlx::Error>((steps, done))
    }
    .await;
    let (steps, done) = match found {
        Ok(found) => found,
        Err(error) => return db_down(&error, "training read"),
    };
    let done: HashSet<&str> = done.iter().map(String::as_str).collect();
    let next = steps
        .iter()
        .find(|s| !done.contains(s.slug.as_str()))
        .map(|s| s.slug.clone());
    Json(json!({
        "steps": steps.iter().map(|s| json!({
            "slug": s.slug,
            "pos": s.pos,
            "kind": s.kind,
            "minutes": s.minutes,
            "title": step_title(s),
            "subtitle": s.body.get("subtitle"),
            "done": done.contains(s.slug.as_str()),
        })).collect::<Vec<_>>(),
        "doneCount": done.len(),
        "total": steps.len(),
        "next": next,
    }))
    .into_response()
}

async fn get_step(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(slug): Path<String>,
) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    if let Err(r) = must_sign(&state, me.id).await {
        return r;
    }
    let found = async {
        let mut conn = state.pool.acquire().await?;
        let step = store::step(&mut conn, &slug).await?;
        let done = store::done_slugs(&mut conn, me.id).await?;
        Ok::<_, sqlx::Error>((step, done))
    }
    .await;
    match found {
        Ok((Some(step), done)) => Json(json!({
            "slug": step.slug,
            "pos": step.pos,
            "kind": step.kind,
            "minutes": step.minutes,
            // The quiz key is never part of a step.
            "body": public_body(&step.body),
            "done": done.contains(&step.slug),
        }))
        .into_response(),
        Ok((None, _)) => not_found(),
        Err(error) => db_down(&error, "step read"),
    }
}

async fn step_done(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(slug): Path<String>,
) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    if let Err(r) = must_sign(&state, me.id).await {
        return r;
    }
    let now = state.clock.now();
    let saved: Result<Result<usize, Response>, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        let Some(step) = store::step(&mut tx, &slug).await? else {
            return Ok(Err(not_found()));
        };
        if step.kind != "lesson" {
            // The quiz and the practice call are finished by passing them, never by a tap.
            return Ok(Err(error_response(
                StatusCode::CONFLICT,
                "not_a_lesson",
                "This step is finished by doing it.",
            )));
        }
        if store::mark_done(&mut tx, me.id, &slug, now).await? {
            let line = activity::record(
                &mut tx,
                Entry {
                    actor: Actor::Entrepreneur(me.id),
                    action: "training.step_done",
                    target: Target::new("entrepreneur", me.id),
                    details: json!({"step": slug}),
                },
            )
            .await;
            if let Err(error) = line {
                return Ok(Err(activity_down(&error, "step")));
            }
        }
        let count = store::done_slugs(&mut tx, me.id).await?.len();
        tx.commit().await?;
        Ok(Ok(count))
    }
    .await;
    match saved {
        Ok(Ok(count)) => Json(json!({"done": true, "doneCount": count})).into_response(),
        Ok(Err(response)) => response,
        Err(error) => db_down(&error, "step done"),
    }
}

// ---- the quiz ------------------------------------------------------------------------------

async fn quiz_step(state: &EntrepreneurState) -> Result<Vec<content::QuizQuestion>, Response> {
    let step = async {
        let mut conn = state.pool.acquire().await?;
        store::step(&mut conn, "quiz").await
    }
    .await;
    match step {
        Ok(Some(step)) => {
            let questions = quiz_questions(&step.body);
            if questions.is_empty() {
                tracing::error!("the quiz step has no readable questions");
                Err(unavailable())
            } else {
                Ok(questions)
            }
        }
        Ok(None) => Err(unavailable()),
        Err(error) => Err(db_down(&error, "quiz read")),
    }
}

async fn get_quiz(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    if let Err(r) = must_sign(&state, me.id).await {
        return r;
    }
    let questions = match quiz_step(&state).await {
        Ok(q) => q,
        Err(r) => return r,
    };
    let pass_mark = match int_setting(&state, "training.quiz_pass_mark").await {
        Ok(n) => n,
        Err(r) => return r,
    };
    // Questions go out without their key: the prompt and the options, nothing else.
    Json(json!({
        "total": questions.len(),
        "passMark": pass_mark,
        "questions": questions.iter().enumerate().map(|(index, q)| json!({
            "index": index,
            "prompt": q.prompt,
            "options": q.options,
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct QuizBody {
    answers: Vec<u64>,
}

async fn post_quiz(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(e) = me.require_status(&JOINING) {
        return e.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<QuizBody>(&body) else {
        return bad_body();
    };
    if let Err(r) = seeded(&state).await {
        return r;
    }
    if let Err(r) = must_sign(&state, me.id).await {
        return r;
    }
    let questions = match quiz_step(&state).await {
        Ok(q) => q,
        Err(r) => return r,
    };
    let bad_answers = || {
        error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_answers",
            "Answer every question.",
        )
    };
    if request.answers.len() != questions.len() {
        return bad_answers();
    }
    let mut given: Vec<u8> = Vec::with_capacity(questions.len());
    for (answer, question) in request.answers.iter().zip(&questions) {
        match u8::try_from(*answer) {
            Ok(a) if usize::from(a) < question.options.len() => given.push(a),
            _ => return bad_answers(),
        }
    }
    let key: Vec<u8> = questions.iter().map(|q| q.answer).collect();
    let pass_mark = match int_setting(&state, "training.quiz_pass_mark").await {
        Ok(n) => usize::try_from(n.max(1)).unwrap_or(usize::MAX),
        Err(r) => return r,
    };
    let Ok(result) = lifecycle::quiz(&given, &key, pass_mark) else {
        return bad_answers();
    };
    let now = state.clock.now();
    let saved: Result<Result<(), Response>, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        store::insert_quiz_attempt(
            &mut tx,
            me.id,
            i32::try_from(result.score).unwrap_or(i32::MAX),
            i32::try_from(result.total).unwrap_or(i32::MAX),
            &json!(given),
            result.passed,
            now,
        )
        .await?;
        if result.passed {
            store::mark_done(&mut tx, me.id, "quiz", now).await?;
        }
        let line = activity::record(
            &mut tx,
            Entry {
                actor: Actor::Entrepreneur(me.id),
                action: "quiz.result",
                target: Target::new("entrepreneur", me.id),
                details: json!({"score": result.score, "total": result.total, "passed": result.passed}),
            },
        )
        .await;
        if let Err(error) = line {
            return Ok(Err(activity_down(&error, "quiz")));
        }
        tx.commit().await?;
        Ok(Ok(()))
    }
    .await;
    match saved {
        Ok(Ok(())) => {}
        Ok(Err(response)) => return response,
        Err(error) => return db_down(&error, "quiz save"),
    }
    Json(json!({
        "score": result.score,
        "total": result.total,
        "passed": result.passed,
        "passMark": pass_mark,
        "wrong": result.wrong.iter().map(|index| {
            let q = &questions[*index];
            json!({
                "index": index,
                "topic": q.prompt,
                "answer": q.options[usize::from(q.answer)],
            })
        }).collect::<Vec<_>>(),
    }))
    .into_response()
}

// ---- the practice call ---------------------------------------------------------------------

/// What the person still has to do before the practice call: the step slugs, in order. The
/// agreement is `agreement`; a lesson or the quiz counts only when `training.must_pass.*` says so.
async fn missing_before_practice(
    state: &EntrepreneurState,
    me: Uuid,
) -> Result<Vec<&'static str>, Response> {
    let signed = async {
        let mut conn = state.pool.acquire().await?;
        let signed = signed_latest(&mut conn, me).await?;
        let done = store::done_slugs(&mut conn, me).await?;
        Ok::<_, sqlx::Error>((signed, done))
    }
    .await;
    let (signed, done) = signed.map_err(|e| db_down(&e, "prerequisites"))?;
    let mut missing = Vec::new();
    if signed.is_none_or(|(_, at)| at.is_none()) {
        missing.push("agreement");
    }
    for (slug, key) in [
        ("sell", "training.must_pass.sell"),
        ("earn", "training.must_pass.earn"),
        ("call", "training.must_pass.call"),
        ("quiz", "training.must_pass.quiz"),
    ] {
        if bool_setting(state, key).await? && !done.iter().any(|d| d == slug) {
            missing.push(slug);
        }
    }
    Ok(missing)
}

/// Whether the Support agent's home computer is online: it has sent a heartbeat within three
/// beats (`computers.heartbeat_seconds`), the way the Computers list says "online".
async fn support_mac_online(state: &EntrepreneurState) -> Result<bool, Response> {
    let seconds = int_setting_raw(state, "computers.heartbeat_seconds").await?;
    let online: Result<bool, sqlx::Error> = sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM ss_agents a \
             JOIN ss_computers c ON c.id = a.home_computer_id \
             WHERE a.slug = 'support' AND a.runs_on = 'mac' \
               AND c.last_heartbeat_at > $1 - ($2::bigint * 3) * interval '1 second')",
    )
    .bind(state.clock.now())
    .bind(seconds)
    .fetch_one(&state.pool)
    .await;
    online.map_err(|e| db_down(&e, "Mac check"))
}

async fn int_setting_raw(state: &EntrepreneurState, key: &'static str) -> Result<i64, Response> {
    int_setting(state, key).await
}

fn practice_view(row: &PracticeRow, scenario: &Value) -> Value {
    let turns: Vec<Value> = row
        .transcript
        .as_array()
        .map(|list| {
            list.iter()
                .map(|t| {
                    json!({
                        "role": t.get("role"),
                        "turnNo": t.get("turnNo"),
                        "text": t.get("text"),
                        "hint": t.get("hint"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let last = turns.last();
    let awaiting =
        last.is_some_and(|t| t.get("role").and_then(Value::as_str) == Some("entrepreneur"));
    let owner_line = turns
        .iter()
        .rev()
        .find(|t| t.get("role").and_then(Value::as_str) == Some("owner"));
    let checks: Map<String, Value> = PRACTICE_CHECKS
        .iter()
        .map(|(id, _)| {
            let done = row
                .checks
                .get(*id)
                .and_then(|c| c.get("done"))
                .and_then(Value::as_bool)
                == Some(true);
            ((*id).to_owned(), json!({"done": done}))
        })
        .collect();
    json!({
        "id": row.id,
        "state": row.state,
        "passed": row.passed,
        "scenario": scenario,
        "turns": turns,
        "awaiting": awaiting,
        "ownerLine": owner_line.and_then(|t| t.get("text")),
        "hint": owner_line.and_then(|t| t.get("hint")),
        "checks": checks,
        "startedAt": row.started_at,
        "endedAt": row.ended_at,
    })
}

/// The practice scenario from the practice step's body. A database failure is an error the
/// caller answers 503, never a silently empty scenario.
async fn scenario(state: &EntrepreneurState) -> Result<Value, Response> {
    let step = async {
        let mut conn = state.pool.acquire().await?;
        store::step(&mut conn, "practice").await
    }
    .await;
    match step {
        Ok(step) => Ok(step
            .and_then(|s| s.body.get("scenario").cloned())
            .unwrap_or_else(|| json!({}))),
        Err(error) => Err(db_down(&error, "practice scenario")),
    }
}

async fn start_practice(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
) -> Response {
    if let Err(e) = me.require_status(&PRACTISING) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    if let Err(r) = must_sign(&state, me.id).await {
        return r;
    }
    let missing = match missing_before_practice(&state, me.id).await {
        Ok(m) => m,
        Err(r) => return r,
    };
    if !missing.is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "not_yet",
                "message": "Finish the earlier steps first.",
                "missing": missing,
            })),
        )
            .into_response();
    }
    match support_mac_online(&state).await {
        Ok(true) => {}
        Ok(false) => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "agents_offline",
                "The practice call is not ready right now. Try again in a few minutes.",
            )
        }
        Err(r) => return r,
    }
    let now = state.clock.now();
    let row: Result<(PracticeRow, bool), sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        // One live call at a time: a second press resumes it. Locking the person's row makes two
        // presses at once agree on which one made it.
        sqlx::query("SELECT 1 FROM ss_entrepreneurs WHERE id = $1 FOR UPDATE")
            .bind(me.id)
            .execute(&mut *tx)
            .await?;
        let made = match store::live_practice(&mut tx, me.id).await? {
            Some(existing) => (existing, false),
            None => (store::insert_practice(&mut tx, me.id, now).await?, true),
        };
        tx.commit().await?;
        Ok(made)
    }
    .await;
    match row {
        Ok((row, created)) => {
            let scenario = match scenario(&state).await {
                Ok(scenario) => scenario,
                Err(response) => return response,
            };
            (
                if created {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                },
                Json(practice_view(&row, &scenario)),
            )
                .into_response()
        }
        Err(error) => db_down(&error, "practice start"),
    }
}

async fn get_practice(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = me.require_status(&PRACTISING) {
        return e.into_response();
    }
    let row = async {
        let mut conn = state.pool.acquire().await?;
        store::practice_of(&mut conn, id, me.id).await
    }
    .await;
    match row {
        Ok(Some(row)) => match scenario(&state).await {
            Ok(scenario) => Json(practice_view(&row, &scenario)).into_response(),
            Err(response) => response,
        },
        // Someone else's call is the same as no call.
        Ok(None) => not_found(),
        Err(error) => db_down(&error, "practice read"),
    }
}

#[derive(Deserialize)]
struct TurnBody {
    text: String,
}

async fn practice_turn(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(e) = me.require_status(&PRACTISING) {
        return e.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<TurnBody>(&body) else {
        return bad_body();
    };
    let text = request.text.trim().to_owned();
    if text.is_empty() {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "empty_text",
            "Say something first.",
        );
    }
    if text.chars().count() > MAX_TURN_CHARS {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "text_too_long",
            "That is too long for one turn. Keep it short.",
        );
    }
    let now = state.clock.now();
    let saved: Result<Result<u32, Response>, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        // The lock is taken on the call's row, then ownership is checked: someone else's call is
        // the same as no call.
        let Some(row) = store::practice_for_update(&mut tx, id).await? else {
            return Ok(Err(not_found()));
        };
        if row.entrepreneur_id != me.id {
            return Ok(Err(not_found()));
        }
        if row.state != "live" {
            return Ok(Err(error_response(
                StatusCode::CONFLICT,
                "call_ended",
                "This call has ended. Start a new one.",
            )));
        }
        let spoken = spoken_turns(&row.transcript);
        if spoken >= MAX_TURNS {
            return Ok(Err(error_response(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_turns",
                "That is enough for one call. End it and look at how you did.",
            )));
        }
        let turn_no = u32::try_from(spoken + 1).unwrap_or(u32::MAX);
        let mut turns = row.transcript.as_array().cloned().unwrap_or_default();
        turns.push(json!({"role": "entrepreneur", "turnNo": turn_no, "text": text, "at": now}));
        store::save_practice(
            &mut tx,
            id,
            &Value::Array(turns),
            &row.checks,
            row.passed,
            &row.state,
            row.ended_at,
        )
        .await?;
        let queued = state
            .ports
            .jobs
            .enqueue(
                &mut tx,
                JobRequest::PracticeTurn {
                    practice_id: id,
                    turn_no,
                },
            )
            .await;
        if let Err(error) = queued {
            tracing::error!(error = %error, "could not queue the practice turn");
            return Ok(Err(unavailable()));
        }
        tx.commit().await?;
        Ok(Ok(turn_no))
    }
    .await;
    match saved {
        Ok(Ok(turn_no)) => (
            StatusCode::ACCEPTED,
            Json(json!({"turnNo": turn_no, "awaiting": true})),
        )
            .into_response(),
        Ok(Err(response)) => response,
        Err(error) => db_down(&error, "practice turn"),
    }
}

async fn end_practice(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = me.require_status(&PRACTISING) {
        return e.into_response();
    }
    let now = state.clock.now();
    let done: Result<Option<PracticeRow>, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        let Some(mut row) = store::practice_for_update(&mut tx, id).await? else {
            return Ok(None);
        };
        if row.entrepreneur_id != me.id {
            return Ok(None);
        }
        if row.state == "live" {
            // A call with nothing said is abandoned, not done.
            let state_now = if spoken_turns(&row.transcript) == 0 {
                "abandoned"
            } else {
                "done"
            };
            store::save_practice(
                &mut tx,
                id,
                &row.transcript,
                &row.checks,
                row.passed,
                state_now,
                Some(now),
            )
            .await?;
            row.state = state_now.to_owned();
            row.ended_at = Some(now);
        }
        tx.commit().await?;
        Ok(Some(row))
    }
    .await;
    match done {
        Ok(Some(row)) => match scenario(&state).await {
            Ok(scenario) => Json(practice_view(&row, &scenario)).into_response(),
            Err(response) => response,
        },
        Ok(None) => not_found(),
        Err(error) => db_down(&error, "practice end"),
    }
}

/// What the Mac's agent answered for one turn (Task 40 hands this over).
#[derive(Debug, Clone)]
pub struct AgentTurn {
    /// The owner's reply (cut to 240 characters).
    pub line: String,
    /// A hint for the entrepreneur, when there is one.
    pub hint: Option<String>,
    /// The four checks as the agent saw them. None of them counts until [`check_holds`] says so.
    pub checks: Vec<ClaimedCheck>,
}

/// What recording an agent turn did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnRecorded {
    /// The turn is stored. `verified` checks hold in all; `passed_now` is true for the answer that
    /// passed the call.
    Stored {
        /// Verified checks after this turn.
        verified: usize,
        /// Whether this answer passed the call.
        passed_now: bool,
    },
    /// That turn already has its answer (a retried job): nothing changed.
    AlreadyAnswered,
    /// The call is not live any more, or the turn does not exist: nothing changed.
    Ignored,
}

/// Store the agent's answer to one turn and count the checks that hold. This is the only place a
/// practice call is passed. It is safe to call twice for the same turn.
pub async fn record_agent_turn(
    state: &EntrepreneurState,
    practice_id: Uuid,
    turn_no: u32,
    answer: AgentTurn,
) -> Result<TurnRecorded, sqlx::Error> {
    // The floor is one verified check: a corrupt zero in the settings table cannot pass a
    // call nobody evidenced (the def allows 1 to 4; the clamp keeps that true regardless).
    let needed = settings::get(&state.pool, "training.practice_pass_checks")
        .await
        .ok()
        .and_then(|v| v.as_i64())
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(3)
        .clamp(1, PRACTICE_CHECKS.len());
    let now = state.clock.now();
    let mut tx = state.pool.begin().await?;
    let Some(row) = store::practice_for_update(&mut tx, practice_id).await? else {
        return Ok(TurnRecorded::Ignored);
    };
    let turns = row.transcript.as_array().cloned().unwrap_or_default();
    let said_it = turns.iter().any(|t| {
        t.get("role").and_then(Value::as_str) == Some("entrepreneur")
            && t.get("turnNo").and_then(Value::as_u64) == Some(u64::from(turn_no))
    });
    if row.state != "live" || !said_it {
        return Ok(TurnRecorded::Ignored);
    }
    let answered = turns.iter().any(|t| {
        t.get("role").and_then(Value::as_str) == Some("owner")
            && t.get("turnNo").and_then(Value::as_u64) == Some(u64::from(turn_no))
    });
    if answered {
        return Ok(TurnRecorded::AlreadyAnswered);
    }
    let cut = |text: &str| -> String { text.trim().chars().take(MAX_OWNER_CHARS).collect() };
    let mut turns = turns;
    turns.push(json!({
        "role": "owner",
        "turnNo": turn_no,
        "text": cut(&answer.line),
        "hint": answer.hint.as_deref().map(cut).filter(|h| !h.is_empty()),
        "at": now,
    }));
    let transcript = Value::Array(turns);
    let checks = verified_checks(&transcript, &row.checks, &answer.checks, turn_no);
    let verified = ticked(&checks);
    let passed_now = !row.passed && verified >= needed;
    let passed = row.passed || passed_now;
    store::save_practice(
        &mut tx,
        practice_id,
        &transcript,
        &checks,
        passed,
        &row.state,
        row.ended_at,
    )
    .await?;
    if passed_now {
        store::mark_done(&mut tx, row.entrepreneur_id, "practice", now).await?;
        // Approved to trial: only a person who is still approved moves.
        let moved = store::start_trial(&mut tx, row.entrepreneur_id).await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::Entrepreneur(row.entrepreneur_id),
                action: "practice.passed",
                target: Target::new("entrepreneur", row.entrepreneur_id),
                details: json!({"practiceId": practice_id, "checks": verified, "startedTrial": moved}),
            },
        )
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    }
    tx.commit().await?;
    Ok(TurnRecorded::Stored {
        verified,
        passed_now,
    })
}

// ---- admin ---------------------------------------------------------------------------------

async fn admin_training(State(state): State<EntrepreneurState>, admin: CurrentAdmin) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    let pass_mark = match int_setting(&state, "training.quiz_pass_mark").await {
        Ok(n) => n,
        Err(r) => return r,
    };
    let built = async {
        let mut conn = state.pool.acquire().await?;
        let steps = store::steps(&mut conn).await?;
        let topics = store::topics(&mut conn).await?;
        let counts: HashMap<String, i64> =
            store::done_counts(&mut conn).await?.into_iter().collect();
        let quiz = store::quiz_totals(&mut conn).await?;
        let practice = store::practice_totals(&mut conn).await?;
        Ok::<_, sqlx::Error>((steps, topics, counts, quiz, practice))
    }
    .await;
    let (steps, topics, counts, quiz, practice) = match built {
        Ok(found) => found,
        Err(error) => return db_down(&error, "admin training"),
    };
    Json(json!({
        "steps": steps.iter().map(|s| {
            let mut step = json!({
                "id": s.slug,
                "title": step_title(s),
                "kind": s.kind,
                "done": counts.get(&s.slug).copied().unwrap_or(0),
            });
            match s.kind.as_str() {
                "lesson" => step["minutes"] = json!(s.minutes),
                "quiz" => {
                    step["questions"] = json!(quiz_questions(&s.body).len());
                    step["passAt"] = json!(pass_mark);
                }
                _ => {}
            }
            step
        }).collect::<Vec<_>>(),
        "topics": topics.iter().map(|t| json!({
            "id": t.id,
            "title": t.title,
            "opensFrom": t.opens_from,
        })).collect::<Vec<_>>(),
        "quiz": {"tries": quiz.0, "people": quiz.1, "passed": quiz.2},
        "practice": {"calls": practice.0, "people": practice.1, "passed": practice.2},
    }))
    .into_response()
}

async fn admin_agreements(State(state): State<EntrepreneurState>, admin: CurrentAdmin) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    if let Err(r) = seeded(&state).await {
        return r;
    }
    let built = async {
        let mut conn = state.pool.acquire().await?;
        let Some(latest) = store::latest_agreement(&mut conn).await? else {
            return Ok(None);
        };
        let (asked, signed) = store::agreement_counts(&mut conn, latest.version).await?;
        let versions = store::agreement_versions(&mut conn).await?;
        Ok::<_, sqlx::Error>(Some((latest, asked, signed, versions)))
    }
    .await;
    match built {
        Ok(Some((latest, asked, signed, versions))) => Json(json!({
            "current": {
                "version": latest.version,
                "changedAt": latest.created_at,
                "lines": latest.lines,
            },
            "asked": asked,
            "signed": signed,
            "versions": versions.iter().map(|(version, at, count)| json!({
                "version": version,
                "createdAt": at,
                "signed": count,
            })).collect::<Vec<_>>(),
        }))
        .into_response(),
        Ok(None) => unavailable(),
        Err(error) => db_down(&error, "admin agreements"),
    }
}

// ---- registration --------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/agreement", get(get_agreement))
        .route("/api/ss/team/agreement/code", post(agreement_code))
        .route("/api/ss/team/agreement/sign", post(sign_agreement))
        .route("/api/ss/team/training", get(get_training))
        .route("/api/ss/team/training/steps/{slug}", get(get_step))
        .route("/api/ss/team/training/steps/{slug}/done", post(step_done))
        .route("/api/ss/team/quiz", get(get_quiz).post(post_quiz))
        .route("/api/ss/team/practice", post(start_practice))
        .route("/api/ss/team/practice/{id}", get(get_practice))
        .route("/api/ss/team/practice/{id}/turn", post(practice_turn))
        .route("/api/ss/team/practice/{id}/end", post(end_practice))
        .route("/api/ss/entrepreneurs/training", get(admin_training))
        .route("/api/ss/entrepreneurs/agreements", get(admin_agreements))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// The scheduled jobs of this module (none: the seed sync is in `content.rs`).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(id: &str, quote: &str) -> ClaimedCheck {
        ClaimedCheck {
            id: id.to_owned(),
            done: true,
            quote: Some(quote.to_owned()),
        }
    }

    #[test]
    fn a_phrase_rule_matches_whole_words_not_substrings() {
        let spoken = ["I will blink and restart soon, from Signal Story about a website."];
        // Substrings of other words are not the word.
        assert!(!check_holds(&claim("sent_link", "blink"), &spoken));
        assert!(!check_holds(&claim("asked_next_step", "restart"), &spoken));
        assert!(!check_holds(&claim("said_why", "websites"), &spoken));
        assert!(!check_holds(&claim("said_who", "SignalStory"), &spoken));
        // The words themselves, any case, with punctuation around them.
        assert!(!check_holds(
            &claim("sent_link", "blink and restart soon"),
            &spoken
        ));
        assert!(check_holds(
            &claim("said_who", "from Signal Story"),
            &spoken
        ));
        assert!(check_holds(&claim("said_why", "a website."), &spoken));
        assert!(check_holds(
            &claim("said_who", "SIGNAL STORY"),
            &["hi from SIGNAL STORY here"]
        ));
        // The quote must still be word for word in a spoken line.
        assert!(!check_holds(&claim("sent_link", "the link"), &spoken));
        assert!(check_holds(
            &claim("sent_link", "the link"),
            &["I said the link"]
        ));
    }
}
