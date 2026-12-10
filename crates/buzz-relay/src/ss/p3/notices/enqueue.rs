//! Writing a notice: `enqueue` puts one row in `ss_notices`, once per subject.
//!
//! Other phases call it from inside the transaction that made the thing worth telling the owner
//! about (a preview ready, a payment received), so the notice and its cause commit together.
//!
//! Cost shape: one insert that probes the unique `(person_key, kind, supersede_key)` index, plus
//! four primary key reads for the rules (the settings table holds a few hundred rows). When the
//! subject was already enqueued the insert finds the row and one more probe of the same index
//! returns its id. No table scan.

use buzz_core::ss::clock::Clock;
use serde_json::json;
use sqlx::PgConnection;
use ss_notices::hours::next_quiet_end;
use ss_notices::{hours::in_quiet_hours, template_for, NoticeKind};
use uuid::Uuid;

use super::{defer_reason, kind_key, load_rules, NoticeId, RulesError};

/// The most characters one template value may have. WhatsApp allows far more; owner and business
/// names never need it.
const MAX_VALUE_CHARS: usize = 200;
/// The most characters a supersede key may have (the column allows the same).
const MAX_KEY_CHARS: usize = 200;

/// A notice to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNotice {
    /// Who it goes to, as WhatsApp id digits (`27825550142`: no plus, no spaces), the way the stop
    /// list writes numbers. [`NewNotice::person_from_cell`] turns a South African cell into it.
    pub person: String,
    /// The business it is about. Empty for a notice about no business (an entrepreneur's).
    pub business: Option<Uuid>,
    /// What it is about. A sign-in code is never a notice: it is sent on request and never queued.
    pub kind: NoticeKind,
    /// The template values in order, one per variable of the kind's template.
    pub vars: Vec<String>,
    /// What this notice is about (a message id, a payment id, a preview id). Enqueueing the same
    /// `(person, kind, supersede_key)` again is the same notice. The "already seen" check is asked
    /// about this key.
    pub supersede_key: String,
}

impl NewNotice {
    /// The `person` value for a South African cell number in any usual spelling.
    pub fn person_from_cell(cell: &str) -> Result<String, EnqueueError> {
        ss_notices::normalise_za_cell(cell)
            .map(|e164| e164.trim_start_matches('+').to_owned())
            .map_err(|e| EnqueueError::Invalid(format!("the cell number: {e}")))
    }
}

/// Why a notice was not written.
#[derive(Debug, thiserror::Error)]
pub enum EnqueueError {
    /// The notice itself is wrong (a missing value, a sign-in code, a bad number). Nothing was
    /// written.
    #[error("not a valid notice: {0}")]
    Invalid(String),
    /// The notice rules could not be read.
    #[error(transparent)]
    Rules(#[from] RulesError),
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

fn check(new: &NewNotice) -> Result<&'static str, EnqueueError> {
    if new.kind == NoticeKind::SignInCode {
        return Err(EnqueueError::Invalid(
            "a sign-in code is sent when the person asks, never queued as a notice".into(),
        ));
    }
    let (Some(template), Some(key)) = (template_for(new.kind), kind_key(new.kind)) else {
        return Err(EnqueueError::Invalid("that kind has no template".into()));
    };
    if !(6..=15).contains(&new.person.len()) || !new.person.bytes().all(|b| b.is_ascii_digit()) {
        return Err(EnqueueError::Invalid(
            "the person is the WhatsApp id digits, for example 27825550142".into(),
        ));
    }
    if new.vars.len() != template.variables.len() {
        return Err(EnqueueError::Invalid(format!(
            "{} takes {} values, got {}",
            template.name,
            template.variables.len(),
            new.vars.len()
        )));
    }
    for (name, value) in template.variables.iter().zip(&new.vars) {
        let chars = value.chars().count();
        // WhatsApp refuses empty values and line breaks or tabs inside a body value.
        if value.trim().is_empty() || chars > MAX_VALUE_CHARS || value.chars().any(char::is_control)
        {
            return Err(EnqueueError::Invalid(format!(
                "value {name} must be 1 to {MAX_VALUE_CHARS} characters on one line"
            )));
        }
    }
    let key_chars = new.supersede_key.chars().count();
    if key_chars == 0 || key_chars > MAX_KEY_CHARS || new.supersede_key.trim().is_empty() {
        return Err(EnqueueError::Invalid(format!(
            "the supersede key must be 1 to {MAX_KEY_CHARS} characters"
        )));
    }
    Ok(key)
}

/// Write a notice, or find the one already written for the same `(person, kind, supersede_key)`.
///
/// Called with the transaction (or connection) of whatever caused the notice. The new row is due
/// now, unless it is enqueued inside quiet hours: then it is stored as `deferred` until the quiet
/// hours end, with the reason `quiet_hours`. The scheduler decides the rest (the daily cap, the wait
/// after an unopened notice, consent, the stop list) when the notice comes due.
///
/// `clock` is the Clock port: the business's own time when the business has a test offset.
pub async fn enqueue(
    tx: &mut PgConnection,
    clock: &dyn Clock,
    new: NewNotice,
) -> Result<NoticeId, EnqueueError> {
    let kind = check(&new)?;
    let rules = load_rules(&mut *tx).await?;
    let now = match new.business {
        Some(business) => clock.now_for(business),
        None => clock.now(),
    };
    let (state, send_after, reason) = if in_quiet_hours(now, rules.quiet_from, rules.quiet_to) {
        (
            "deferred",
            next_quiet_end(now, rules.quiet_to),
            Some(defer_reason::QUIET_HOURS),
        )
    } else {
        ("pending", now, None)
    };

    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_notices \
             (person_key, business_id, kind, vars, supersede_key, state, send_after, defer_reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (person_key, kind, supersede_key) DO NOTHING \
         RETURNING id",
    )
    .bind(&new.person)
    .bind(new.business)
    .bind(kind)
    .bind(json!(new.vars))
    .bind(&new.supersede_key)
    .bind(state)
    .bind(send_after)
    .bind(reason)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = inserted {
        return Ok(id);
    }
    // The subject was already enqueued (a replay, a retried job): that notice is this notice.
    let existing: Uuid = sqlx::query_scalar(
        "SELECT id FROM ss_notices WHERE person_key = $1 AND kind = $2 AND supersede_key = $3",
    )
    .bind(&new.person)
    .bind(kind)
    .bind(&new.supersede_key)
    .fetch_one(&mut *tx)
    .await?;
    Ok(existing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice() -> NewNotice {
        NewNotice {
            person: "27825550142".into(),
            business: None,
            kind: NoticeKind::PreviewReady,
            vars: vec!["Thabo".into(), "Kasi Coals".into()],
            supersede_key: "preview-1".into(),
        }
    }

    #[test]
    fn a_good_notice_passes_and_names_its_kind() {
        assert_eq!(check(&notice()).unwrap(), "preview_ready");
    }

    #[test]
    fn bad_notices_are_refused_before_the_database() {
        let mut code = notice();
        code.kind = NoticeKind::SignInCode;
        code.vars = vec!["123456".into()];
        assert!(matches!(check(&code), Err(EnqueueError::Invalid(_))));

        let mut few = notice();
        few.vars.pop();
        assert!(matches!(check(&few), Err(EnqueueError::Invalid(_))));

        let mut multiline = notice();
        multiline.vars[0] = "Thabo\nM".into();
        assert!(matches!(check(&multiline), Err(EnqueueError::Invalid(_))));

        let mut empty = notice();
        empty.vars[1] = "  ".into();
        assert!(matches!(check(&empty), Err(EnqueueError::Invalid(_))));

        let mut long = notice();
        long.vars[1] = "x".repeat(MAX_VALUE_CHARS + 1);
        assert!(matches!(check(&long), Err(EnqueueError::Invalid(_))));

        let mut person = notice();
        person.person = "+27825550142".into();
        assert!(matches!(check(&person), Err(EnqueueError::Invalid(_))));

        let mut key = notice();
        key.supersede_key = String::new();
        assert!(matches!(check(&key), Err(EnqueueError::Invalid(_))));
    }

    #[test]
    fn a_cell_in_any_usual_spelling_becomes_the_person_digits() {
        for cell in [
            "082 555 0142",
            "0825550142",
            "+27 82 555 0142",
            "27825550142",
        ] {
            assert_eq!(NewNotice::person_from_cell(cell).unwrap(), "27825550142");
        }
        assert!(NewNotice::person_from_cell("011 555 0142").is_err());
    }
}
