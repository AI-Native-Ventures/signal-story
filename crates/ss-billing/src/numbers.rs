use crate::BillingError;

/// `INV-000142`. `n` must be at least 1 (a gap-free sequence starts at 1); a
/// smaller value trips a `debug_assert!` and is a caller bug. Callers that take
/// `n` from outside should use [`try_invoice_number`], the checked entry point.
///
/// Six digits is a minimum width: from 1,000,000 the number grows to seven
/// digits (`INV-1000000`), it is never cut or wrapped.
pub fn invoice_number(n: i64) -> String {
    debug_assert!(n >= 1, "invoice numbers start at 1, got {n}");
    format!("INV-{n:06}")
}

/// `CN-000004`. Same rules as [`invoice_number`]: `n >= 1`, widens past six
/// digits, and [`try_credit_note_number`] is the checked entry point.
pub fn credit_note_number(n: i64) -> String {
    debug_assert!(n >= 1, "credit note numbers start at 1, got {n}");
    format!("CN-{n:06}")
}

/// Like [`invoice_number`] but refuses `n <= 0`.
pub fn try_invoice_number(n: i64) -> Result<String, BillingError> {
    if n < 1 {
        return Err(BillingError::NumberBelowOne);
    }
    Ok(invoice_number(n))
}

/// Like [`credit_note_number`] but refuses `n <= 0`.
pub fn try_credit_note_number(n: i64) -> Result<String, BillingError> {
    if n < 1 {
        return Err(BillingError::NumberBelowOne);
    }
    Ok(credit_note_number(n))
}
