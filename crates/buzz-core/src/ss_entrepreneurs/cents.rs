//! Money helpers. Whole cents in `i64`, explicit rounding, no floating point.

/// `a / b` rounded half up, in whole units.
///
/// "Half up" here means a tie rounds away from zero, so a refund line is always the exact
/// negation of the line it reverses (`div_half_up(-a, b) == -div_half_up(a, b)`).
/// A zero divisor returns 0 (a pure function never panics). Intermediate math is `i128`, so
/// no `i64` input can overflow it; a result outside `i64` saturates.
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
    let negative = (a < 0) != (b < 0);
    let (num, den) = (a.unsigned_abs(), b.unsigned_abs());
    let mut quotient = num / den;
    if (num % den) * 2 >= den {
        quotient += 1;
    }
    let signed = i128::try_from(quotient).unwrap_or(i128::MAX);
    if negative {
        -signed
    } else {
        signed
    }
}

fn saturate(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
}
