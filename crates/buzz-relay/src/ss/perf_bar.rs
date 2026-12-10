//! Time limits for tests that run against Postgres (ruling R191).
//!
//! A time limit in a Postgres test is a real requirement on a quiet machine and noise on a loaded
//! shared CI runner. `time_bar_ms` keeps the limit exactly as written locally and gives it a fixed
//! allowance on CI, so that only an order-of-magnitude regression fails there.
//!
//! Plan-shape and buffer checks (the index named, no sequential scan, no sort) never go through
//! this module: they are deterministic and stay strict everywhere. Only wall or server time does.

/// How much longer a time limit may be on CI.
const CI_FACTOR: f64 = 5.0;

/// The effective time limit in milliseconds: `local_bar_ms` locally, `local_bar_ms * 5` when the
/// `CI` environment variable is set (GitHub Actions sets `CI=true`). `SS_PERF_STRICT=1` keeps the
/// local limit even on CI.
pub(crate) fn time_bar_ms(local_bar_ms: f64) -> f64 {
    bar_with(
        local_bar_ms,
        std::env::var("CI").ok().as_deref(),
        std::env::var("SS_PERF_STRICT").ok().as_deref(),
    )
}

/// `time_bar_ms` with the two environment values passed in, so tests need not change the process
/// environment.
fn bar_with(local_bar_ms: f64, ci: Option<&str>, strict: Option<&str>) -> f64 {
    let on_ci = ci.is_some_and(|v| !v.is_empty());
    let strict = strict == Some("1");
    if on_ci && !strict {
        local_bar_ms * CI_FACTOR
    } else {
        local_bar_ms
    }
}

#[cfg(test)]
mod tests {
    use super::bar_with;

    #[test]
    fn local_runs_keep_the_bar_exactly() {
        assert_eq!(bar_with(30.0, None, None), 30.0);
        assert_eq!(bar_with(30.0, Some(""), None), 30.0);
    }

    #[test]
    fn ci_gets_five_times_the_bar() {
        assert_eq!(bar_with(30.0, Some("true"), None), 150.0);
        assert_eq!(bar_with(60_000.0, Some("true"), Some("0")), 300_000.0);
    }

    #[test]
    fn strict_keeps_the_bar_even_on_ci() {
        assert_eq!(bar_with(50.0, Some("true"), Some("1")), 50.0);
    }
}
