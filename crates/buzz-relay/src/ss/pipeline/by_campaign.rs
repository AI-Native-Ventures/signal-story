//! The By campaign table of the board: one row per campaign (and one for the businesses no
//! campaign found), from the funnel rows of the period.
//!
//! Every figure keeps the plan's cohort meaning (`buzz_db::ss_stage_rollup`): "offers sent" is
//! the businesses that first got an offer in the period, and the Build it percent is the share of
//! those that have since said Build it.

use std::collections::HashMap;

use serde_json::{json, Value};
use uuid::Uuid;

use buzz_db::ss_stage_rollup::FunnelRow;

/// The rows of the table, campaigns by what they found (biggest first), the row for businesses
/// no campaign found last. `names` holds `(id, name, place)` for the campaigns in `funnel`.
pub(super) fn table(funnel: &[FunnelRow], names: &[(Uuid, String, String)]) -> Vec<Value> {
    // One lookup per row, not a scan of the names for each row (1,000 campaigns at ten times
    // launch).
    let by_id: HashMap<Uuid, (&String, &String)> = names
        .iter()
        .map(|(id, name, place)| (*id, (name, place)))
        .collect();
    let mut campaigns: Vec<(Option<(String, String)>, &FunnelRow)> = funnel
        .iter()
        .map(|row| {
            let named = row
                .campaign_id
                .and_then(|id| by_id.get(&id))
                .map(|(name, place)| ((*name).clone(), (*place).clone()));
            (named, row)
        })
        .collect();
    // Campaigns by what they found, biggest first; the row for businesses no campaign found last.
    campaigns.sort_by(|(a_name, a), (b_name, b)| {
        a.campaign_id
            .is_none()
            .cmp(&b.campaign_id.is_none())
            .then(b.entered_not_contacted.cmp(&a.entered_not_contacted))
            .then(a_name.cmp(b_name))
    });
    campaigns
        .iter()
        .map(|(named, row)| {
            let build_it = (row.entered_offer_sent > 0).then(|| {
                // One decimal, like the board: 5.8 for 22 of 380.
                let tenths = (row.moved_offer_sent * 1000 + row.entered_offer_sent / 2)
                    / row.entered_offer_sent;
                tenths as f64 / 10.0
            });
            json!({
                "id": row.campaign_id,
                "name": named.as_ref().map(|(n, _)| n),
                "place": named.as_ref().map(|(_, p)| p),
                "found": row.entered_not_contacted,
                "offersSent": row.entered_offer_sent,
                "saidBuildIt": row.entered_said_build_it,
                "buildItPercent": build_it,
                // Phases 3 and 4 fill these.
                "previews": Value::Null,
                "paying": Value::Null,
                "offerToPayingPercent": Value::Null,
                "costPerClient": Value::Null,
            })
        })
        .collect()
}
