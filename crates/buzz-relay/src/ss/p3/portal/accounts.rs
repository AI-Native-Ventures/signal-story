//! Client accounts: one per business that has a preview.
//!
//! - [`create_for_preview`] makes the account when a preview exists (status `preview_only`) and its
//!   custodial key with it, in one transaction. It is idempotent on the business: a second call
//!   returns the account that is there.
//! - [`activate`] makes it `active` on the first paid payment. A sign-in code goes only to an
//!   active account.
//! - [`find_active_by_cell`] is the sign-in lookup.
//!
//! The number is the account's identity, written as WhatsApp digits (`27825550142`), the spelling
//! `ss_stop_list` and `ss_notices` use. [`wa_id_of`] turns anything a person types (`082 555 0142`,
//! `+27 82 555 0142`) into it, so every spelling opens the same account.
//!
//! # Cost shape
//!
//! Every statement is one unique-index probe or one primary-key write (`ss_client_accounts_wa_id_idx`,
//! `ss_client_accounts_business_idx`); creating an account adds one insert into `ss_portal_keys`.
//! Nothing here scans a table, whatever the number of accounts.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use ss_notices::normalise_za_cell;
use uuid::Uuid;

use super::custodial::{self, CustodialError};

/// One client account.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Account {
    /// The account.
    pub id: Uuid,
    /// The business it belongs to.
    pub business_id: Uuid,
    /// The number, as WhatsApp digits.
    pub wa_id: String,
    /// `preview_only` or `active`.
    pub status: String,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it became active.
    pub activated_at: Option<DateTime<Utc>>,
    /// When the owner first signed in.
    pub signed_in_at: Option<DateTime<Utc>>,
    /// When the preview links were revoked because of that sign-in.
    pub previews_revoked_at: Option<DateTime<Utc>>,
}

impl Account {
    /// Whether the owner has paid: only then may a code be sent.
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }
}

/// The columns [`Account`] reads.
const COLUMNS: &str =
    "id, business_id, wa_id, status, created_at, activated_at, signed_in_at, previews_revoked_at";

/// Why an account could not be made or changed.
#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    /// The number is not a South African cell number.
    #[error("the number is not a South African cell number")]
    BadNumber,
    /// Another business already has an account on this number.
    #[error("another account already uses this number")]
    NumberInUse,
    /// The custodial key could not be made.
    #[error(transparent)]
    Key(#[from] CustodialError),
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// A typed number as WhatsApp digits: `082 555 0142` and `+27825550142` are both `27825550142`.
/// `None` for anything that is not a South African cell number.
pub fn wa_id_of(cell: &str) -> Option<String> {
    normalise_za_cell(cell)
        .ok()
        .map(|plus| plus.trim_start_matches('+').to_owned())
}

/// Make the account for a business that has a preview, with its custodial key. Idempotent: if the
/// business already has an account, that account is returned and nothing is written.
pub async fn create_for_preview(
    pool: &PgPool,
    kek: &[u8; 32],
    business_id: Uuid,
    cell: &str,
    now: DateTime<Utc>,
) -> Result<Account, AccountError> {
    let wa_id = wa_id_of(cell).ok_or(AccountError::BadNumber)?;
    let id = Uuid::new_v4();
    let key = custodial::generate(kek, id)?;
    let mut tx = pool.begin().await?;
    let inserted: Result<Option<Account>, sqlx::Error> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO ss_client_accounts (id, business_id, wa_id, status, created_at) \
         VALUES ($1, $2, $3, 'preview_only', $4) \
         ON CONFLICT (business_id) DO NOTHING \
         RETURNING {COLUMNS}"
        )))
        .bind(id)
        .bind(business_id)
        .bind(&wa_id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await;
    let inserted = match inserted {
        Ok(row) => row,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(AccountError::NumberInUse)
        }
        Err(e) => return Err(e.into()),
    };
    let Some(account) = inserted else {
        tx.rollback().await?;
        return find_by_business(pool, business_id)
            .await?
            .ok_or(AccountError::Database(sqlx::Error::RowNotFound));
    };
    sqlx::query(
        "INSERT INTO ss_portal_keys (account_id, public_key, sealed_nsec, kek_id, created_at) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(account.id)
    .bind(&key.public_key)
    .bind(&key.sealed_nsec)
    .bind(&key.kek_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(account)
}

/// Make the business's account active (the first paid payment). Idempotent: the first activation
/// time is kept. `None` when the business has no account.
pub async fn activate(
    pool: &PgPool,
    business_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ss_client_accounts \
            SET status = 'active', activated_at = COALESCE(activated_at, $2) \
          WHERE business_id = $1 \
          RETURNING {COLUMNS}"
    )))
    .bind(business_id)
    .bind(now)
    .fetch_optional(pool)
    .await
}

/// The business's account, if it has one.
pub async fn find_by_business(
    pool: &PgPool,
    business_id: Uuid,
) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM ss_client_accounts WHERE business_id = $1"
    )))
    .bind(business_id)
    .fetch_optional(pool)
    .await
}

/// The active account on this number (WhatsApp digits), if any. A `preview_only` account is not
/// returned: it has not paid, so no code is sent to it.
pub async fn find_active_by_cell(
    pool: &PgPool,
    wa_id: &str,
) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COLUMNS} FROM ss_client_accounts WHERE wa_id = $1 AND status = 'active'"
    )))
    .bind(wa_id)
    .fetch_optional(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_write_a_number_is_one_account() {
        for typed in [
            "082 555 0142",
            "0825550142",
            "+27825550142",
            "+27 82 555 0142",
            "27825550142",
            "0027 82 555 0142",
            " (082) 555-0142 ",
        ] {
            assert_eq!(wa_id_of(typed).as_deref(), Some("27825550142"), "{typed}");
        }
        for bad in ["", "abc", "0115550142", "+44 7700 900123", "12345"] {
            assert_eq!(wa_id_of(bad), None, "{bad}");
        }
    }
}
