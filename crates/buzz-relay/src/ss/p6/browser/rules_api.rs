//! The Rules board: `GET` and `PUT /api/ss/browser/rules`.
//!
//! * GET (`SeeHomePipelineNeeds`): the eight golden rows (read only, the decisions come from
//!   `ss_p6_rules::browser::classify`, so the screen and the broker read one answer), the four
//!   checks that run before anything is posted, and the pace, proof and address settings.
//! * PUT (`ChangeAgentInstructions`): any of `gapMin`, `gapMax`, `workFrom`, `workTo`,
//!   `scheduleAhead`, `keepProof`, `proofDays`, `savePostLink`, `addressCapCents`. The values are
//!   checked together against what is stored (`gap_order`: the shortest gap may not be longer than
//!   the longest; `hours_order`: work starts before it ends) before anything is written, and the
//!   changed keys are then written as versioned settings in one transaction, each with its
//!   `setting.changed` line. Nothing changes when anything is refused.
//!
//! The settings are the registered `browser.*` keys; no key is invented here.
//!
//! Cost shape: GET is nine primary key probes of `ss_settings` and no other query; PUT adds, per
//! changed key, the key lock, one insert and one activity insert (at most nine keys).

use axum::body::Bytes;
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings as registry;
use ss_p6_rules::browser::{classify, Ctx};

use super::BrowserError;
use crate::ss::activity::Actor;
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings::{self, set_in_tx, SettingError};

/// The eight golden rows as the Rules board draws them: the key the rules crate knows, the board's
/// words and its example. A test compares them with `ui-refs/fixtures/admin/browser-rules.golden.json`.
pub const GOLDEN_ROWS: [(&str, &str, &str); 8] = [
    (
        "read_page",
        "Read a page",
        "A lead's Facebook page, a Google listing",
    ),
    (
        "fill_without_send",
        "Fill in, without sending",
        "Write a post, type a reply",
    ),
    (
        "send_post_schedule",
        "Send, post or schedule",
        "Schedule a week of posts, answer a review",
    ),
    (
        "change_settings",
        "Change settings",
        "Opening hours on Google, page details",
    ),
    ("delete", "Delete", "Remove a post"),
    (
        "buy_address",
        "Buy a website address",
        "From the prepaid balance, up to R200 each",
    ),
    (
        "pay_other",
        "Pay any other way",
        "A card form, a new subscription",
    ),
    (
        "credential_or_code",
        "Passwords, codes, robot checks",
        "Sign in, a code sent to your phone",
    ),
];

/// The four checks before anything is posted, in order.
pub const CHECKS: [&str; 4] = ["page", "words_and_picture", "not_there_already", "layout"];

const KEYS: [&str; 9] = [
    "browser.gap_min_minutes",
    "browser.gap_max_minutes",
    "browser.work_from_minute",
    "browser.work_to_minute",
    "browser.schedule_ahead",
    "browser.keep_proof",
    "browser.proof_days",
    "browser.save_post_link",
    "browser.address_cap_cents",
];

/// The nine rules settings as stored now (a key with no row reads as its default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// Shortest gap between two posts, minutes.
    pub gap_min: i64,
    /// Longest gap, minutes.
    pub gap_max: i64,
    /// Work starts, minutes after midnight Johannesburg.
    pub work_from: i64,
    /// Work ends, minutes after midnight Johannesburg.
    pub work_to: i64,
    /// Schedule the week ahead.
    pub schedule_ahead: bool,
    /// Keep a picture of every step.
    pub keep_proof: bool,
    /// Days to keep them.
    pub proof_days: i64,
    /// Save the link to the live post.
    pub save_post_link: bool,
    /// The most an agent may spend on one address, cents.
    pub address_cap_cents: i64,
}

fn wrong_type(key: &str, expected: &'static str) -> SettingError {
    SettingError::TypeMismatch {
        key: key.to_owned(),
        expected,
    }
}

async fn int_setting(conn: &mut PgConnection, key: &str) -> Result<i64, SettingError> {
    settings::get_conn(&mut *conn, key)
        .await?
        .as_i64()
        .ok_or_else(|| wrong_type(key, "a whole number"))
}

async fn flag_setting(conn: &mut PgConnection, key: &str) -> Result<bool, SettingError> {
    settings::get_conn(&mut *conn, key)
        .await?
        .as_bool()
        .ok_or_else(|| wrong_type(key, "true or false"))
}

/// Read the rules settings in force (through `settings::get_conn`: a key with no stored row reads as
/// its default, an unknown key is an error).
pub async fn read_rules(conn: &mut PgConnection) -> Result<Rules, SettingError> {
    Ok(Rules {
        gap_min: int_setting(conn, KEYS[0]).await?,
        gap_max: int_setting(conn, KEYS[1]).await?,
        work_from: int_setting(conn, KEYS[2]).await?,
        work_to: int_setting(conn, KEYS[3]).await?,
        schedule_ahead: flag_setting(conn, KEYS[4]).await?,
        keep_proof: flag_setting(conn, KEYS[5]).await?,
        proof_days: int_setting(conn, KEYS[6]).await?,
        save_post_link: flag_setting(conn, KEYS[7]).await?,
        address_cap_cents: int_setting(conn, KEYS[8]).await?,
    })
}

/// Minutes after midnight as `HH:MM` (1440 is `24:00`).
pub fn clock_text(minute: i64) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// `HH:MM` as minutes after midnight. `24:00` is the end of the day; anything else past 23:59,
/// or anything not exactly two digits, a colon and two digits, is `None`.
pub fn parse_clock(text: &str) -> Option<i64> {
    let (h, m) = text.split_once(':')?;
    let two = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !two(h) || !two(m) {
        return None;
    }
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some(h * 60 + m)
}

fn rules_json(r: &Rules) -> Value {
    let table: Vec<Value> = GOLDEN_ROWS
        .iter()
        .map(|(key, label, example)| {
            json!({
                "key": key,
                "label": label,
                "example": example,
                "decision": classify(key, &Ctx::default()).as_str(),
            })
        })
        .collect();
    json!({
        "table": table,
        "checks": CHECKS,
        "pace": {
            "oneJobAtATime": true,
            "gapMin": r.gap_min,
            "gapMax": r.gap_max,
            "workFrom": clock_text(r.work_from),
            "workTo": clock_text(r.work_to),
            "scheduleAhead": r.schedule_ahead,
        },
        "proof": {
            "keep": r.keep_proof,
            "days": r.proof_days,
            "saveLink": r.save_post_link,
        },
        "address": {"capCents": r.address_cap_cents},
    })
}

/// `GET /api/ss/browser/rules`.
pub async fn get_rules(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, BrowserError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let rules = read_rules(&mut conn).await?;
    Ok(Json(rules_json(&rules)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PutRules {
    gap_min: Option<i64>,
    gap_max: Option<i64>,
    work_from: Option<String>,
    work_to: Option<String>,
    schedule_ahead: Option<bool>,
    keep_proof: Option<bool>,
    proof_days: Option<i64>,
    save_post_link: Option<bool>,
    address_cap_cents: Option<i64>,
}

impl PutRules {
    /// A body that names no rule at all is a mistake, not a change.
    fn is_empty(&self) -> bool {
        self.gap_min.is_none()
            && self.gap_max.is_none()
            && self.work_from.is_none()
            && self.work_to.is_none()
            && self.schedule_ahead.is_none()
            && self.keep_proof.is_none()
            && self.proof_days.is_none()
            && self.save_post_link.is_none()
            && self.address_cap_cents.is_none()
    }
}

/// The keys a rules change would write: key and new value.
type Changes = Vec<(&'static str, Value)>;

/// What the request would leave stored, and the keys that change.
fn merge(now: &Rules, body: &PutRules) -> Result<(Rules, Changes), BrowserError> {
    let clock = |text: &Option<String>| -> Result<Option<i64>, BrowserError> {
        match text {
            None => Ok(None),
            Some(t) => parse_clock(t).map(Some).ok_or_else(|| {
                BrowserError::unprocessable("bad_time", "A time is written like 08:00.")
            }),
        }
    };
    let next = Rules {
        gap_min: body.gap_min.unwrap_or(now.gap_min),
        gap_max: body.gap_max.unwrap_or(now.gap_max),
        work_from: clock(&body.work_from)?.unwrap_or(now.work_from),
        work_to: clock(&body.work_to)?.unwrap_or(now.work_to),
        schedule_ahead: body.schedule_ahead.unwrap_or(now.schedule_ahead),
        keep_proof: body.keep_proof.unwrap_or(now.keep_proof),
        proof_days: body.proof_days.unwrap_or(now.proof_days),
        save_post_link: body.save_post_link.unwrap_or(now.save_post_link),
        address_cap_cents: body.address_cap_cents.unwrap_or(now.address_cap_cents),
    };
    let all: [(&'static str, Value, Value); 9] = [
        (
            "browser.gap_min_minutes",
            json!(now.gap_min),
            json!(next.gap_min),
        ),
        (
            "browser.gap_max_minutes",
            json!(now.gap_max),
            json!(next.gap_max),
        ),
        (
            "browser.work_from_minute",
            json!(now.work_from),
            json!(next.work_from),
        ),
        (
            "browser.work_to_minute",
            json!(now.work_to),
            json!(next.work_to),
        ),
        (
            "browser.schedule_ahead",
            json!(now.schedule_ahead),
            json!(next.schedule_ahead),
        ),
        (
            "browser.keep_proof",
            json!(now.keep_proof),
            json!(next.keep_proof),
        ),
        (
            "browser.proof_days",
            json!(now.proof_days),
            json!(next.proof_days),
        ),
        (
            "browser.save_post_link",
            json!(now.save_post_link),
            json!(next.save_post_link),
        ),
        (
            "browser.address_cap_cents",
            json!(now.address_cap_cents),
            json!(next.address_cap_cents),
        ),
    ];
    // Each value against its own range first, so a wild number gets the range answer.
    for (key, old, new) in &all {
        if old == new {
            continue;
        }
        if let Some(def) = registry::def(key) {
            def.validate(new).map_err(|e| match e {
                registry::ValueError::OutOfRange { min, max } => BrowserError::Unprocessable {
                    code: "out_of_range",
                    message: "That number is outside the allowed range.",
                    extra: json!({"field": key, "min": min, "max": max}),
                },
                registry::ValueError::TypeMismatch { .. } => BrowserError::unprocessable(
                    "wrong_type",
                    "That is not the kind of value this holds.",
                ),
            })?;
        }
    }
    if next.gap_min > next.gap_max {
        return Err(BrowserError::unprocessable(
            "gap_order",
            "The shortest gap cannot be longer than the longest.",
        ));
    }
    if next.work_from >= next.work_to {
        return Err(BrowserError::unprocessable(
            "hours_order",
            "Work has to start before it ends.",
        ));
    }
    let changed = all
        .into_iter()
        .filter(|(_, old, new)| old != new)
        .map(|(key, _, new)| (key, new))
        .collect();
    Ok((next, changed))
}

/// `PUT /api/ss/browser/rules`.
pub async fn put_rules(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, BrowserError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: PutRules = serde_json::from_slice(&body).map_err(|_| {
        BrowserError::Api(ApiError::bad_request(
            "bad_body",
            "Send the rules to change, for example {\"gapMin\": 2, \"gapMax\": 5}.",
        ))
    })?;
    if body.is_empty() {
        return Err(BrowserError::Api(ApiError::bad_request(
            "bad_body",
            "Send the rules to change.",
        )));
    }

    let mut tx = pool.begin().await?;
    // Lock the one row that every browser rules change shares, so two admins saving at once run
    // one after the other and the second is checked against what the first stored.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_p6:browser.rules', 0))")
        .execute(&mut *tx)
        .await?;
    let now = read_rules(&mut tx).await?;
    let (next, changed) = merge(&now, &body)?;
    for (key, value) in changed {
        set_in_tx(&mut *tx, key, value, Actor::admin(me.id)).await?;
    }
    tx.commit().await?;
    Ok(Json(rules_json(&next)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_text_round_trips() {
        for minute in [0, 59, 480, 1080, 1439, 1440] {
            assert_eq!(parse_clock(&clock_text(minute)), Some(minute));
        }
        for bad in [
            "", "8:00", "08:0", "08-00", "25:00", "24:01", "12:60", "ab:cd", " 08:00",
        ] {
            assert_eq!(parse_clock(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_eight_rows_are_decided_by_the_rules_crate() {
        let decisions: Vec<_> = GOLDEN_ROWS
            .iter()
            .map(|(key, _, _)| classify(key, &Ctx::default()).as_str())
            .collect();
        assert_eq!(
            decisions,
            [
                "go",
                "go",
                "ask_until_trusted",
                "ask_always",
                "ask_always",
                "go_up_to_cap",
                "hand_over",
                "hand_over"
            ]
        );
    }

    /// Guard: the rows, words and examples here are the ones in the golden file the board and the
    /// rules crate share. A drifted word or decision fails here, not on a screen.
    #[test]
    fn rows_match_the_golden_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../ui-refs/fixtures/admin/browser-rules.golden.json");
        let golden: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read the golden file"))
                .expect("the golden file is JSON");
        let rows = golden["rows"].as_array().expect("rows");
        assert_eq!(rows.len(), GOLDEN_ROWS.len());
        for (row, (key, label, example)) in rows.iter().zip(GOLDEN_ROWS) {
            assert_eq!(row["key"], key);
            assert_eq!(row["board_wording"], label);
            assert_eq!(row["board_example"], example);
            assert_eq!(row["decision"], classify(key, &Ctx::default()).as_str());
        }
    }
}
