//! Test mode and the test clock.
//!
//! ## Test mode
//! Agents do their work, but nothing leaves the building. Two switches exist, a global one
//! (`testmode.global`) and one per agent (`testmode.agent.<slug>`); either one turns an effect
//! into a simulation. [`effect`] is the one question every effect asks before it touches the
//! outside world: it reads the two switches and answers [`Decision::Run`] or
//! [`Decision::Simulate`], and on a simulation writes the `test.simulated` activity line.
//!
//! * `GET /api/ss/testmode` -> `{ global, agents: { scout, messenger, ... } }` (any signed-in
//!   admin: a banner shows it to everyone).
//! * `PUT /api/ss/testmode { global }` and `PUT /api/ss/testmode/agents/{slug} { on }` need
//!   `ChangeAgentInstructions` and write `testmode.changed { scope, from, to }` (and the generic
//!   `setting.changed`). The API has the per-agent switch; the screen draws the global one only.
//!
//! ## Test clock
//! The clock moves every calendar rule forward so canary can prove days and billing cycles in
//! hours. It exists only on dev and canary, and the type system enforces it: [`StoreClock`] can
//! only be built from a `TestClockAllowed`, which only the startup guard issues. On production
//! there is no `StoreClock`, `AppState.clock` is the system clock, and these routes are not
//! mounted (404).
//!
//! * `GET|PUT /api/ss/test/clock { offsetSeconds }` is the global offset, stored as
//!   `test.clock_offset_seconds`; a change writes `clock.changed { from, to }`.
//! * `GET|PUT /api/ss/test/clock/{business_id} { advanceSeconds | setTo, forceDecline }` moves one
//!   business only (stored in `ss_test_clock`) and writes `testclock.advanced { business_id,
//!   from, to, forceDecline }` where `from` and `to` are that business's own offsets in seconds.
//!   `setTo` is the date and time the business's clock should read now.
//! * Everything admins only.
//!
//! [`StoreClock`] keeps the offsets in memory so `now()` costs nothing; a route updates it the
//! moment its change commits, and the relay refreshes it from the database every few seconds so
//! another machine's change reaches this one.
//!
//! ## Cost shapes
//! `effect` is two primary key probes of `ss_settings` (plus one agent owner probe and one activity
//! line on a simulation). The routes touch a handful of rows by primary key. A refresh reads one
//! setting and the `ss_test_clock` rows (one per business under test, a few at a time, capped).

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use buzz_core::ss::clock::{Clock, TestClock, TestClockAllowed};
use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::p2_runtime::{
    testmode_agent_key, ALL_AGENTS, MAX_CLOCK_OFFSET_SECONDS, TESTMODE_GLOBAL_KEY,
    TEST_CLOCK_OFFSET_KEY,
};
use buzz_core::ss::roles::{Permission, Role};
use buzz_core::ss::testmode::{decide, Decision, Effect};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::activity::{self, Actor, Entry, Target};
use super::permission::{require, ApiError, CurrentAdmin};
use super::settings::{self, SettingError};

/// The activity lines this module writes. The activity log refuses a name it does not know.
pub const ACTIONS: [&str; 4] = [
    "clock.changed",
    "test.simulated",
    "testclock.advanced",
    "testmode.changed",
];

/// The most business offsets one refresh reads (a handful are ever under test).
const MAX_BUSINESS_OFFSETS: i64 = 10_000;

/// The longest `target` an effect records.
const MAX_TARGET_CHARS: usize = 200;

/// How often the relay refreshes the clock from the database.
pub const REFRESH_EVERY: std::time::Duration = std::time::Duration::from_secs(2);

// ---- the store-backed clock -------------------------------------------------------------------

struct Offsets {
    global: i64,
    business: HashMap<Uuid, i64>,
    clock: TestClock,
}

/// The test clock, fed from the database. Real time plus the global offset, and for one business
/// also that business's own offset (see [`TestClock`]). Build it only from a `TestClockAllowed`.
pub struct StoreClock {
    allowed: TestClockAllowed,
    state: RwLock<Offsets>,
}

impl StoreClock {
    /// A test clock with no offsets yet.
    pub fn new(allowed: TestClockAllowed) -> Self {
        Self {
            allowed,
            state: RwLock::new(Offsets {
                global: 0,
                business: HashMap::new(),
                clock: TestClock::new(allowed),
            }),
        }
    }

    fn rebuild(&self, offsets: &mut Offsets) {
        let mut clock = TestClock::new(self.allowed).with_global(offsets.global);
        for (business, seconds) in &offsets.business {
            clock = clock.with_business(*business, *seconds);
        }
        offsets.clock = clock;
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, Offsets> {
        self.state.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Offsets> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Set the offset in seconds applied to everyone.
    pub fn set_global(&self, seconds: i64) {
        let mut offsets = self.write();
        offsets.global = seconds;
        self.rebuild(&mut offsets);
    }

    /// Set one business's own offset in seconds.
    pub fn set_business(&self, business_id: Uuid, seconds: i64) {
        let mut offsets = self.write();
        offsets.business.insert(business_id, seconds);
        self.rebuild(&mut offsets);
    }

    /// The global offset in seconds.
    pub fn global_offset(&self) -> i64 {
        self.read().global
    }

    /// Replace every offset with what the database holds. Run at start and every
    /// [`REFRESH_EVERY`], so another machine's change arrives here too.
    pub async fn refresh(&self, pool: &PgPool) -> Result<(), sqlx::Error> {
        let global = match settings::get(pool, TEST_CLOCK_OFFSET_KEY).await {
            Ok(value) => value.as_i64().unwrap_or(0),
            Err(SettingError::Database(e)) => return Err(e),
            Err(other) => {
                tracing::error!(error = %other, "test clock offset could not be read");
                return Err(sqlx::Error::Protocol("test clock setting".into()));
            }
        };
        let rows: Vec<(Uuid, i64)> =
            sqlx::query_as("SELECT business_id, offset_seconds FROM ss_test_clock LIMIT $1")
                .bind(MAX_BUSINESS_OFFSETS)
                .fetch_all(pool)
                .await?;
        let mut offsets = self.write();
        offsets.global = global;
        offsets.business = rows.into_iter().collect();
        self.rebuild(&mut offsets);
        Ok(())
    }
}

impl Clock for StoreClock {
    fn now(&self) -> DateTime<Utc> {
        self.read().clock.now()
    }

    fn now_for(&self, business_id: Uuid) -> DateTime<Utc> {
        self.read().clock.now_for(business_id)
    }
}

// ---- the decision every effect asks ----------------------------------------------------------

/// Why an effect decision failed (the caller's effect must not run).
#[derive(Debug, thiserror::Error)]
pub enum EffectError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A switch could not be read.
    #[error("test mode setting error: {0}")]
    Setting(#[from] SettingError),
    /// The simulation line could not be written.
    #[error("activity error: {0}")]
    Activity(#[from] activity::ActivityError),
}

/// Should `agent` really do `effect` on `target`? Reads the global switch and the agent's own
/// switch (two primary key probes) and returns [`Decision::Run`] or [`Decision::Simulate`]. On a
/// simulation it writes `test.simulated { agent, effect, target }` in the caller's transaction, so
/// the line and the simulated work commit together.
///
/// `target` is a typed id of what the effect is about (a business, a message, a list), never a
/// phone number or any text an owner wrote; it is cut at 200 characters. Fail closed: when a
/// switch cannot be read, the error propagates and the effect must not run.
pub async fn effect(
    tx: &mut PgConnection,
    agent: AgentSlug,
    effect: Effect,
    target: &str,
) -> Result<Decision, EffectError> {
    let global = settings::get_conn(&mut *tx, TESTMODE_GLOBAL_KEY)
        .await?
        .as_bool()
        .unwrap_or(false);
    let agent_on = settings::get_conn(&mut *tx, testmode_agent_key(agent))
        .await?
        .as_bool()
        .unwrap_or(false);
    let decision = decide(global, agent_on, effect);
    if decision == Decision::Simulate {
        let owner: Uuid =
            sqlx::query_scalar("SELECT owner_admin_id FROM ss_agents WHERE slug = $1")
                .bind(agent.as_str())
                .fetch_one(&mut *tx)
                .await?;
        let target: String = target.chars().take(MAX_TARGET_CHARS).collect();
        activity::record(
            tx,
            Entry {
                actor: Actor::agent(agent.as_str(), owner),
                action: "test.simulated",
                target: Target::new("agent", agent.as_str()),
                details: json!({
                    "agent": agent.as_str(),
                    "effect": effect.as_str(),
                    "target": target,
                }),
            },
        )
        .await?;
    }
    Ok(decision)
}

// ---- HTTP -------------------------------------------------------------------------------------

/// What the routes share.
#[derive(Clone)]
pub struct TestModeState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// The test clock, when this deployment has one (dev and canary with `SS_TEST_CLOCK` on).
    pub clock: Option<Arc<StoreClock>>,
    /// Where this relay runs. The clock routes are mounted on dev and canary only, whatever the
    /// state holds: a second lock, independent of the clock being present.
    pub env: crate::config::SsEnv,
}

/// The test mode routes, and the test clock routes when the deployment has a test clock; behind the
/// sign-in layer.
pub fn routes(state: &Arc<crate::state::AppState>, auth: Arc<super::session::SsAuth>) -> Router {
    router(TestModeState {
        pool: state.db.ss_writer_pool().clone(),
        clock: state.test_clock.clone(),
        env: state.config.ss.env,
    })
    .layer(axum::middleware::from_fn_with_state(
        auth,
        super::session::sign_in_layer,
    ))
}

/// The routes without a sign-in layer (the tests put their own in front).
pub fn router(state: TestModeState) -> Router {
    let mut router = Router::new()
        .route("/api/ss/testmode", get(get_testmode).put(put_global))
        .route("/api/ss/testmode/agents/{slug}", put(put_agent));
    // No test clock, no clock routes: production answers 404, not 403. Two locks: the deployment
    // is dev or canary (the mount), and it holds a test clock (the handlers).
    if matches!(
        state.env,
        crate::config::SsEnv::Dev | crate::config::SsEnv::Canary
    ) && state.clock.is_some()
    {
        router = router
            .route(
                "/api/ss/test/clock",
                get(get_global_clock).put(put_global_clock),
            )
            .route(
                "/api/ss/test/clock/{business_id}",
                get(get_business_clock).put(put_business_clock),
            );
    }
    router
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(state)
}

fn setting_error(e: SettingError) -> ApiError {
    match e {
        SettingError::OutOfRange { .. } => ApiError {
            status: axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            code: "out_of_range",
            message: "That value is out of range.",
        },
        SettingError::TypeMismatch { .. } => ApiError {
            status: axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            code: "wrong_type",
            message: "That is not the kind of value this takes.",
        },
        SettingError::Database(e) => e.into(),
        SettingError::Activity(e) => e.into(),
        other => {
            tracing::error!(error = %other, "test mode setting failed");
            ApiError::internal()
        }
    }
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// The two switches' stored values, one statement.
async fn read_switches(
    conn: &mut PgConnection,
) -> Result<(bool, HashMap<&'static str, bool>), sqlx::Error> {
    let keys: Vec<&str> = std::iter::once(TESTMODE_GLOBAL_KEY)
        .chain(ALL_AGENTS.iter().map(|a| testmode_agent_key(*a)))
        .collect();
    let rows: Vec<(String, Value)> = sqlx::query_as(
        "SELECT DISTINCT ON (key) key, value FROM ss_settings \
         WHERE key = ANY($1) ORDER BY key, version DESC",
    )
    .bind(&keys)
    .fetch_all(&mut *conn)
    .await?;
    let on = |key: &str| {
        rows.iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_bool())
            .unwrap_or(false)
    };
    let agents = ALL_AGENTS
        .iter()
        .map(|a| (a.as_str(), on(testmode_agent_key(*a))))
        .collect();
    Ok((on(TESTMODE_GLOBAL_KEY), agents))
}

async fn get_testmode(
    State(st): State<TestModeState>,
    _me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    let mut conn = st.pool.acquire().await?;
    let (global, agents) = read_switches(&mut conn).await?;
    let mut by_agent = serde_json::Map::new();
    for agent in ALL_AGENTS {
        by_agent.insert(
            agent.as_str().to_owned(),
            json!(agents.get(agent.as_str()).copied().unwrap_or(false)),
        );
    }
    Ok(Json(json!({ "global": global, "agents": by_agent })))
}

/// Change one switch (a no-op when it already holds `to`) and write `testmode.changed`.
async fn set_switch(
    pool: &PgPool,
    me: &CurrentAdmin,
    key: &'static str,
    scope: &str,
    to: bool,
) -> Result<(), ApiError> {
    let mut tx = pool.begin().await?;
    let from = settings::get_conn(&mut tx, key)
        .await
        .map_err(setting_error)?
        .as_bool()
        .unwrap_or(false);
    if from != to {
        settings::set_conn(&mut tx, key, json!(to), Actor::admin(me.id))
            .await
            .map_err(setting_error)?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "testmode.changed",
                target: Target::new("testmode", scope),
                details: json!({ "scope": scope, "from": from, "to": to }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GlobalBody {
    global: bool,
}

async fn put_global(
    State(st): State<TestModeState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: GlobalBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request("bad_body", "Send { global: true } or { global: false }.")
    })?;
    set_switch(&st.pool, &me, TESTMODE_GLOBAL_KEY, "global", body.global).await?;
    Ok(Json(json!({ "global": body.global })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentBody {
    on: bool,
}

async fn put_agent(
    State(st): State<TestModeState>,
    me: CurrentAdmin,
    Path(slug): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let agent = AgentSlug::parse(&slug).ok_or_else(ApiError::not_found)?;
    let body: AgentBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send { on: true } or { on: false }."))?;
    set_switch(
        &st.pool,
        &me,
        testmode_agent_key(agent),
        agent.as_str(),
        body.on,
    )
    .await?;
    Ok(Json(json!({ "agent": agent.as_str(), "on": body.on })))
}

// -- the clock

/// Everything admins only: the clock changes what every calendar rule sees.
fn require_everything(me: &CurrentAdmin) -> Result<(), ApiError> {
    if me.role == Role::Everything {
        Ok(())
    } else {
        Err(ApiError::not_allowed())
    }
}

/// The clock this state was built with; the routes exist only when there is one.
fn clock_of(st: &TestModeState) -> Result<&Arc<StoreClock>, ApiError> {
    st.clock.as_ref().ok_or_else(ApiError::not_found)
}

async fn get_global_clock(
    State(st): State<TestModeState>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require_everything(&me)?;
    let clock = clock_of(&st)?;
    Ok(Json(json!({
        "offsetSeconds": clock.global_offset(),
        "now": rfc3339(clock.now()),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct GlobalClockBody {
    offset_seconds: i64,
}

async fn put_global_clock(
    State(st): State<TestModeState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require_everything(&me)?;
    let clock = clock_of(&st)?;
    let body: GlobalClockBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send { offsetSeconds }."))?;
    let mut tx = st.pool.begin().await?;
    let from = settings::get_conn(&mut tx, TEST_CLOCK_OFFSET_KEY)
        .await
        .map_err(setting_error)?
        .as_i64()
        .unwrap_or(0);
    if from != body.offset_seconds {
        settings::set_conn(
            &mut tx,
            TEST_CLOCK_OFFSET_KEY,
            json!(body.offset_seconds),
            Actor::admin(me.id),
        )
        .await
        .map_err(setting_error)?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "clock.changed",
                target: Target::new("clock", "global"),
                details: json!({ "from": from, "to": body.offset_seconds }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    clock.set_global(body.offset_seconds);
    Ok(Json(json!({
        "offsetSeconds": body.offset_seconds,
        "now": rfc3339(clock.now()),
    })))
}

#[derive(Debug, sqlx::FromRow)]
struct BusinessClockRow {
    offset_seconds: i64,
    force_decline: bool,
}

async fn get_business_clock(
    State(st): State<TestModeState>,
    me: CurrentAdmin,
    Path(business_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_everything(&me)?;
    let clock = clock_of(&st)?;
    let row: Option<BusinessClockRow> = sqlx::query_as(
        "SELECT offset_seconds, force_decline FROM ss_test_clock WHERE business_id = $1",
    )
    .bind(business_id)
    .fetch_optional(&st.pool)
    .await?;
    let (offset, force) = row.map_or((0, false), |r| (r.offset_seconds, r.force_decline));
    Ok(Json(json!({
        "businessId": business_id,
        "offsetSeconds": offset,
        "forceDecline": force,
        "now": rfc3339(clock.now_for(business_id)),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct BusinessClockBody {
    #[serde(default)]
    advance_seconds: Option<i64>,
    #[serde(default)]
    set_to: Option<String>,
    #[serde(default)]
    force_decline: Option<bool>,
}

fn out_of_range() -> ApiError {
    ApiError {
        status: axum::http::StatusCode::UNPROCESSABLE_ENTITY,
        code: "out_of_range",
        message: "That moves the clock further than ten years.",
    }
}

async fn put_business_clock(
    State(st): State<TestModeState>,
    me: CurrentAdmin,
    Path(business_id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require_everything(&me)?;
    let clock = clock_of(&st)?;
    let body: BusinessClockBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send advanceSeconds or setTo, and optionally forceDecline.",
        )
    })?;
    if body.advance_seconds.is_some() && body.set_to.is_some() {
        return Err(ApiError::bad_request(
            "bad_body",
            "Send advanceSeconds or setTo, not both.",
        ));
    }
    if body.advance_seconds.is_none() && body.set_to.is_none() && body.force_decline.is_none() {
        return Err(ApiError::bad_request(
            "bad_body",
            "Send advanceSeconds or setTo, and optionally forceDecline.",
        ));
    }
    let set_to = body
        .set_to
        .as_deref()
        .map(|text| {
            DateTime::parse_from_rfc3339(text)
                .map(|t| t.with_timezone(&Utc))
                .map_err(|_| ApiError::bad_request("invalid_field", "setTo is a date and time."))
        })
        .transpose()?;

    let mut tx = st.pool.begin().await?;
    sqlx::query("INSERT INTO ss_test_clock (business_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(business_id)
        .execute(&mut *tx)
        .await?;
    let old: BusinessClockRow = sqlx::query_as(
        "SELECT offset_seconds, force_decline FROM ss_test_clock WHERE business_id = $1 FOR UPDATE",
    )
    .bind(business_id)
    .fetch_one(&mut *tx)
    .await?;
    let new_offset = match (body.advance_seconds, set_to) {
        (Some(seconds), _) => old
            .offset_seconds
            .checked_add(seconds)
            .ok_or_else(out_of_range)?,
        // The business's clock should read `t` now: its own offset is what that needs on top of
        // the global one.
        (None, Some(t)) => (t - clock.now()).num_seconds(),
        (None, None) => old.offset_seconds,
    };
    if new_offset.abs() > MAX_CLOCK_OFFSET_SECONDS {
        return Err(out_of_range());
    }
    let force = body.force_decline.unwrap_or(old.force_decline);
    sqlx::query(
        "UPDATE ss_test_clock SET offset_seconds = $2, force_decline = $3, updated_at = now() \
         WHERE business_id = $1",
    )
    .bind(business_id)
    .bind(new_offset)
    .bind(force)
    .execute(&mut *tx)
    .await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "testclock.advanced",
            target: Target::new("business", business_id),
            details: json!({
                "business_id": business_id,
                "from": old.offset_seconds,
                "to": new_offset,
                "forceDecline": force,
            }),
        },
    )
    .await?;
    tx.commit().await?;
    clock.set_business(business_id, new_offset);
    Ok(Json(json!({
        "businessId": business_id,
        "offsetSeconds": new_offset,
        "forceDecline": force,
        "now": rfc3339(clock.now_for(business_id)),
    })))
}
