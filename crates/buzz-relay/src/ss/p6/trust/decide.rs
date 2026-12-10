//! Should this ask come to an admin? (P6-T21, over the pure rule of P6-T14.)
//!
//! A trusted kind goes ahead on its own. A spot-checked kind goes ahead except for about one in
//! `trust.spot_check_every`, picked from the approval id so the same id always gets the same answer.
//! A kind that always stays with an admin, and any key nobody knows, asks (fail closed).
//!
//! When the answer is "go ahead" the automatic approval is written to the ledger in the caller's
//! transaction, so it counts in the record. Cost: one primary key read of the mode, one setting read,
//! one insert.
//!
//! Integration contract: buying an address is `trusted` by default, but the R200 cap and the prepaid
//! balance are checked in every mode, so the caller must also ask `ss_p6_rules::browser::buy_address`
//! and ask the admin when that says so. A `Decision::Auto` here is never enough on its own for a
//! purchase.

use chrono::{DateTime, Utc};
use sqlx::{Acquire, Postgres};
use ss_p6_rules::trust::{self as rule, Kind, Mode};
use uuid::Uuid;

pub use ss_p6_rules::trust::Decision;

use super::ledger::{int_setting, TrustError};

/// Decide one ask now. See [`decide_at`].
pub async fn decide<'c, A>(
    db: A,
    approval_type: &str,
    approval_id: Uuid,
) -> Result<Decision, TrustError>
where
    A: Acquire<'c, Database = Postgres>,
{
    decide_at(db, approval_type, approval_id, Utc::now()).await
}

/// Decide one ask as of `now`. `db` may be a pool or the caller's transaction; a `Decision::Auto`
/// leaves one `auto_approved` ledger row that commits or rolls back with the caller's transaction.
///
/// Asking twice about the same approval is harmless: the second call finds the approval already
/// resolved, writes nothing, and returns the answer the rule gives now.
pub async fn decide_at<'c, A>(
    db: A,
    approval_type: &str,
    approval_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Decision, TrustError>
where
    A: Acquire<'c, Database = Postgres>,
{
    let kind = match Kind::from_key(approval_type) {
        Some(Kind::Trustable(kind)) => kind,
        Some(Kind::Always(kind)) => return Ok(rule::decide_always(kind, Mode::Ask)),
        None => return Ok(Decision::Ask),
    };
    let mut tx = db.begin().await?;
    let mode = buzz_db::ss_p6::trust::mode_of(&mut tx, approval_type)
        .await?
        .map_or_else(|| kind.default_mode(), |stored| Mode::from_stored(&stored));
    let spot_every =
        u64::try_from(int_setting(&mut tx, "trust.spot_check_every").await?).unwrap_or(0);
    let decision = rule::decide(kind, mode, approval_id, spot_every);
    if matches!(decision, Decision::Auto { .. }) {
        buzz_db::ss_p6::trust::insert_auto_ledger(&mut tx, approval_type, approval_id, now).await?;
    }
    tx.commit().await?;
    Ok(decision)
}
