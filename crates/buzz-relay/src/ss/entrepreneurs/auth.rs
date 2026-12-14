//! Entrepreneur sign-in by WhatsApp code and portal sessions.
//!
//! Routes (all under `/api/ss/team`, served on the team host):
//!
//! * `POST /auth/code { cell }`: always `202` for a request that passes the limits, a known number
//!   or not. A person on file (and not left) gets a WhatsApp code; a stranger gets nothing.
//! * `POST /auth/verify { cell, code }`: `200 { status, nextStep }` and the `ss_team` cookie, or
//!   `401 wrong_code`.
//! * `POST /auth/signout`: ends every session of the person (all their devices), `204`.
//! * `GET /me`, `PATCH /me { language, notifyWhatsapp }`, `POST /tips/seen { tip }`.
//!
//! Other tasks' portal routes take a [`CurrentEntrepreneur`] argument. It reads the cookie, finds
//! the live session, refuses a mutation whose `Origin` is not the team host (`403 bad_origin`),
//! refuses a signed-out or left person (`401 not_signed_in`) and slides the session. A route that
//! is not open to every status then calls [`CurrentEntrepreneur::require_status`] (`403 not_yet`).
//!
//! ## The code
//!
//! Six digits, 10 minutes. Redis holds only a keyed hash of it (`ss:team:code:<hash of cell>`),
//! with a try counter beside it. [`CHECK_SCRIPT`] checks and spends it in one atomic step: a right
//! code is removed with `GETDEL` (of two checks at once exactly one wins), the fifth wrong try
//! removes the code, and a code that is gone answers like a wrong one. Every well-formed number,
//! on file or not, goes through the same Redis work ([`ISSUE_SCRIPT`]); only a person on file who
//! has not left is then sent the code, so the answer and its timing say nothing about who is on
//! file.
//!
//! Limits, all keyed by hashes so Redis never holds a number or an address:
//!
//! * per code: 5 wrong tries;
//! * 30 seconds between two codes for one number, 5 codes an hour per number and 5 an hour per
//!   address (the IPv4 address, or the /64 of an IPv6 one; only requests that get past the gap
//!   count), 30 checks a minute per address;
//! * Ruling R141, per number over a rolling 24 hours ([`TeamLimits`]): 10 codes issued and 15 wrong
//!   tries across all codes. Past either, the number gets no new code and no more tries are
//!   checked until the window passes. Ruling R158: that is answered honestly, `429
//!   team_sign_in_capped` ([`CAPPED_MESSAGE`]), by `/auth/code` and `/auth/verify` alike and for
//!   a number nobody holds exactly as for one on file, so it tells nothing about who is on file.
//!   An admin who may approve entrepreneurs unlocks a number with `POST
//!   /api/ss/entrepreneurs/people/{id}/unlock-sign-in` ([`UNLOCK_PERMISSION`]): it clears the
//!   number's windows, ends the number's open alert and writes one activity line;
//! * Ruling R159, alerts: [`ALERT_CAPPED`] is raised only for a number on file, after the answer
//!   (as delivery is), once per number per window (the target is `<keyed hash>:<day>`, never the
//!   number) and unknown numbers write no row at all. It is cleared when its window has passed
//!   ([`jobs`]) or on unlock. A global count of codes sent an hour raises one [`ALERT_SURGE`] an
//!   hour while the count is at or over 300 (a Redis flag per hour), cleared once that hour is
//!   over; sending goes on (blocking would lock everyone out during an attack).
//!
//! They count every well-formed request alike, known number or not, so a limit answer reveals
//! nothing. A code that could not be delivered is left as it is, like the decoy code of a number
//! nobody holds: it expires on its own after 10 minutes, its wrong tries count toward the 24 hour
//! cap, and the 30 second gap stays. So a failed send (a provider outage, a number that is not on
//! WhatsApp) changes nothing a caller can see, and is not a sign that a number is on file.
//!
//! ## The session
//!
//! A random 32 byte token in an `HttpOnly; Secure; SameSite=Lax` cookie. Only its SHA-256 is
//! stored (`ss_team_sessions.token_hash`). A session has an absolute lifetime of
//! [`ABSOLUTE_LIFETIME_DAYS`] from the moment it was made, whatever the activity, and an idle
//! window of [`SESSION_DAYS`] that slides: when it was last seen over an hour ago, the next request
//! moves `expires_at` on, never past the absolute end, and `GET /me` (the portal's first call)
//! sends the cookie again with the time that is left. A person keeps at most
//! [`MAX_LIVE_SESSIONS`] live sessions; the oldest are ended when an 11th is made.
//!
//! The code and the token are never logged, never put in an error and never stored in clear.
//! Time comes from the [`Clock`](buzz_core::ss::clock::Clock) in the state, so the test clock
//! moves session expiry. Redis time-to-lives and the 24 hour windows (Redis's own clock) run in
//! real time.
//!
//! ## Cost shapes
//!
//! Every statement is one indexed lookup of one person, one session or one agreement table end:
//!
//! * person by cell: `ss_entrepreneurs_cell_key` (unique), one row;
//! * session by token: `ss_team_sessions_token_hash_key` (unique), one row, joined to its person by
//!   primary key;
//! * make a session: one insert, one update by primary key, and the oldest-sessions sweep over the
//!   person's live sessions (partial index `ss_team_sessions_live_idx`, at most 11 rows);
//! * sign out: the person's live sessions by the same partial index;
//! * newest agreement and the person's newest signature: a backward scan of one primary key each.
//!
//! No query depends on the number of people, sessions or calls beyond the index depth.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::map_response;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss::roles::Permission;
use buzz_core::ss_entrepreneurs::lifecycle::{self, NextStep, Status};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::jobs::Job;
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::auth_link::{
    body_refused, ip_bucket, token_shape_ok, too_many, unavailable, ClientIp,
};
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::session::{error_response, keyed_hash, Delivery};

/// The cookie that carries the session token.
pub const COOKIE_NAME: &str = "ss_team";
/// How long an idle session lives, counted from the last time it slid.
pub const SESSION_DAYS: i64 = 30;
/// The longest a session lives from the moment it was made, whatever the activity.
pub const ABSOLUTE_LIFETIME_DAYS: i64 = 30;
/// A session slides when it was last seen more than this long ago (bounds writes to one an hour).
pub const SLIDE_AFTER: Duration = Duration::from_secs(3600);
/// Live sessions one person may hold; making another ends the oldest.
pub const MAX_LIVE_SESSIONS: i64 = 10;

/// Digits in a code.
pub const CODE_DIGITS: usize = 6;
/// How long a code works.
pub const CODE_TTL_SECS: u64 = 10 * 60;
/// Wrong tries that end a code (the fifth wrong one removes it).
pub const MAX_WRONG_TRIES: u64 = 5;
/// Seconds between two codes for one number.
pub const RESEND_GAP_SECS: u64 = 30;
/// Codes per number per hour.
pub const CODES_PER_NUMBER_HOUR: u64 = 5;
/// Codes per address per hour.
pub const CODES_PER_IP_HOUR: u64 = 5;
/// Code checks per address per minute.
const VERIFY_IP_PER_MINUTE: u64 = 30;
/// The largest body these routes read; every real body is a few dozen bytes.
const MAX_BODY_BYTES: usize = 16 * 1024;
/// Tips one person may have marked seen.
const MAX_TIPS: i32 = 100;

/// Ruling R141: the caps across codes. The four numbers live here and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeamLimits {
    /// Codes issued to one number in a rolling window; past it the number gets no new code.
    pub codes_per_number_window: u64,
    /// Wrong tries across all codes of one number in a rolling window; past it the number gets
    /// no new code and no more tries are checked.
    pub wrong_tries_per_number_window: u64,
    /// The rolling window of the two caps above, in seconds (24 hours).
    pub window_secs: u64,
    /// Codes sent in an hour, all numbers together, past which one surge alert is raised.
    pub sends_per_hour_surge: u64,
}

impl Default for TeamLimits {
    fn default() -> Self {
        Self {
            codes_per_number_window: 10,
            wrong_tries_per_number_window: 15,
            window_secs: 24 * 3600,
            sends_per_hour_surge: 300,
        }
    }
}

/// The alert raised once per window for a number on file that hit a cap of [`TeamLimits`].
pub const ALERT_CAPPED: &str = "team_sign_in_capped";
/// The alert raised once per hour while `sends_per_hour_surge` codes or more were sent in it.
pub const ALERT_SURGE: &str = "team_sign_in_send_surge";
/// The error code of the honest refusal of a capped number (Ruling R158).
pub const CAPPED_CODE: &str = "team_sign_in_capped";
/// What a capped number is told.
pub const CAPPED_MESSAGE: &str =
    "Too many tries on this number today. Ask your Signal Story team to unlock it, or try again tomorrow.";
/// The permission that unlocks a number (the one that manages entrepreneurs).
pub const UNLOCK_PERMISSION: Permission = Permission::ApproveEntrepreneurs;
/// The activity action the unlock writes.
pub const UNLOCK_ACTION: &str = "entrepreneur.sign_in_unlocked";

const LABEL_CELL: &[u8] = b"signalstory-team-cell-v1\0";
const LABEL_CODE: &[u8] = b"signalstory-team-code-v1\0";
const LABEL_IP: &[u8] = b"signalstory-team-ip-v1\0";

/// Check and spend a code in one atomic step. `KEYS[1]` the code, `KEYS[2]` its try counter,
/// `KEYS[3]` the number's wrong tries of the last window (a sorted set of times), `ARGV[1]` the
/// hash of what was typed, `ARGV[2]` the wrong tries a code allows, `ARGV[3]` the window in
/// seconds, `ARGV[4]` the wrong tries the window allows, `ARGV[5]` a nonce. Returns `1` for the
/// right code (removed with `GETDEL`), `0` for a wrong one, `-1` when there is no live code and
/// `-2` when the number is over its wrong tries of the window (nothing is checked then).
const CHECK_SCRIPT: &str = "\
local t = redis.call('TIME')
local now = t[1] * 1000000 + t[2]
redis.call('ZREMRANGEBYSCORE', KEYS[3], '-inf', now - tonumber(ARGV[3]) * 1000000)
if redis.call('ZCARD', KEYS[3]) >= tonumber(ARGV[4]) then return -2 end
local stored = redis.call('GET', KEYS[1])
if not stored then return -1 end
local tries = redis.call('INCR', KEYS[2])
if stored == ARGV[1] then
  redis.call('GETDEL', KEYS[1])
  redis.call('DEL', KEYS[2])
  return 1
end
redis.call('ZADD', KEYS[3], now, now .. ':' .. ARGV[5])
redis.call('PEXPIRE', KEYS[3], tonumber(ARGV[3]) * 1000)
if tries >= tonumber(ARGV[2]) then
  redis.call('DEL', KEYS[1], KEYS[2])
end
return 0
";

/// Make a code for a number, with the caps of the window. `KEYS[1]` the code, `KEYS[2]` its try
/// counter, `KEYS[3]` the codes issued in the window and `KEYS[4]` the wrong tries in the window
/// (both sorted sets of times), `ARGV[1]` the hash to keep, `ARGV[2]` its lifetime in seconds,
/// `ARGV[3]` the window in seconds, `ARGV[4]` the codes the window allows, `ARGV[5]` the wrong tries
/// it allows, `ARGV[6]` a nonce. Returns `0` when issued, `1` when over the codes of the window and
/// `2` when over the wrong tries of the window.
const ISSUE_SCRIPT: &str = "\
local t = redis.call('TIME')
local now = t[1] * 1000000 + t[2]
local cutoff = now - tonumber(ARGV[3]) * 1000000
redis.call('ZREMRANGEBYSCORE', KEYS[3], '-inf', cutoff)
redis.call('ZREMRANGEBYSCORE', KEYS[4], '-inf', cutoff)
if redis.call('ZCARD', KEYS[3]) >= tonumber(ARGV[4]) then return 1 end
if redis.call('ZCARD', KEYS[4]) >= tonumber(ARGV[5]) then return 2 end
redis.call('SET', KEYS[1], ARGV[1], 'EX', ARGV[2])
redis.call('SET', KEYS[2], 0, 'EX', ARGV[2])
redis.call('ZADD', KEYS[3], now, now .. ':' .. ARGV[6])
redis.call('PEXPIRE', KEYS[3], tonumber(ARGV[3]) * 1000)
return 0
";

/// Count one more in a fixed window: `INCR`, and start the window on the first one. Returns the
/// count and the seconds left in the window.
const COUNT_SCRIPT: &str = "\
local n = redis.call('INCR', KEYS[1])
local t = redis.call('TTL', KEYS[1])
if n == 1 or t < 0 then
  redis.call('EXPIRE', KEYS[1], ARGV[1])
  t = tonumber(ARGV[1])
end
return {n, t}
";

/// What the sign-in routes and the [`CurrentEntrepreneur`] extractor need beyond
/// [`EntrepreneurState`]: Redis, the key for hashes and the team host. The relay builds one at
/// startup and mounts the phase with [`team_router`]; it travels in the request's extensions.
#[derive(Clone)]
pub struct TeamAuth {
    redis: deadpool_redis::Pool,
    hash_key: [u8; 32],
    origins: Vec<String>,
    delivery: Delivery,
    limits: TeamLimits,
}

impl std::fmt::Debug for TeamAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The hash key stays out of every log.
        f.debug_struct("TeamAuth")
            .field("origins", &self.origins)
            .field("delivery", &self.delivery)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

/// What [`TeamAuth::issue_code`] did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Issued {
    /// A code was made and kept (as a keyed hash); this is the code, to be sent.
    Code {
        /// The code, to be sent.
        code: String,
    },
    /// The number already has its codes of the window: nothing was made.
    CappedCodes,
    /// The number already has its wrong tries of the window: nothing was made.
    CappedWrongTries,
}

/// What [`TeamAuth::check_code`] found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Checked {
    /// The right code, now spent.
    Right,
    /// A wrong code, or no live code.
    Wrong,
    /// The number is over its wrong tries of the window; nothing was checked.
    Capped,
}

impl TeamAuth {
    /// Sign-in over `redis`, hashing with `hash_key` (derived from the account key, see
    /// `session::derive_hash_key`), for the team site at `team_host` (a host, with its port when it
    /// has one, for example `team.signalstory.co.za`). Mutations must carry `Origin:
    /// https://<team_host>`; `allow_http` also accepts `http://<team_host>` for local development.
    /// Codes are sent after the response ([`Delivery::Background`]).
    pub fn new(
        redis: deadpool_redis::Pool,
        hash_key: [u8; 32],
        team_host: &str,
        allow_http: bool,
    ) -> Self {
        let host = team_host.trim().trim_end_matches('/').to_ascii_lowercase();
        let mut origins = vec![format!("https://{host}")];
        if allow_http {
            origins.push(format!("http://{host}"));
        }
        Self {
            redis,
            hash_key,
            origins,
            delivery: Delivery::Background,
            limits: TeamLimits::default(),
        }
    }

    /// Send codes before the response (tests read the notices port right after the request).
    #[must_use]
    pub fn with_delivery(mut self, delivery: Delivery) -> Self {
        self.delivery = delivery;
        self
    }

    /// Other caps than [`TeamLimits::default`] (tests lower the surge threshold).
    #[must_use]
    pub fn with_limits(mut self, limits: TeamLimits) -> Self {
        self.limits = limits;
        self
    }

    fn cell_hash(&self, cell: &str) -> [u8; 32] {
        keyed_hash(&self.hash_key, LABEL_CELL, &[cell.as_bytes()])
    }

    fn cell_key(&self, kind: &str, cell: &str) -> String {
        format!("ss:team:{kind}:{}", hex::encode(self.cell_hash(cell)))
    }

    fn code_key(&self, cell: &str) -> String {
        self.cell_key("code", cell)
    }

    fn tries_key(&self, cell: &str) -> String {
        self.cell_key("tries", cell)
    }

    fn gap_key(&self, cell: &str) -> String {
        self.cell_key("gap", cell)
    }

    fn cell_hour_key(&self, cell: &str) -> String {
        self.cell_key("hour", cell)
    }

    /// The codes issued to this number in the window (a sorted set of times).
    fn codes_window_key(&self, cell: &str) -> String {
        self.cell_key("daycodes", cell)
    }

    /// The wrong tries on this number in the window (a sorted set of times).
    fn wrong_window_key(&self, cell: &str) -> String {
        self.cell_key("daywrong", cell)
    }

    /// Set while the cap of this number is already logged and raised in this window.
    fn capped_note_key(&self, cell: &str) -> String {
        self.cell_key("capnote", cell)
    }

    /// The count of codes sent this hour, all numbers together.
    fn sends_key(&self) -> String {
        let hash = keyed_hash(&self.hash_key, LABEL_CELL, &[b"sends"]);
        format!("ss:team:sends:{}", hex::encode(hash))
    }

    /// Set while this hour's surge is already raised.
    fn surge_flag_key(&self, hour: &str) -> String {
        let hash = keyed_hash(&self.hash_key, LABEL_CELL, &[b"surge", hour.as_bytes()]);
        format!("ss:team:surge:{}", hex::encode(hash))
    }

    fn ip_hour_key(&self, ip: std::net::IpAddr) -> String {
        let hash = keyed_hash(&self.hash_key, LABEL_IP, &[ip_bucket(ip).as_slice()]);
        format!("ss:team:iphour:{}", hex::encode(hash))
    }

    fn ip_verify_key(&self, ip: std::net::IpAddr) -> String {
        let hash = keyed_hash(&self.hash_key, LABEL_IP, &[ip_bucket(ip).as_slice()]);
        format!("ss:team:ipverify:{}", hex::encode(hash))
    }

    /// The hash Redis keeps for `code` typed for `cell`. Bound to the number, so a code for one
    /// number is never a hash of another's.
    pub(crate) fn code_hash(&self, cell: &str, code: &str) -> String {
        hex::encode(keyed_hash(
            &self.hash_key,
            LABEL_CODE,
            &[cell.as_bytes(), code.as_bytes()],
        ))
    }

    /// The Redis key of the resend gap for `cell` (tests clear it to ask for another code).
    #[cfg(test)]
    pub(crate) fn gap_key_for(&self, cell: &str) -> String {
        self.gap_key(cell)
    }

    /// Every Redis key this module keeps for `cell` (tests read them to prove none holds the code
    /// or the number in clear).
    #[cfg(test)]
    pub(crate) fn keys_for(&self, cell: &str) -> Vec<String> {
        vec![
            self.code_key(cell),
            self.tries_key(cell),
            self.gap_key(cell),
            self.cell_hour_key(cell),
            self.codes_window_key(cell),
            self.wrong_window_key(cell),
            self.capped_note_key(cell),
        ]
    }

    /// The wrong tries window key, for tests that fill it.
    #[cfg(test)]
    pub(crate) fn wrong_window_key_for(&self, cell: &str) -> String {
        self.wrong_window_key(cell)
    }

    /// The keyed hash of `cell` as hex: what an alert names instead of the number.
    pub(crate) fn cell_tag(&self, cell: &str) -> String {
        hex::encode(self.cell_hash(cell))
    }

    /// The team site's own address (`https://<host>`), for the links the portal sends people to.
    pub(crate) fn site_origin(&self) -> &str {
        self.origins.first().map_or("", String::as_str)
    }

    /// Whether `headers` carry the team site's `Origin`.
    pub(crate) fn origin_ok(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|origin| self.origins.iter().any(|a| a.eq_ignore_ascii_case(origin)))
    }

    /// Make a code for `cell`, keep its hash for 10 minutes (with a fresh try counter) and return
    /// it, unless the number is over a cap of the window. A new code replaces the old one. The same
    /// Redis work is done for a number nobody holds, so timing says nothing about who is on file.
    pub(crate) async fn issue_code(&self, cell: &str) -> Result<Issued, ()> {
        let code = random_code();
        let hash = self.code_hash(cell, &code);
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let outcome: i64 = redis::cmd("EVAL")
            .arg(ISSUE_SCRIPT)
            .arg(4)
            .arg(self.code_key(cell))
            .arg(self.tries_key(cell))
            .arg(self.codes_window_key(cell))
            .arg(self.wrong_window_key(cell))
            .arg(&hash)
            .arg(CODE_TTL_SECS)
            .arg(self.limits.window_secs)
            .arg(self.limits.codes_per_number_window)
            .arg(self.limits.wrong_tries_per_number_window)
            .arg(nonce())
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok(match outcome {
            0 => Issued::Code { code },
            1 => Issued::CappedCodes,
            _ => Issued::CappedWrongTries,
        })
    }

    /// Count one more in the window at `key`: `(count, seconds left)`.
    async fn count(&self, key: &str, window_secs: u64) -> Result<(u64, u64), ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let (count, left): (u64, i64) = redis::cmd("EVAL")
            .arg(COUNT_SCRIPT)
            .arg(1)
            .arg(key)
            .arg(window_secs)
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok((count, u64::try_from(left).unwrap_or(window_secs).max(1)))
    }

    /// The count at `key` without adding to it, and the seconds left in its window (0 and the
    /// whole window when there is none).
    async fn peek(&self, key: &str, window_secs: u64) -> Result<(u64, u64), ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let (count, left): (Option<u64>, i64) = redis::pipe()
            .cmd("GET")
            .arg(key)
            .cmd("TTL")
            .arg(key)
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok((
            count.unwrap_or(0),
            u64::try_from(left).unwrap_or(window_secs).max(1),
        ))
    }

    /// Check `code` for `cell` and spend it when right.
    pub(crate) async fn check_code(&self, cell: &str, code: &str) -> Result<Checked, ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let outcome: i64 = redis::cmd("EVAL")
            .arg(CHECK_SCRIPT)
            .arg(3)
            .arg(self.code_key(cell))
            .arg(self.tries_key(cell))
            .arg(self.wrong_window_key(cell))
            .arg(self.code_hash(cell, code))
            .arg(MAX_WRONG_TRIES)
            .arg(self.limits.window_secs)
            .arg(self.limits.wrong_tries_per_number_window)
            .arg(nonce())
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok(match outcome {
            1 => Checked::Right,
            -2 => Checked::Capped,
            _ => Checked::Wrong,
        })
    }

    /// `SET key 1 NX EX secs`: true only for the call that set it.
    async fn set_once(&self, key: &str, secs: u64) -> Result<bool, ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let set: Option<String> = redis::cmd("SET")
            .arg(key)
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(secs)
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok(set.is_some())
    }

    /// Remove every key this module keeps for `cell`: windows, counts, gap, code and notes.
    async fn clear_number(&self, cell: &str) -> Result<(), ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let mut del = redis::cmd("DEL");
        del.arg(self.code_key(cell))
            .arg(self.tries_key(cell))
            .arg(self.gap_key(cell))
            .arg(self.cell_hour_key(cell))
            .arg(self.codes_window_key(cell))
            .arg(self.wrong_window_key(cell))
            .arg(self.capped_note_key(cell));
        del.query_async::<()>(&mut *conn).await.map_err(|_| ())
    }

    async fn forget(&self, key: &str) {
        if let Ok(mut conn) = self.redis.get().await {
            let _ = redis::cmd("DEL")
                .arg(key)
                .query_async::<()>(&mut *conn)
                .await;
        }
    }
}

/// A random value that makes two sorted set members of the same microsecond different.
fn nonce() -> String {
    format!("{:016x}", rand::random::<u64>())
}

/// Raise `kind` for `target` unless one is already open: the partial unique index
/// `ss_alerts_one_open` makes a second raise a no-op.
/// `created_at` is stamped from the injected clock (the clearing job reads the same clock).
async fn raise_alert(
    state: &EntrepreneurState,
    kind: &str,
    target: &str,
    detail: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_alerts (kind, target, detail, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING",
    )
    .bind(kind)
    .bind(target)
    .bind(detail)
    .bind(state.clock.now())
    .execute(&state.pool)
    .await
    .map(|_| ())
}

/// Run `work` after the answer has gone (a spawned task), or before it in tests
/// ([`Delivery::Inline`]), so the answer's timing is the same whatever the work.
pub(crate) async fn after_answer(
    team: &TeamAuth,
    work: impl std::future::Future<Output = ()> + Send + 'static,
) {
    match team.delivery {
        Delivery::Inline => work.await,
        Delivery::Background => {
            tokio::spawn(work);
        }
    }
}

/// The honest refusal of a capped number (Ruling R158): the same for every well-formed number.
pub(crate) fn capped_refusal() -> Response {
    error_response(StatusCode::TOO_MANY_REQUESTS, CAPPED_CODE, CAPPED_MESSAGE)
}

/// The id of the person on file for `cell`, if any (a person who left is still on file).
async fn person_on_file(pool: &PgPool, cell: &str) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM ss_entrepreneurs WHERE cell = $1")
        .bind(cell)
        .fetch_optional(pool)
        .await
}

/// A number hit a cap of the window. Only a number on file is noted (Ruling R159): the alert target
/// is `<keyed hash>:<day>`, so a number raises at most one a day, and a number nobody holds writes
/// nothing, in Redis or in the database. Logged once per window (by a short keyed tag, never the
/// number). If the alert cannot be written the once-per-window flag is dropped, so the next
/// refusal tries again. Runs after the answer ([`after_answer`]).
pub(crate) async fn note_capped(
    state: EntrepreneurState,
    team: Arc<TeamAuth>,
    cell: String,
    cap: &'static str,
) {
    match person_on_file(&state.pool, &cell).await {
        Ok(Some(_)) => {}
        Ok(None) => return,
        Err(error) => {
            tracing::error!(error = %error, "team sign-in: could not look up a capped number");
            return;
        }
    }
    let key = team.capped_note_key(&cell);
    match team.set_once(&key, team.limits.window_secs).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(()) => {
            tracing::warn!("team sign-in: could not note a capped number");
            return;
        }
    }
    let tag = team.cell_tag(&cell);
    tracing::warn!(
        who = %&tag[..12],
        cap,
        "team sign-in: a number hit its cap, no new code until the window passes"
    );
    // The Johannesburg day: South Africa has no daylight saving, so a fixed +2 hours is exact.
    let day = (state.clock.now() + chrono::Duration::hours(2)).format("%Y-%m-%d");
    if let Err(error) = raise_alert(
        &state,
        ALERT_CAPPED,
        &format!("{tag}:{day}"),
        json!({"cap": cap, "windowSeconds": team.limits.window_secs}),
    )
    .await
    {
        tracing::error!(error = %error, "team sign-in: could not raise the capped alert");
        team.forget(&key).await;
    }
}

/// One more code is being sent: count it, and while the hour's count is at or over the surge line
/// raise [`ALERT_SURGE`] once for the hour (a Redis flag per hour). If the alert cannot be written
/// the flag is dropped, so the next send tries again. Never blocks the send.
async fn count_send(state: &EntrepreneurState, team: &TeamAuth) {
    let Ok((count, _)) = team.count(&team.sends_key(), 3600).await else {
        tracing::warn!("team sign-in: could not count a send");
        return;
    };
    if count < team.limits.sends_per_hour_surge {
        return;
    }
    let hour = state.clock.now().format("%Y-%m-%dT%H").to_string();
    let flag = team.surge_flag_key(&hour);
    match team.set_once(&flag, 2 * 3600).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(()) => {
            tracing::warn!("team sign-in: could not note a surge");
            return;
        }
    }
    tracing::warn!(
        count,
        "team sign-in: codes sent in an hour reached the surge line"
    );
    if let Err(error) = raise_alert(
        state,
        ALERT_SURGE,
        &format!("hour:{hour}"),
        json!({"sentThisHour": count, "line": team.limits.sends_per_hour_surge}),
    )
    .await
    {
        tracing::error!(error = %error, "team sign-in: could not raise the surge alert");
        team.forget(&flag).await;
    }
}

/// A uniformly random six digit code (`000000` to `999999`, no modulo bias).
fn random_code() -> String {
    // The largest multiple of a million below 2^32: draws at or over it are dropped.
    const LIMIT: u32 = 4_294_000_000;
    let n = loop {
        let n = rand::random::<u32>();
        if n < LIMIT {
            break n % 1_000_000;
        }
    };
    format!("{n:0width$}", width = CODE_DIGITS)
}

/// Whether `code` has the shape of a code: six ASCII digits.
fn code_shape_ok(code: &str) -> bool {
    code.len() == CODE_DIGITS && code.bytes().all(|b| b.is_ascii_digit())
}

/// A cell number as the database holds it (`+` and 7 to 15 digits), from what a person typed:
/// `+27 73 555 0118`, `0027...`, `27...` (eleven digits) or a South African national number with
/// its leading zero (`073 555 0118`). Anything else is not a number we know.
pub(crate) fn normalize_cell(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() || text.chars().count() > 32 {
        return None;
    }
    let mut digits = String::new();
    let mut plus = false;
    for (index, c) in text.char_indices() {
        match c {
            '0'..='9' => digits.push(c),
            '+' if index == 0 => plus = true,
            ' ' | '-' | '(' | ')' => {}
            _ => return None,
        }
    }
    let e164 = if plus {
        digits
    } else if let Some(rest) = digits.strip_prefix("00") {
        rest.to_owned()
    } else if let Some(rest) = digits.strip_prefix('0') {
        format!("27{rest}")
    } else if digits.starts_with("27") && digits.len() == 11 {
        digits
    } else {
        return None;
    };
    let valid = (7..=15).contains(&e164.len()) && !e164.starts_with('0');
    valid.then(|| format!("+{e164}"))
}

// ---- errors ---------------------------------------------------------------------------------

/// Why a portal request was refused. Every variant is a complete answer.
#[derive(Debug)]
pub enum TeamError {
    /// No live session (no cookie, an unknown or ended session, or the person left): 401.
    NotSignedIn,
    /// A mutation without the team site's `Origin`: 403.
    BadOrigin,
    /// The person's status does not open this route yet: 403.
    NotYet(Status),
    /// Redis, the database or the sign-in wiring is not there: 503.
    Unavailable,
}

impl IntoResponse for TeamError {
    fn into_response(self) -> Response {
        match self {
            TeamError::NotSignedIn => error_response(
                StatusCode::UNAUTHORIZED,
                "not_signed_in",
                "Sign in to continue.",
            ),
            TeamError::BadOrigin => error_response(
                StatusCode::FORBIDDEN,
                "bad_origin",
                "That request did not come from the Signal Story team site.",
            ),
            TeamError::NotYet(status) => (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "not_yet",
                    "message": "This is not open to you yet.",
                    "status": status.as_str(),
                })),
            )
                .into_response(),
            TeamError::Unavailable => unavailable(),
        }
    }
}

// ---- the signed-in person -------------------------------------------------------------------

/// The signed-in entrepreneur of a portal request. Put it among a route's arguments: the route
/// then answers 401 without a live session and 403 `bad_origin` for a mutation from another site.
#[derive(Debug, Clone)]
pub struct CurrentEntrepreneur {
    /// Who is signed in.
    pub id: Uuid,
    /// Where they are in their life with us, as stored right now.
    pub status: Status,
    session_id: Uuid,
    refreshed: bool,
    ends_at: DateTime<Utc>,
}

impl CurrentEntrepreneur {
    /// `Ok` when the person's status is one of `allowed`, else `403 not_yet`. A route that is not
    /// open to every status calls this first, for example `require_status(&[Status::Trial,
    /// Status::Active])` on the call list.
    pub fn require_status(&self, allowed: &[Status]) -> Result<(), TeamError> {
        if allowed.contains(&self.status) {
            Ok(())
        } else {
            Err(TeamError::NotYet(self.status))
        }
    }

    /// The session this request signed in with.
    pub fn session_id(&self) -> Uuid {
        self.session_id
    }
}

impl FromRequestParts<EntrepreneurState> for CurrentEntrepreneur {
    type Rejection = TeamError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &EntrepreneurState,
    ) -> Result<Self, Self::Rejection> {
        if is_mutation(&parts.method) {
            let team = parts
                .extensions
                .get::<Arc<TeamAuth>>()
                .ok_or(TeamError::Unavailable)?;
            if !team.origin_ok(&parts.headers) {
                return Err(TeamError::BadOrigin);
            }
        }
        let session = find_session(state, &parts.headers).await?;
        let Some(session) = session else {
            return Err(TeamError::NotSignedIn);
        };
        // A person who left has no portal, whatever sessions they still hold.
        if session.status == Status::Left {
            return Err(TeamError::NotSignedIn);
        }
        let refreshed = slide(state, &session).await;
        Ok(Self {
            id: session.entrepreneur_id,
            status: session.status,
            session_id: session.id,
            refreshed,
            ends_at: session.absolute_end(),
        })
    }
}

/// Anything but a safe method.
fn is_mutation(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// The extractor of the shared [`TeamAuth`] (503 when the phase was mounted without one).
pub(crate) struct Team(pub(crate) Arc<TeamAuth>);

impl<S: Send + Sync> FromRequestParts<S> for Team {
    type Rejection = TeamError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        match parts.extensions.get::<Arc<TeamAuth>>() {
            Some(team) => Ok(Self(Arc::clone(team))),
            None => {
                tracing::error!("team portal route reached without a TeamAuth");
                Err(TeamError::Unavailable)
            }
        }
    }
}

struct FoundSession {
    id: Uuid,
    entrepreneur_id: Uuid,
    status: Status,
    last_seen_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
}

impl FoundSession {
    /// The end of the session's absolute lifetime, whatever the activity.
    fn absolute_end(&self) -> DateTime<Utc> {
        self.created_at + chrono::Duration::days(ABSOLUTE_LIFETIME_DAYS)
    }
}

/// The token in the request's `Cookie` header(s), when it has the shape of one.
fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE_NAME)
        .map(|(_, value)| value.to_owned())
        .filter(|value| token_shape_ok(value))
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// A session row: id, person, last seen, made at, and the person's status.
type SessionRow = (Uuid, Uuid, DateTime<Utc>, DateTime<Utc>, String);

/// The live session for the cookie in `headers`. `Ok(None)` for no cookie, an unknown token, an
/// ended session or an expired one.
async fn find_session(
    state: &EntrepreneurState,
    headers: &HeaderMap,
) -> Result<Option<FoundSession>, TeamError> {
    let Some(token) = cookie_token(headers) else {
        return Ok(None);
    };
    let now = state.clock.now();
    let row: Option<SessionRow> = sqlx::query_as(
        "SELECT s.id, s.entrepreneur_id, s.last_seen_at, s.created_at, e.status \
         FROM ss_team_sessions s \
         JOIN ss_entrepreneurs e ON e.id = s.entrepreneur_id \
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > $2 \
           AND s.created_at > $3",
    )
    .bind(token_hash(&token))
    .bind(now)
    .bind(now - chrono::Duration::days(ABSOLUTE_LIFETIME_DAYS))
    .fetch_optional(&state.pool)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "team session lookup failed");
        TeamError::Unavailable
    })?;
    Ok(
        row.and_then(|(id, entrepreneur_id, last_seen_at, created_at, status)| {
            Some(FoundSession {
                id,
                entrepreneur_id,
                status: Status::parse(&status)?,
                last_seen_at,
                created_at,
            })
        }),
    )
}

/// Move a session's expiry on when it was last seen over [`SLIDE_AFTER`] ago. Returns whether it
/// moved. A failed write is not an error for the request: the next request tries again, because
/// `last_seen_at` did not change.
async fn slide(state: &EntrepreneurState, session: &FoundSession) -> bool {
    let now = state.clock.now();
    let idle = now - session.last_seen_at;
    if idle <= chrono::Duration::from_std(SLIDE_AFTER).unwrap_or(chrono::Duration::hours(1)) {
        return false;
    }
    let moved = sqlx::query(
        "UPDATE ss_team_sessions SET last_seen_at = $2, expires_at = $3 \
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(session.id)
    .bind(now)
    .bind((now + chrono::Duration::days(SESSION_DAYS)).min(session.absolute_end()))
    .execute(&state.pool)
    .await;
    match moved {
        Ok(done) => done.rows_affected() == 1,
        Err(error) => {
            tracing::warn!(error = %error, "team session could not slide");
            false
        }
    }
}

// ---- cookies and answers --------------------------------------------------------------------

/// The session cookie, good for `max_age_secs` (the time the session has left).
fn session_cookie(token: &str, max_age_secs: i64) -> HeaderValue {
    let max_age = max_age_secs.max(0);
    cookie_value(&format!(
        "{COOKIE_NAME}={token}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age={max_age}"
    ))
}

fn clearing_cookie() -> HeaderValue {
    cookie_value(&format!(
        "{COOKIE_NAME}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0"
    ))
}

fn cookie_value(text: &str) -> HeaderValue {
    // The token is base64url and everything else is fixed text, so this is always a valid value.
    HeaderValue::from_str(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// Every answer of the team API says "do not store this": a signed-out person pressing back must
/// see the sign-in screen, not a cached page of private data.
async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(crate) fn wrong_code() -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        "wrong_code",
        "That code is not right. Ask for a new one.",
    )
}

fn limited(retry_after: u64) -> Response {
    too_many(
        "too_many_codes",
        "Too many codes for this number. Try again later.",
        retry_after,
    )
}

fn bad_request(code: &'static str, message: &'static str) -> Response {
    error_response(StatusCode::BAD_REQUEST, code, message)
}

// ---- POST /auth/code ------------------------------------------------------------------------

#[derive(Deserialize)]
struct CodeRequest {
    cell: String,
}

pub(crate) fn code_accepted() -> Response {
    (
        StatusCode::ACCEPTED,
        Json(json!({"status": "code_requested", "retryAfterSeconds": RESEND_GAP_SECS})),
    )
        .into_response()
}

async fn request_code(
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
    // A malformed number takes the same road as a good one (same limits, same lookup, same 202).
    let raw = serde_json::from_slice::<CodeRequest>(&body)
        .map(|r| r.cell)
        .unwrap_or_default();
    let normalized = normalize_cell(&raw);
    let cell = normalized
        .clone()
        .unwrap_or_else(|| raw.trim().chars().take(64).collect());
    if let Err(refusal) = code_limits(&team, ip, &cell).await {
        return refusal;
    }
    deliver_code(&state, &team, &cell, normalized.as_deref()).await
}

/// The limits every code request passes before anything is made or sent: the address limit (looked
/// at first, without counting), the 30 second gap, the codes an hour per number and the codes an
/// hour per address. `Err` holds the answer to send. Shared by `/auth/code`, the apply route and the
/// agreement code, so one number cannot be asked for more codes by changing the road it asks on.
pub(crate) async fn code_limits(
    team: &TeamAuth,
    ip: std::net::IpAddr,
    cell: &str,
) -> Result<(), Response> {
    // 1. Look at the address limit first (without counting), so a flood of different numbers
    //    cannot fill Redis with gap keys.
    match team.peek(&team.ip_hour_key(ip), 3600).await {
        Ok((count, left)) if count >= CODES_PER_IP_HOUR => return Err(limited(left)),
        Ok(_) => {}
        Err(()) => return Err(unavailable()),
    }
    // 2. One code per number per 30 seconds: SET NX on a short key. A refused request is not a
    //    code, so it does not count against the address.
    match team.set_once(&team.gap_key(cell), RESEND_GAP_SECS).await {
        Ok(true) => {}
        Ok(false) => {
            return Err(too_many(
                "too_soon",
                "A code was just sent. Try again in 30 seconds.",
                RESEND_GAP_SECS,
            ))
        }
        Err(()) => return Err(unavailable()),
    }
    // 3. Codes per number per hour.
    match team.count(&team.cell_hour_key(cell), 3600).await {
        Ok((count, _)) if count <= CODES_PER_NUMBER_HOUR => {}
        Ok((_, left)) => return Err(limited(left)),
        Err(()) => return Err(unavailable()),
    }
    // 4. Now it is a code: count it against the address.
    match team.count(&team.ip_hour_key(ip), 3600).await {
        Ok((count, _)) if count <= CODES_PER_IP_HOUR => {}
        Ok((_, left)) => return Err(limited(left)),
        Err(()) => return Err(unavailable()),
    }
    Ok(())
}

/// Make a code for `cell` and send it to the person on file for it (never to a number nobody
/// holds), after the limits ([`code_limits`]) have passed. `normalized` is `None` for a number that
/// is not well formed: it still takes the same Redis work and gets the same `202`. Every
/// well-formed number costs the same lookup and the same Redis work; only a person on file who has
/// not left is sent the code.
pub(crate) async fn deliver_code(
    state: &EntrepreneurState,
    team: &Arc<TeamAuth>,
    cell: &str,
    normalized: Option<&str>,
) -> Response {
    let probe = normalized.unwrap_or("+0");
    let person: Result<Option<(Uuid, String)>, sqlx::Error> = sqlx::query_as(
        "SELECT id, language FROM ss_entrepreneurs WHERE cell = $1 AND status <> 'left'",
    )
    .bind(probe)
    .fetch_optional(&state.pool)
    .await;
    let person = match person {
        Ok(person) => person.filter(|_| normalized.is_some()),
        Err(error) => {
            tracing::error!(error = %error, "team sign-in: person lookup failed");
            return unavailable();
        }
    };
    let cell = cell.to_owned();
    let code = match team.issue_code(&cell).await {
        Ok(Issued::Code { code }) => code,
        Ok(capped @ (Issued::CappedCodes | Issued::CappedWrongTries)) => {
            // The honest refusal, the same for a number nobody holds. The note (and the alert,
            // for a number on file only) is made after the answer.
            let cap = if capped == Issued::CappedCodes {
                "codes"
            } else {
                "wrong_tries"
            };
            let (state, team, cell) = (state.clone(), Arc::clone(team), cell.clone());
            let note = {
                let team = Arc::clone(&team);
                async move { note_capped(state, team, cell, cap).await }
            };
            after_answer(&team, note).await;
            return capped_refusal();
        }
        Err(()) => return unavailable(),
    };
    let Some((_, language)) = person else {
        // A number nobody holds got the same Redis work and nothing is sent.
        tracing::info!("team sign-in: number is not on file, nothing sent");
        return code_accepted();
    };
    let notices = Arc::clone(&state.ports.notices);
    let delivery = {
        let team = Arc::clone(team);
        let state = state.clone();
        let cell = cell.clone();
        async move {
            count_send(&state, &team).await;
            if let Err(error) = notices.send_code(&cell, &code, &language).await {
                // The code is a secret; whatever the adapter put in its error, it is not logged.
                let text = error.to_string().replace(&code, "******");
                tracing::warn!(error = %text, "team sign-in: the code was not delivered");
                // Nothing else happens: the code stays, as the decoy code of a number nobody
                // holds does, so a failed send tells a caller nothing.
            }
        }
    };
    after_answer(team, delivery).await;
    code_accepted()
}

// ---- POST /auth/verify ----------------------------------------------------------------------

#[derive(Deserialize)]
struct VerifyRequest {
    cell: String,
    code: String,
}

pub(super) async fn verify_code(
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
    let Ok(request) = serde_json::from_slice::<VerifyRequest>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    match team.count(&team.ip_verify_key(ip), 60).await {
        Ok((count, _)) if count <= VERIFY_IP_PER_MINUTE => {}
        Ok((_, left)) => {
            return too_many("slow_down", "Too many requests. Try again shortly.", left)
        }
        Err(()) => return unavailable(),
    }
    // A number or a code of the wrong shape cannot be right; it is refused like a wrong code.
    let Some(cell) = normalize_cell(&request.cell) else {
        return wrong_code();
    };
    let code = request.code.trim();
    if !code_shape_ok(code) {
        return wrong_code();
    }
    // The check runs for every well-formed number, known or not: a stranger's number holds a
    // code that was never sent, so it answers the way a person's does.
    match team.check_code(&cell, code).await {
        Ok(Checked::Right) => {}
        Ok(Checked::Wrong) => return wrong_code(),
        Ok(Checked::Capped) => {
            let (state, team2, cell) = (state.clone(), Arc::clone(&team), cell.clone());
            after_answer(&team, async move {
                note_capped(state, team2, cell, "wrong_tries").await
            })
            .await;
            return capped_refusal();
        }
        Err(()) => return unavailable(),
    }
    match sign_in(&state, &cell).await {
        Ok(Some(done)) => {
            let mut response = Json(json!({
                "status": done.status.as_str(),
                "nextStep": done.next_step,
            }))
            .into_response();
            response.headers_mut().insert(
                header::SET_COOKIE,
                session_cookie(&done.token, ABSOLUTE_LIFETIME_DAYS * 24 * 3600),
            );
            response
        }
        // Spent a code for a number that has since left: nothing to sign in to.
        Ok(None) => wrong_code(),
        Err(error) => {
            tracing::error!(error = %error, "team sign-in: could not make the session");
            unavailable()
        }
    }
}

struct SignedIn {
    token: String,
    status: Status,
    next_step: Option<&'static str>,
}

/// Make a session for the person holding `cell`. `Ok(None)` when nobody on file holds it any
/// more (or they left).
async fn sign_in(state: &EntrepreneurState, cell: &str) -> Result<Option<SignedIn>, sqlx::Error> {
    let person: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, status FROM ss_entrepreneurs WHERE cell = $1")
            .bind(cell)
            .fetch_optional(&state.pool)
            .await?;
    let Some((id, status)) = person else {
        return Ok(None);
    };
    let Some(status) = Status::parse(&status).filter(|s| *s != Status::Left) else {
        return Ok(None);
    };
    let now = state.clock.now();
    let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO ss_team_sessions \
             (entrepreneur_id, token_hash, last_seen_at, expires_at, created_at) \
         VALUES ($1, $2, $3, $4, $3)",
    )
    .bind(id)
    .bind(token_hash(&token))
    .bind(now)
    .bind(
        (now + chrono::Duration::days(SESSION_DAYS))
            .min(now + chrono::Duration::days(ABSOLUTE_LIFETIME_DAYS)),
    )
    .execute(&mut *tx)
    .await?;
    // The code proves they hold the number.
    sqlx::query(
        "UPDATE ss_entrepreneurs SET cell_confirmed_at = $2 \
         WHERE id = $1 AND cell_confirmed_at IS NULL",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    // Bound what one person can hold: end the oldest live sessions past the limit.
    sqlx::query(
        "UPDATE ss_team_sessions SET revoked_at = $2 \
         WHERE entrepreneur_id = $1 AND revoked_at IS NULL AND id NOT IN ( \
             SELECT id FROM ss_team_sessions \
             WHERE entrepreneur_id = $1 AND revoked_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT $3)",
    )
    .bind(id)
    .bind(now)
    .bind(MAX_LIVE_SESSIONS)
    .execute(&mut *tx)
    .await?;
    // Asked before the commit: a session that is committed always has its answer to return.
    let needs_signature = needs_signature(&mut tx, id, status).await?;
    tx.commit().await?;
    Ok(Some(SignedIn {
        token,
        status,
        next_step: lifecycle::next_step(status, needs_signature).map(NextStep::as_str),
    }))
}

/// Whether the newest agreement version is one this person has not signed (or they signed none).
async fn signature_missing(conn: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    let (latest, signed): (Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT (SELECT max(version) FROM ss_agreement_versions), \
                (SELECT max(version) FROM ss_agreement_signatures WHERE entrepreneur_id = $1)",
    )
    .bind(id)
    .fetch_one(conn)
    .await?;
    Ok(latest.is_some_and(|latest| signed.is_none_or(|signed| signed < latest)))
}

/// [`signature_missing`], skipped for people who are not asked to sign (applied, waiting, declined
/// and left), so their requests cost no extra statement.
async fn needs_signature(
    conn: &mut PgConnection,
    id: Uuid,
    status: Status,
) -> Result<bool, sqlx::Error> {
    if matches!(
        status,
        Status::Applied | Status::Waiting | Status::Declined | Status::Left
    ) {
        return Ok(false);
    }
    signature_missing(conn, id).await
}

// ---- POST /auth/signout ---------------------------------------------------------------------

async fn sign_out(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    headers: HeaderMap,
) -> Response {
    if !team.origin_ok(&headers) {
        return TeamError::BadOrigin.into_response();
    }
    let session = match find_session(&state, &headers).await {
        Ok(session) => session,
        Err(error) => return error.into_response(),
    };
    if let Some(session) = session {
        // Everywhere: every live session of this person, on every device.
        let ended = sqlx::query(
            "UPDATE ss_team_sessions SET revoked_at = $2 \
             WHERE entrepreneur_id = $1 AND revoked_at IS NULL",
        )
        .bind(session.entrepreneur_id)
        .bind(state.clock.now())
        .execute(&state.pool)
        .await;
        if let Err(error) = ended {
            // Propagate: the person must know they are still signed in.
            tracing::error!(error = %error, "team sign-out failed");
            return unavailable();
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, clearing_cookie());
    response
}

// ---- GET and PATCH /me, POST /tips/seen -----------------------------------------------------

/// The signed-in person as the portal's session shows them.
async fn me_view(
    state: &EntrepreneurState,
    me: &CurrentEntrepreneur,
) -> Result<Value, sqlx::Error> {
    let (name, language, notify_whatsapp, tips_seen): (String, String, bool, Vec<String>) =
        sqlx::query_as(
            "SELECT name, language, notify_whatsapp, tips_seen FROM ss_entrepreneurs WHERE id = $1",
        )
        .bind(me.id)
        .fetch_one(&state.pool)
        .await?;
    let mut conn = state.pool.acquire().await?;
    let needs = needs_signature(&mut conn, me.id, me.status).await?;
    Ok(json!({
        "id": me.id,
        "name": name,
        "status": me.status.as_str(),
        "nextStep": lifecycle::next_step(me.status, needs).map(NextStep::as_str),
        "needsSignature": needs,
        "language": language,
        "notifyWhatsapp": notify_whatsapp,
        "tipsSeen": tips_seen,
    }))
}

fn me_response(view: Result<Value, sqlx::Error>) -> Response {
    match view {
        Ok(view) => Json(view).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "team /me failed");
            unavailable()
        }
    }
}

async fn get_me(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    headers: HeaderMap,
) -> Response {
    let mut response = me_response(me_view(&state, &me).await);
    // The session slid: send the cookie again, for the time the session has left, so the
    // browser's copy slides with it (never past the session's absolute end).
    if me.refreshed && response.status() == StatusCode::OK {
        if let Some(token) = cookie_token(&headers) {
            let left = (me.ends_at - state.clock.now()).num_seconds();
            response
                .headers_mut()
                .insert(header::SET_COOKIE, session_cookie(&token, left));
        }
    }
    response
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MeUpdate {
    language: Option<String>,
    notify_whatsapp: Option<bool>,
}

async fn patch_me(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(update) = serde_json::from_slice::<MeUpdate>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    if update.language.is_none() && update.notify_whatsapp.is_none() {
        return bad_request("nothing_to_change", "Send a language or notifyWhatsapp.");
    }
    if update
        .language
        .as_deref()
        .is_some_and(|l| !matches!(l, "en" | "fr"))
    {
        return bad_request("bad_language", "Use en or fr.");
    }
    let saved = sqlx::query(
        "UPDATE ss_entrepreneurs SET language = COALESCE($2, language), \
         notify_whatsapp = COALESCE($3, notify_whatsapp) WHERE id = $1",
    )
    .bind(me.id)
    .bind(update.language)
    .bind(update.notify_whatsapp)
    .execute(&state.pool)
    .await;
    if let Err(error) = saved {
        tracing::error!(error = %error, "team /me update failed");
        return unavailable();
    }
    me_response(me_view(&state, &me).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TipSeen {
    tip: String,
}

/// A tip id: 1 to 64 of letters, digits and `. _ : -`.
fn tip_ok(tip: &str) -> bool {
    (1..=64).contains(&tip.len())
        && tip
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

async fn tip_seen(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<TipSeen>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    if !tip_ok(&request.tip) {
        return bad_request("bad_tip", "That tip is not known.");
    }
    // Marking a tip twice changes nothing; past the cap nothing more is kept.
    let seen = sqlx::query(
        "UPDATE ss_entrepreneurs SET tips_seen = array_append(tips_seen, $2) \
         WHERE id = $1 AND NOT ($2 = ANY(tips_seen)) AND cardinality(tips_seen) < $3",
    )
    .bind(me.id)
    .bind(&request.tip)
    .bind(MAX_TIPS)
    .execute(&state.pool)
    .await;
    if let Err(error) = seen {
        tracing::error!(error = %error, "team tip update failed");
        return unavailable();
    }
    let tips: Result<Vec<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT tips_seen FROM ss_entrepreneurs WHERE id = $1")
            .bind(me.id)
            .fetch_one(&state.pool)
            .await;
    match tips {
        Ok(tips) => Json(json!({"tipsSeen": tips})).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "team tip read failed");
            unavailable()
        }
    }
}

// ---- registration ---------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/auth/code", post(request_code))
        .route("/api/ss/team/auth/verify", post(verify_code))
        .route("/api/ss/team/auth/signout", post(sign_out))
        .route("/api/ss/team/me", get(get_me).patch(patch_me))
        .route("/api/ss/team/tips/seen", post(tip_seen))
        .route(
            "/api/ss/entrepreneurs/people/{id}/unlock-sign-in",
            post(unlock_sign_in),
        )
        // Anyone on the internet can post here: the cap is checked while the body is read.
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// Put `team` in every request of `router` and `Cache-Control: no-store` on every answer. The one
/// place that does both: [`team_router`] and the tests use it.
pub(crate) fn with_team(
    router: Router<EntrepreneurState>,
    team: Arc<TeamAuth>,
) -> Router<EntrepreneurState> {
    router.layer(Extension(team)).layer(map_response(no_store))
}

/// Mount the whole phase for the team site: every route of the phase, with `team` in each
/// request (the sign-in routes and [`CurrentEntrepreneur`] read it), the voice store over the
/// relay's own media storage in each request (the voice routes read it; without it they answer
/// 503, so a production mount cannot forget it) and `Cache-Control: no-store` on every answer.
/// The relay builds this once with its `media_storage`; tests build it over a stub store.
pub fn team_router(
    state: EntrepreneurState,
    team: Arc<TeamAuth>,
    media: Arc<buzz_media::MediaStorage>,
) -> Router {
    with_team(super::routes(), team)
        .layer(Extension(super::apply::VoiceStoreHandle(Arc::new(
            super::apply::MediaVoiceStore(media),
        ))))
        .with_state(state)
}

/// How often the alert clearing runs.
const CLEAR_EVERY: Duration = Duration::from_secs(600);

/// Clear this module's alerts that are over (Ruling R159): a capped alert once its window
/// ([`TeamLimits::window_secs`]) has passed since it was raised, a surge alert once the hour it
/// was raised in is over (the next hour's own surge, if there is one, is a new alert). Reads the
/// open alerts by the partial index `ss_alerts_one_open`; cleared history is never read. Returns
/// how many were cleared.
pub async fn clear_ended_alerts(state: &EntrepreneurState) -> Result<u64, sqlx::Error> {
    let now = state.clock.now();
    // The window each capped alert was raised with is in its detail (`windowSeconds`, the
    // configured one); an alert without it gets the default.
    let window = TeamLimits::default().window_secs as f64;
    let cleared = sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $1 \
         WHERE cleared_at IS NULL AND ( \
               (kind = $2 AND created_at <= $1 - \
                    coalesce((detail->>'windowSeconds')::float8, $4::float8) * interval '1 second') \
            OR (kind = $3 AND created_at < date_trunc('hour', $1)))",
    )
    .bind(now)
    .bind(ALERT_CAPPED)
    .bind(ALERT_SURGE)
    .bind(window)
    .execute(&state.pool)
    .await?
    .rows_affected();
    Ok(cleared)
}

/// The scheduled jobs of this module: the clearing of ended sign-in alerts. Nothing clears
/// sessions: an ended or expired session is a row of a few bytes, the sessions table has no index
/// to find old rows by, and a person holds at most [`MAX_LIVE_SESSIONS`] live ones.
pub fn jobs() -> Vec<Job> {
    vec![Job::new(
        "team_sign_in_alerts_clear",
        CLEAR_EVERY,
        |state| async move {
            clear_ended_alerts(&state).await?;
            Ok(())
        },
    )]
}

// ---- POST /api/ss/entrepreneurs/people/{id}/unlock-sign-in ----------------------------------

/// Unlock a capped number (Ruling R158): the admin needs [`UNLOCK_PERMISSION`]. Clears every
/// Redis key this module keeps for the number (the 24 hour windows, the hourly count, the gap, the
/// code), ends the number's open capped alert and writes one activity line naming the person by id
/// (never the number). The database part commits first, then Redis is cleared: if the commit
/// fails nothing is unlocked, and if Redis fails the request is repeated safely.
async fn unlock_sign_in(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    admin: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = require(&admin, UNLOCK_PERMISSION) {
        return e.into_response();
    }
    let cell: Option<String> =
        match sqlx::query_scalar("SELECT cell FROM ss_entrepreneurs WHERE id = $1")
            .bind(id)
            .fetch_optional(&state.pool)
            .await
        {
            Ok(cell) => cell,
            Err(error) => {
                tracing::error!(error = %error, "team sign-in unlock: person lookup failed");
                return unavailable();
            }
        };
    let Some(cell) = cell else {
        return error_response(StatusCode::NOT_FOUND, "not_found", "No such person.");
    };
    // The database part first (the alert, the activity line), in one transaction. If it does not
    // commit, nothing is unlocked and the admin is told. Only then Redis is cleared, so a number is
    // never unlocked without its line. If Redis fails after the commit the admin repeats the
    // request, which is safe (a second line is written).
    let committed: Result<u64, ()> = async {
        let mut tx = state.pool.begin().await.map_err(|_| ())?;
        let cleared = sqlx::query(
            "UPDATE ss_alerts SET cleared_at = $1 \
             WHERE kind = $2 AND cleared_at IS NULL AND starts_with(target, $3)",
        )
        .bind(state.clock.now())
        .bind(ALERT_CAPPED)
        .bind(format!("{}:", team.cell_tag(&cell)))
        .execute(&mut *tx)
        .await
        .map_err(
            |error| tracing::error!(error = %error, "team sign-in unlock: alert clear failed"),
        )?
        .rows_affected();
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(admin.id),
                action: UNLOCK_ACTION,
                target: Target::new("entrepreneur", id),
                details: json!({"clearedAlerts": cleared}),
            },
        )
        .await
        .map_err(
            |error| tracing::error!(error = %error, "team sign-in unlock: no activity line"),
        )?;
        tx.commit().await.map_err(
            |error| tracing::error!(error = %error, "team sign-in unlock: commit failed"),
        )?;
        Ok(cleared)
    }
    .await;
    let result = match committed {
        Ok(cleared) => team.clear_number(&cell).await.map(|()| cleared),
        Err(()) => Err(()),
    };
    match result {
        Ok(cleared) => Json(json!({"unlocked": true, "clearedAlerts": cleared})).into_response(),
        Err(()) => unavailable(),
    }
}
