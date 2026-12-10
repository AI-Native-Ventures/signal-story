use serde::Serialize;

use crate::BillingError;

/// A credit balance the business holds. `apply_credits` cannot check age, so
/// callers MUST pass credits oldest first (read them ordered by creation, then id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Credit {
    pub id: String,
    pub cents: i64,
}

impl Credit {
    pub fn new(id: impl Into<String>, cents: i64) -> Self {
        Self {
            id: id.into(),
            cents,
        }
    }
}

/// What one credit gave up and what it still holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreditUse {
    pub id: String,
    pub used_cents: i64,
    pub left_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Applied {
    /// What is still to be paid. Never below zero.
    pub charged_cents: i64,
    /// Total taken from credits.
    pub credit_used_cents: i64,
    /// Only credits that gave up something, in the order given.
    pub uses: Vec<CreditUse>,
}

/// One credit against one amount due: `(to_charge, credit_left)`. The charge
/// never goes below zero and any extra credit carries over. A negative amount
/// or credit is an error.
pub fn apply_credit(due_cents: i64, credit_cents: i64) -> Result<(i64, i64), BillingError> {
    let applied = apply_credits(due_cents, &[Credit::new("credit", credit_cents)])?;
    Ok((
        applied.charged_cents,
        credit_cents - applied.credit_used_cents,
    ))
}

/// Take `credits` off `due_cents` in the order given: the caller must pass them
/// oldest first, this function does not sort or check. The charge never goes below
/// zero and a credit never gives up more than it holds. A negative credit
/// anywhere in the list, or a negative amount due, is an error.
pub fn apply_credits(due_cents: i64, credits: &[Credit]) -> Result<Applied, BillingError> {
    if due_cents < 0 {
        return Err(BillingError::NegativeDue);
    }
    if let Some(bad) = credits.iter().find(|c| c.cents < 0) {
        return Err(BillingError::NegativeCredit { id: bad.id.clone() });
    }
    let mut still_due = due_cents;
    let mut uses = Vec::new();
    for credit in credits {
        if still_due == 0 {
            break;
        }
        let used = credit.cents.min(still_due);
        if used == 0 {
            continue;
        }
        still_due -= used;
        uses.push(CreditUse {
            id: credit.id.clone(),
            used_cents: used,
            left_cents: credit.cents - used,
        });
    }
    Ok(Applied {
        charged_cents: still_due,
        credit_used_cents: due_cents - still_due,
        uses,
    })
}
