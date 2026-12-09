//! Signal Story money math. Pure Rust: no database, no network, no clock.
//!
//! This crate is the one place billing-cycle math lives. Callers pass the date
//! in (see [`johannesburg_date`] for turning an instant into the business date)
//! and every amount is whole cents in `i64`.

mod credits;
mod cycle;
mod error;
mod numbers;
mod part_month;
mod rules;

pub use credits::{apply_credits, Applied, Credit, CreditUse};
pub use cycle::{cycle_containing, johannesburg_date, next_charge_on, Cycle};
pub use error::BillingError;
pub use numbers::{credit_note_number, invoice_number, try_credit_note_number, try_invoice_number};
pub use part_month::{quote, round_half_up, LineKind, Quote, QuoteLine};
pub use rules::{BillingRules, Item};
