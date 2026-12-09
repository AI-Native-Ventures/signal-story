use crate::BillingError;

/// `INV-000142`. Six digits is a minimum width: from 1,000,000 the number grows
/// to seven digits (`INV-1000000`), it is never cut or wrapped. Negative input
/// is meaningless for a sequence; use [`try_invoice_number`] to refuse it.
pub fn invoice_number(n: i64) -> String {
    format!("INV-{n:06}")
}

/// `CN-000004`. Same width rules as [`invoice_number`].
pub fn credit_note_number(n: i64) -> String {
    format!("CN-{n:06}")
}

/// Like [`invoice_number`] but refuses a negative number.
pub fn try_invoice_number(n: i64) -> Result<String, BillingError> {
    if n < 0 {
        return Err(BillingError::NegativeNumber);
    }
    Ok(invoice_number(n))
}

/// Like [`credit_note_number`] but refuses a negative number.
pub fn try_credit_note_number(n: i64) -> Result<String, BillingError> {
    if n < 0 {
        return Err(BillingError::NegativeNumber);
    }
    Ok(credit_note_number(n))
}
