use thiserror::Error;

/// Everything this crate can refuse. Money is never guessed: a bad input is an
/// error, not a silently clamped number.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BillingError {
    #[error("invalid billing rules: {0}")]
    InvalidRules(&'static str),
    #[error("a quote needs at least one item")]
    NoItems,
    #[error("item {code} has a negative monthly price")]
    NegativeItemPrice { code: String },
    #[error("credit {id} is negative")]
    NegativeCredit { id: String },
    #[error("the amount due is negative")]
    NegativeDue,
    #[error("a price is negative")]
    NegativePrice,
    #[error("the new price is not higher than the old one, and downgrades are not supported")]
    NotAnUpgrade,
    #[error("a document number starts at 1")]
    NumberBelowOne,
    #[error("the amount does not fit in whole cents")]
    Overflow,
    #[error("the date is outside the supported calendar range")]
    DateOutOfRange,
}
