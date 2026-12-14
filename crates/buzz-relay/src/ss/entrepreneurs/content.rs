//! Seed content: the agreement, the five training steps (three lessons, the quiz and the practice
//! call) and the guide topics, and the guide routes.
//!
//! The words come from the boards and ship as seed files next to this module (`seed/*.en.json`),
//! changed by pull request. Nobody edits them in the app (the plan builds no editor). The database
//! holds the copy the portal reads: [`ensure_seeded`] stores the seed when a table lacks it and
//! replaces a step or topic when the seed file says something else, and it never changes an
//! agreement version (what a person signed stays exactly what they saw: a new text is a new
//! version, and a new version asks everyone to sign again).
//!
//! Routes (portal, `/api/ss/team`, any signed-in person who is not waiting on a decision):
//!
//! * `GET /guide`: the topics, in order, `[{ id, title, opensFrom }]`;
//! * `GET /guide/{id}`: one topic with its steps;
//! * `POST /guide/{id}/helpful { yes }`: "Was this clear?" Written as one activity line (the guide
//!   has no table of its own; a count of votes is a read of the log).
//!
//! The seed is read in three places: [`ensure_seeded`] before the portal reads anything (a probe of
//! three tiny tables, a write only when something differs), the `content_seed` job every ten
//! minutes (so a new deploy's text reaches the database without a request), and the tests.
//!
//! Cost shape: the probe is a count and a `min(version)` over 5 rows, one join of the seed's topic
//! ids against the topic table (a few dozen rows) and one `max(version)` on the agreement primary
//! key. A sync is at most 5 + 7 + 1 upserts. Nothing grows with people or calls.

use std::sync::LazyLock;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss_entrepreneurs::lifecycle::Status;
use buzz_db::ss_entrepreneurs::training::{self, StepSeed, TopicSeed};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::auth::CurrentEntrepreneur;
use super::jobs::Job;
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::auth_link::unavailable;
use crate::ss::session::error_response;

/// The activity actions this module writes.
pub const ACTIONS: [&str; 1] = ["guide.helpful"];

const AGREEMENT_SEED: &str = include_str!("seed/agreement.en.json");
const TRAINING_SEED: &str = include_str!("seed/training.en.json");
const GUIDE_SEED: &str = include_str!("seed/guide.en.json");

/// How often the seed is compared with the database.
const SYNC_EVERY: Duration = Duration::from_secs(600);
/// The largest body the guide routes read.
const MAX_BODY_BYTES: usize = 1024;

/// The agreement seed file.
#[derive(Debug, Clone, Deserialize)]
pub struct AgreementSeed {
    /// The version the text is.
    pub version: i32,
    /// The heading.
    pub title: String,
    /// The lines, each `{ id, text }`.
    pub lines: Vec<AgreementLine>,
}

/// One line of the agreement.
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
pub struct AgreementLine {
    /// A stable name.
    pub id: String,
    /// The words.
    pub text: String,
}

/// The training seed file.
#[derive(Debug, Clone, Deserialize)]
pub struct TrainingSeed {
    /// The version of the whole file; a step is replaced when this is higher than its stored one.
    pub version: i32,
    /// The five steps.
    pub steps: Vec<TrainingSeedStep>,
}

/// One step of the training seed.
#[derive(Debug, Clone, Deserialize)]
pub struct TrainingSeedStep {
    /// `sell`, `earn`, `call`, `quiz` or `practice`.
    pub slug: String,
    /// Portal order.
    pub pos: i32,
    /// `lesson`, `quiz` or `practice`.
    pub kind: String,
    /// Minutes a lesson takes.
    pub minutes: Option<i32>,
    /// The content.
    pub body: Value,
}

/// The guide seed file.
#[derive(Debug, Clone, Deserialize)]
pub struct GuideSeed {
    /// The topics.
    pub topics: Vec<GuideSeedTopic>,
}

/// One topic of the guide seed.
#[derive(Debug, Clone, Deserialize)]
pub struct GuideSeedTopic {
    /// A stable name; the topic's id is derived from it.
    pub slug: String,
    /// Order, from 1.
    pub pos: i32,
    /// The title.
    pub title: String,
    /// The screen it opens from.
    pub opens_from: Option<String>,
    /// Whether the words are a draft (not drawn on a board).
    #[serde(default)]
    pub draft: bool,
    /// The steps.
    pub steps: Vec<Value>,
}

/// The parsed seeds. A seed file that does not parse is a build mistake, caught by the tests.
struct Seeds {
    agreement: AgreementSeed,
    training: TrainingSeed,
    guide: GuideSeed,
}

static SEEDS: LazyLock<Seeds> = LazyLock::new(|| Seeds {
    agreement: serde_json::from_str(AGREEMENT_SEED).expect("seed/agreement.en.json parses"),
    training: serde_json::from_str(TRAINING_SEED).expect("seed/training.en.json parses"),
    guide: serde_json::from_str(GUIDE_SEED).expect("seed/guide.en.json parses"),
});

/// The agreement as shipped.
pub fn agreement_seed() -> &'static AgreementSeed {
    &SEEDS.agreement
}

/// The training steps as shipped.
pub fn training_seed() -> &'static TrainingSeed {
    &SEEDS.training
}

/// The guide topics as shipped.
pub fn guide_seed() -> &'static GuideSeed {
    &SEEDS.guide
}

/// The id of a guide topic: a fixed function of its slug, so a sync rewrites the same row.
pub fn topic_id(slug: &str) -> Uuid {
    let digest = Sha256::digest(format!("signalstory:guide:{slug}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    // Mark it as a name-based (version 5 shaped) uuid.
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

fn topic_body(topic: &GuideSeedTopic) -> Value {
    json!({ "steps": topic.steps, "draft": topic.draft })
}

/// Store the seed in the database where it is missing or older. Cheap when nothing differs (see
/// the module notes), safe to call from every request and from two relay machines at once.
pub async fn ensure_seeded(pool: &PgPool) -> Result<(), sqlx::Error> {
    let seeds = &*SEEDS;
    let topic_bodies: Vec<(Uuid, Value)> = seeds
        .guide
        .topics
        .iter()
        .map(|t| (topic_id(&t.slug), topic_body(t)))
        .collect();
    let topic_seeds = || -> Vec<TopicSeed<'_>> {
        seeds
            .guide
            .topics
            .iter()
            .zip(&topic_bodies)
            .map(|(t, (id, body))| TopicSeed {
                id: *id,
                pos: t.pos,
                title: &t.title,
                opens_from: t.opens_from.as_deref(),
                body,
            })
            .collect()
    };
    let step_seeds = || -> Vec<StepSeed<'_>> {
        seeds
            .training
            .steps
            .iter()
            .map(|s| StepSeed {
                slug: &s.slug,
                pos: s.pos,
                kind: &s.kind,
                minutes: s.minutes,
                body: &s.body,
                version: seeds.training.version,
            })
            .collect()
    };

    let mut conn = pool.acquire().await?;
    let topics = topic_seeds();
    let current = training::steps_current(&mut conn, seeds.training.version).await?
        && training::topics_current(&mut conn, &topics).await?
        && training::latest_agreement(&mut conn)
            .await?
            .is_some_and(|a| a.version >= seeds.agreement.version);
    drop(conn);
    if current {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('ss:entrepreneurs:content-seed', 0))",
    )
    .execute(&mut *tx)
    .await?;
    training::sync_steps(&mut tx, &step_seeds()).await?;
    training::sync_topics(&mut tx, &topics).await?;
    training::sync_agreement(
        &mut tx,
        seeds.agreement.version,
        &serde_json::to_value(&seeds.agreement.lines).unwrap_or(Value::Null),
    )
    .await?;
    tx.commit().await
}

/// One quiz question as stored: the prompt, the options and which one is right.
#[derive(Debug, Clone)]
pub struct QuizQuestion {
    /// The question.
    pub prompt: String,
    /// The options, in the order shown.
    pub options: Vec<String>,
    /// The index of the right option (never sent before an answer is marked).
    pub answer: u8,
    /// Whether the words are a draft.
    pub draft: bool,
}

/// The questions of the quiz step's stored body. A question that does not read is skipped, so the
/// quiz never offers one with no key.
pub fn quiz_questions(body: &Value) -> Vec<QuizQuestion> {
    body.get("questions")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|q| {
                    let options: Vec<String> = q
                        .get("options")?
                        .as_array()?
                        .iter()
                        .filter_map(|o| o.as_str().map(str::to_owned))
                        .collect();
                    let answer = u8::try_from(q.get("answer")?.as_u64()?).ok()?;
                    let prompt = q.get("prompt")?.as_str()?.to_owned();
                    (usize::from(answer) < options.len()).then(|| QuizQuestion {
                        prompt,
                        options,
                        answer,
                        draft: q.get("draft").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A step's body as the portal may see it: the quiz key (`answer`) and the draft flags are
/// never sent.
pub fn public_body(body: &Value) -> Value {
    match body {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| key.as_str() != "answer" && key.as_str() != "draft")
                .map(|(key, value)| (key.clone(), public_body(value)))
                .collect(),
        ),
        Value::Array(list) => Value::Array(list.iter().map(public_body).collect()),
        other => other.clone(),
    }
}

// ---- routes --------------------------------------------------------------------------------

/// Who may read the guide: everyone past the decision. A person still waiting to hear, on the
/// waiting list or turned down has no portal beyond their own page.
const GUIDE_STATUSES: [Status; 5] = [
    Status::Approved,
    Status::Trial,
    Status::Active,
    Status::OnBreak,
    Status::Paused,
];

fn db_down(error: &sqlx::Error, what: &str) -> Response {
    tracing::error!(error = %error, "team {what} failed");
    unavailable()
}

async fn list_topics(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    if let Err(e) = me.require_status(&GUIDE_STATUSES) {
        return e.into_response();
    }
    if let Err(error) = ensure_seeded(&state.pool).await {
        return db_down(&error, "guide seed");
    }
    let rows = async {
        let mut conn = state.pool.acquire().await?;
        training::topics(&mut conn).await
    }
    .await;
    match rows {
        Ok(rows) => Json(json!({
            "topics": rows
                .iter()
                .map(|t| json!({"id": t.id, "title": t.title, "opensFrom": t.opens_from}))
                .collect::<Vec<_>>(),
        }))
        .into_response(),
        Err(error) => db_down(&error, "guide list"),
    }
}

async fn one_topic(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = me.require_status(&GUIDE_STATUSES) {
        return e.into_response();
    }
    let row = async {
        let mut conn = state.pool.acquire().await?;
        training::topic(&mut conn, id).await
    }
    .await;
    match row {
        Ok(Some(t)) => Json(json!({
            "id": t.id,
            "title": t.title,
            "opensFrom": t.opens_from,
            "steps": t.body.get("steps").cloned().unwrap_or_else(|| json!([])),
        }))
        .into_response(),
        Ok(None) => error_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is nothing there.",
        ),
        Err(error) => db_down(&error, "guide topic"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Helpful {
    yes: bool,
}

async fn topic_helpful(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(e) = me.require_status(&GUIDE_STATUSES) {
        return e.into_response();
    }
    let Ok(Helpful { yes }) = serde_json::from_slice::<Helpful>(&body) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "That request was not understood.",
        );
    };
    let saved: Result<bool, sqlx::Error> = async {
        let mut tx = state.pool.begin().await?;
        if training::topic(&mut tx, id).await?.is_none() {
            return Ok(false);
        }
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::Entrepreneur(me.id),
                action: "guide.helpful",
                target: Target::new("guide_topic", id),
                details: json!({"yes": yes}),
            },
        )
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
        tx.commit().await?;
        Ok(true)
    }
    .await;
    match saved {
        Ok(true) => Json(json!({"saved": true})).into_response(),
        Ok(false) => error_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "There is nothing there.",
        ),
        Err(error) => db_down(&error, "guide vote"),
    }
}

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/guide", get(list_topics))
        .route("/api/ss/team/guide/{id}", get(one_topic))
        .route("/api/ss/team/guide/{id}/helpful", post(topic_helpful))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// The scheduled jobs of this module: keep the database copy of the seed current.
pub fn jobs() -> Vec<Job> {
    vec![Job::new("content_seed", SYNC_EVERY, |state| async move {
        ensure_seeded(&state.pool).await?;
        Ok(())
    })]
}
