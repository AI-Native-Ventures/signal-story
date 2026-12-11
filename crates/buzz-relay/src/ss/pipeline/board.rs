//! The board read: `GET /api/ss/pipeline` (seven columns, where they stop, what is stuck, By
//! campaign) and `GET /api/ss/pipeline/columns/{stage}`.
//!
//! Time: everything that depends on the calendar (the period, "stuck after 72 hours") reads the
//! [`Clock`] held in the state, never the system time. Board figures use the clock's global
//! time; a per-business test offset does not move a card on the board.
//!
//! Cost shape (500,000 leads, 2,000,000 stage events): see `buzz_db::ss_stage_events`. The four
//! board queries are independent and run on four connections at once.

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings;
use buzz_core::ss::stage::{self, Stage};
use buzz_db::ss_stage_events::{self, BoardFilter, CardAfter, CardRow};
use buzz_db::ss_stage_rollup::{self, johannesburg_date, FunnelRow, RollupWindow};

use crate::ss::leads::{decode_cursor, encode_cursor, DEFAULT_LIMIT, MAX_LIMIT};
use crate::ss::permission::{require, ApiError, CurrentAdmin};

use super::by_campaign;
use super::PipelineState;

/// Cards a column shows on the board before "more".
const CARDS_PER_COLUMN: i64 = 5;
/// The longest period the board accepts, in days.
const MAX_PERIOD_DAYS: i64 = 3650;

/// The stages that wait for the owner: only these can be stuck.
const WAITING: [Stage; 3] = [Stage::OfferSent, Stage::PreviewSent, Stage::OpenedNotPaying];

/// Entered-and-moved-on counts of one column, from a funnel row (or the sum of rows).
fn entered_and_moved(row: &FunnelRow, stage: Stage) -> Option<(i64, i64)> {
    Some(match stage {
        Stage::NotContacted => (row.entered_not_contacted, row.moved_not_contacted),
        Stage::OfferSent => (row.entered_offer_sent, row.moved_offer_sent),
        Stage::SaidBuildIt => (row.entered_said_build_it, row.moved_said_build_it),
        Stage::PreviewSent => (row.entered_preview_sent, row.moved_preview_sent),
        Stage::OpenedNotPaying => (row.entered_opened_not_paying, row.moved_opened_not_paying),
        Stage::Paying | Stage::Lost => return None,
    })
}

/// `moved` of `entered` as a whole percent, rounded half up like
/// `buzz_core::ss::stage::move_on_percent`. `None` when nobody entered the column (no figure,
/// not a made-up zero).
pub fn percent(moved: i64, entered: i64) -> Option<u8> {
    if entered <= 0 {
        return None;
    }
    // Each business that moved on is also one that entered (the rollup books a move-on in the
    // row where its business was counted as entered), so `moved <= entered` and the result is
    // at most 100 with no cap.
    debug_assert!(moved <= entered, "moved {moved} of entered {entered}");
    let moved = u64::try_from(moved.max(0)).unwrap_or(0);
    let entered = u64::try_from(entered).unwrap_or(1);
    u8::try_from((moved * 100 + entered / 2) / entered).ok()
}

fn add(a: &mut FunnelRow, b: &FunnelRow) {
    a.entered_not_contacted += b.entered_not_contacted;
    a.entered_offer_sent += b.entered_offer_sent;
    a.entered_said_build_it += b.entered_said_build_it;
    a.entered_preview_sent += b.entered_preview_sent;
    a.entered_opened_not_paying += b.entered_opened_not_paying;
    a.entered_paying += b.entered_paying;
    a.moved_not_contacted += b.moved_not_contacted;
    a.moved_offer_sent += b.moved_offer_sent;
    a.moved_said_build_it += b.moved_said_build_it;
    a.moved_preview_sent += b.moved_preview_sent;
    a.moved_opened_not_paying += b.moved_opened_not_paying;
}

/// The period text (`7d`, `30d`, `90d`, any `<n>d`, or `all`) as a number of days.
fn parse_period(text: &str) -> Option<Option<i64>> {
    if text == "all" {
        return Some(None);
    }
    let days: i64 = text.strip_suffix('d')?.parse().ok()?;
    (1..=MAX_PERIOD_DAYS).contains(&days).then_some(Some(days))
}

#[derive(Debug, Deserialize)]
pub(super) struct BoardParams {
    period: Option<String>,
    campaign: Option<String>,
    entrepreneur: Option<String>,
}

fn parse_filter(
    campaign: Option<&str>,
    entrepreneur: Option<&str>,
) -> Result<BoardFilter, ApiError> {
    let id = |text: Option<&str>, code: &'static str, message: &'static str| {
        text.filter(|t| !t.is_empty())
            .map(|t| Uuid::parse_str(t).map_err(|_| ApiError::bad_request(code, message)))
            .transpose()
    };
    Ok(BoardFilter {
        campaign: id(campaign, "bad_campaign", "That is not a campaign id.")?,
        entrepreneur: id(
            entrepreneur,
            "bad_entrepreneur",
            "That is not an entrepreneur id.",
        )?,
    })
}

/// A whole-number setting: the stored value, else the registry's default for the key, else
/// `fallback`. Read straight from the versioned table (not the generic helpers, whose futures are
/// not `Send`).
pub(super) async fn int_setting(
    conn: &mut PgConnection,
    key: &str,
    fallback: i64,
) -> Result<i64, sqlx::Error> {
    let registry = settings::def(key).and_then(|d| d.default.as_i64());
    Ok(buzz_db::ss_settings::latest(conn, key)
        .await?
        .and_then(|(_, value)| value.as_i64())
        .or(registry)
        .unwrap_or(fallback))
}

/// Hours before an offer, preview or opened page counts as stuck. `outreach.ignored_hours` is a
/// Phase 2 key the settings registry does not hold yet, so the one default (72) lives with the
/// rule in `buzz_core::ss::stage`.
pub(super) async fn ignored_hours(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    Ok(int_setting(
        conn,
        "outreach.ignored_hours",
        i64::from(stage::DEFAULT_IGNORED_HOURS),
    )
    .await?
    .clamp(1, 720))
}

fn card_view(card: &CardRow, stuck: bool) -> Value {
    json!({
        "id": card.id,
        "name": card.name,
        "industryId": card.industry_id,
        "location": card.location,
        "stageChangedAt": card.stage_changed_at,
        "lastActivityAt": card.last_activity_at,
        "entrepreneurId": card.entrepreneur_id,
        "stuck": stuck,
    })
}

fn card_is_stuck(card: &CardRow, now: DateTime<Utc>, hours: i64) -> bool {
    Stage::parse(&card.stage).is_some_and(|stage| {
        stage::is_stuck(
            stage,
            card.stage_changed_at,
            now,
            u32::try_from(hours).unwrap_or(u32::MAX),
        )
    })
}

pub(super) async fn board(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    Query(params): Query<BoardParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let period = params
        .period
        .as_deref()
        .filter(|p| !p.is_empty())
        .unwrap_or("30d");
    let days = parse_period(period)
        .ok_or_else(|| ApiError::bad_request("bad_period", "Use 7d, 30d, 90d or all."))?;
    let filter = parse_filter(params.campaign.as_deref(), params.entrepreneur.as_deref())?;
    let now = state.clock.now();
    // The period is the last `n` Johannesburg days, today included.
    let window = RollupWindow::ending(johannesburg_date(now), days);
    let pool = &state.pool;

    let (hours, plan_cents) = {
        let mut conn = pool.acquire().await?;
        (
            ignored_hours(&mut conn).await?,
            // The monthly value of a business in the pipeline is priced at plan 1.
            int_setting(&mut conn, "plans.plan1.price_cents", 0).await?,
        )
    };
    let stuck_before = now - Duration::hours(hours);

    // Four independent reads, four connections, run together.
    let (counts, stuck, cards, funnel) = tokio::try_join!(
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::column_counts(&mut conn, filter).await
        },
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::stuck_counts(&mut conn, filter, stuck_before).await
        },
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::top_cards(&mut conn, filter, CARDS_PER_COLUMN).await
        },
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_rollup::funnel(&mut conn, filter, &window).await
        },
    )?;
    let campaign_ids: Vec<Uuid> = funnel.iter().filter_map(|r| r.campaign_id).collect();
    let names = {
        let mut conn = pool.acquire().await?;
        ss_stage_events::campaign_names(&mut conn, &campaign_ids).await?
    };

    let count_of = |stage: Stage| {
        counts
            .iter()
            .find(|(s, _)| s == stage.as_str())
            .map_or(0, |(_, n)| *n)
    };
    let stuck_of = |stage: Stage| {
        stuck
            .iter()
            .find(|(s, _)| s == stage.as_str())
            .map_or(0, |(_, n)| *n)
    };
    let mut total = FunnelRow::default();
    for row in &funnel {
        add(&mut total, row);
    }
    let move_on = |stage: Stage| {
        entered_and_moved(&total, stage).and_then(|(entered, moved)| percent(moved, entered))
    };

    let columns: Vec<Value> = Stage::ALL
        .iter()
        .map(|&stage| {
            let count = count_of(stage);
            let shown: Vec<Value> = cards
                .iter()
                .filter(|c| c.stage == stage.as_str())
                .map(|c| card_view(c, card_is_stuck(c, now, hours)))
                .collect();
            json!({
                "stage": stage,
                "count": count,
                "moveOnPercent": move_on(stage),
                "stuck": WAITING.contains(&stage).then(|| stuck_of(stage)),
                "more": count > i64::try_from(shown.len()).unwrap_or(i64::MAX),
                "cards": shown,
            })
        })
        .collect();

    // Where they stop: the share of each waiting column that did not move on, biggest first.
    let mut stops: Vec<(&str, u8)> = [
        ("offerNotAnswered", Stage::OfferSent),
        ("openedNotPaid", Stage::OpenedNotPaying),
        ("previewNotOpened", Stage::PreviewSent),
    ]
    .into_iter()
    .filter_map(|(reason, stage)| move_on(stage).map(|p| (reason, 100u8.saturating_sub(p))))
    .collect();
    stops.sort_by_key(|(_, p)| std::cmp::Reverse(*p));
    let where_they_stop: Vec<Value> = stops
        .iter()
        .map(|(reason, p)| json!({"reason": reason, "percent": p}))
        .collect();

    let stuck_blocks: Vec<Value> = [
        ("offerIgnored", Stage::OfferSent),
        ("previewUnopened", Stage::PreviewSent),
        ("openedQuiet", Stage::OpenedNotPaying),
    ]
    .iter()
    .map(|(kind, stage)| json!({"kind": kind, "count": stuck_of(*stage)}))
    .collect();

    let by_campaign = by_campaign::table(&funnel, &names);

    let in_pipeline = count_of(Stage::SaidBuildIt)
        + count_of(Stage::PreviewSent)
        + count_of(Stage::OpenedNotPaying);
    Ok(Json(json!({
        "period": period,
        "inPipeline": in_pipeline,
        "monthlyValueCents": in_pipeline.saturating_mul(plan_cents),
        "columns": columns,
        "whereTheyStop": where_they_stop,
        "stuck": stuck_blocks,
        "totals": {
            "found": total.entered_not_contacted,
            "offersSent": total.entered_offer_sent,
            "saidBuildIt": total.entered_said_build_it,
        },
        "byCampaign": by_campaign,
        // Phase 4 fills this.
        "keeping": Value::Null,
    })))
}

#[derive(Debug, Deserialize)]
pub(super) struct ColumnParams {
    cursor: Option<String>,
    limit: Option<i64>,
    campaign: Option<String>,
    entrepreneur: Option<String>,
}

pub(super) async fn column(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    Path(stage): Path<String>,
    Query(params): Query<ColumnParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let stage = Stage::parse(&stage).ok_or_else(ApiError::not_found)?;
    let filter = parse_filter(params.campaign.as_deref(), params.entrepreneur.as_deref())?;
    let after = match params.cursor.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => {
            let (stage_changed_at, id) = decode_cursor(c).ok_or_else(|| {
                ApiError::bad_request("bad_cursor", "That page marker is not valid.")
            })?;
            Some(CardAfter {
                stage_changed_at,
                id,
            })
        }
    };
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let now = state.clock.now();
    let (page, hours) = {
        let mut conn = state.pool.acquire().await?;
        let hours = ignored_hours(&mut conn).await?;
        (
            ss_stage_events::column_page(&mut conn, stage.as_str(), filter, after, limit).await?,
            hours,
        )
    };
    let mut cards = page;
    let more = i64::try_from(cards.len()).unwrap_or(i64::MAX) > limit;
    cards.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let next = match (more, cards.last()) {
        (true, Some(last)) => Some(encode_cursor(last.stage_changed_at, last.id)),
        _ => None,
    };
    let shown: Vec<Value> = cards
        .iter()
        .map(|c| card_view(c, card_is_stuck(c, now, hours)))
        .collect();
    Ok(Json(json!({"stage": stage, "cards": shown, "next": next})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use buzz_core::ss::stage::{move_on_percent, Entry as StageEntry};

    #[test]
    fn periods_parse() {
        assert_eq!(parse_period("30d"), Some(Some(30)));
        assert_eq!(parse_period("7d"), Some(Some(7)));
        assert_eq!(parse_period("all"), Some(None));
        for bad in ["", "0d", "-1d", "30", "d", "30days", "3651d", "1.5d"] {
            assert_eq!(parse_period(bad), None, "{bad}");
        }
    }

    /// The counts-based percent is the pure rule's percent, wherever there is something to count.
    #[test]
    fn percent_matches_the_pure_rule() {
        for (entered, moved) in [
            (100, 15),
            (3, 1),
            (3, 2),
            (1, 1),
            (7, 7),
            (846, 127),
            (200, 0),
        ] {
            let ids: Vec<Uuid> = (0..entered).map(|_| Uuid::new_v4()).collect();
            let mut events: Vec<StageEntry> = ids
                .iter()
                .map(|b| StageEntry {
                    business: *b,
                    stage: Stage::OfferSent,
                })
                .collect();
            events.extend(ids.iter().take(moved).map(|b| StageEntry {
                business: *b,
                stage: Stage::SaidBuildIt,
            }));
            assert_eq!(
                percent(i64::try_from(moved).unwrap(), i64::from(entered)),
                Some(move_on_percent(&events, Stage::SaidBuildIt)),
                "{moved} of {entered}"
            );
        }
        assert_eq!(percent(0, 0), None);
        // No cap: moved never exceeds entered, so the figure never passes 100 by itself.
        assert_eq!(percent(10, 10), Some(100));
    }
}
