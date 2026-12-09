//! Money helpers. Whole cents in `i64`, explicit rounding, no floating point.

/// `a / b` rounded to the nearest whole unit, halves going up.
///
/// Same definition as `ss-billing`'s `round_half_up` (floor of `a / b + 1/2`, exact integer
/// math), copied here on purpose: "up" means toward positive infinity. A tie rounds up
/// (`5 / 2 = 3`, `-5 / 2 = -2`, `-7 / 2 = -3`), so a negative line is NOT always the exact
/// negation of the positive one (`div_half_up(-5, 2) == -2` but `div_half_up(5, 2) == 3`).
/// Reversing rows must therefore negate the stored cents, never recompute them from negated
/// inputs. A zero divisor returns 0 (a pure function never panics). Intermediate math is
/// `i128`; a result outside `i64` saturates.
pub fn div_half_up(a: i64, b: i64) -> i64 {
    saturate(div_half_up_wide(i128::from(a), i128::from(b)))
}

/// `base` cents times `bps` basis points (10,000 bps is 100%), rounded half up once.
pub fn pct_bps(base: i64, bps: u32) -> i64 {
    saturate(div_half_up_wide(i128::from(base) * i128::from(bps), 10_000))
}

/// The same rounding as [`div_half_up`] over `i128`, for sums that may pass `i64` midway.
pub fn div_half_up_wide(a: i128, b: i128) -> i128 {
    if b == 0 {
        return 0;
    }
    // Make the divisor positive; the quotient is unchanged.
    let (num, den) = if b < 0 {
        (a.saturating_neg(), b.saturating_neg())
    } else {
        (a, b)
    };
    // floor((2 * num + den) / (2 * den)) is num / den rounded half up.
    num.saturating_mul(2)
        .saturating_add(den)
        .div_euclid(den.saturating_mul(2))
}

fn saturate(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}
