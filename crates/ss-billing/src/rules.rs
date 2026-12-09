use serde::Serialize;

use crate::BillingError;

/// The settings that drive every billing calculation. Fields are private so a
/// value that exists is always valid; build one with [`BillingRules::new`] or
/// take [`BillingRules::standard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BillingRules {
    cycle_day: u32,
    month_days: u32,
    round_to_cents: i64,
    merge_next_cycle_if_days_left_at_most: u32,
}

impl BillingRules {
    /// `cycle_day` must be 1 to 28 so every month has it. `month_days` and
    /// `round_to_cents` must be at least 1.
    pub fn new(
        cycle_day: u32,
        month_days: u32,
        round_to_cents: i64,
        merge_next_cycle_if_days_left_at_most: u32,
    ) -> Result<Self, BillingError> {
        if !(1..=28).contains(&cycle_day) {
            return Err(BillingError::InvalidRules("cycle_day must be 1 to 28"));
        }
        if month_days == 0 {
            return Err(BillingError::InvalidRules("month_days must be at least 1"));
        }
        if round_to_cents < 1 {
            return Err(BillingError::InvalidRules(
                "round_to_cents must be at least 1",
            ));
        }
        Ok(Self {
            cycle_day,
            month_days,
            round_to_cents,
            merge_next_cycle_if_days_left_at_most,
        })
    }

    /// The shipped rules: cycle ends on the 25th, 30 day month, whole rand,
    /// a join with one day or fewer left also pays the next cycle.
    pub fn standard() -> Self {
        Self {
            cycle_day: 25,
            month_days: 30,
            round_to_cents: 100,
            merge_next_cycle_if_days_left_at_most: 1,
        }
    }

    pub fn cycle_day(&self) -> u32 {
        self.cycle_day
    }
    pub fn month_days(&self) -> u32 {
        self.month_days
    }
    pub fn round_to_cents(&self) -> i64 {
        self.round_to_cents
    }
    pub fn merge_next_cycle_if_days_left_at_most(&self) -> u32 {
        self.merge_next_cycle_if_days_left_at_most
    }
}

impl Default for BillingRules {
    fn default() -> Self {
        Self::standard()
    }
}

/// One thing the owner pays for each month (a plan or an add-on).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub code: String,
    pub monthly_cents: i64,
}

impl Item {
    pub fn new(code: impl Into<String>, monthly_cents: i64) -> Self {
        Self {
            code: code.into(),
            monthly_cents,
        }
    }
}
