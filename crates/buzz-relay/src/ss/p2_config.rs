//! Phase 2 settings read from the environment: where the Outscraper and Logo.dev checks and the logo
//! proxy send their calls. Both default to the real services; a test or a canary stub moves them with
//! an environment variable. A value that is not an https address (or an http address on this
//! computer) is refused and the calls fail closed ([`super::connections::probe::valid_base`]).

use super::connections::probe;

/// `SS_OUTSCRAPER_API_BASE`: where Outscraper's account calls go.
pub const OUTSCRAPER_BASE_VAR: &str = "SS_OUTSCRAPER_API_BASE";
/// Outscraper's API address (documented at docs.outscraper.com, `/profile/balance`).
pub const OUTSCRAPER_DEFAULT_BASE: &str = "https://api.outscraper.com";
/// `SS_LOGO_DEV_BASE`: where logo requests go.
pub const LOGO_DEV_BASE_VAR: &str = "SS_LOGO_DEV_BASE";
/// Logo.dev's image address.
pub const LOGO_DEV_DEFAULT_BASE: &str = "https://img.logo.dev";

/// The Outscraper base from the environment: the default when unset, `None` (refuse) when invalid.
pub fn outscraper_base() -> Option<String> {
    probe::base_from_env(OUTSCRAPER_BASE_VAR, OUTSCRAPER_DEFAULT_BASE)
}

/// The Logo.dev base from the environment: the default when unset, `None` (refuse) when invalid.
pub fn logo_dev_base() -> Option<String> {
    probe::base_from_env(LOGO_DEV_BASE_VAR, LOGO_DEV_DEFAULT_BASE)
}

/// `SS_DISCOVERY_MONTHLY_RESULTS`: the most results one month may buy through the Signal Story
/// discovery proxy. Mirrors Colony's Discovery default when unset.
pub const DISCOVERY_MONTHLY_CAP_VAR: &str = "SS_DISCOVERY_MONTHLY_RESULTS";
/// The default monthly cap (the same 2,000 Colony's proxy uses).
pub const DISCOVERY_MONTHLY_CAP_DEFAULT: i32 = 2000;

/// The monthly discovery cap from the environment: the default when unset or unparsable.
pub fn discovery_monthly_cap() -> i32 {
    std::env::var(DISCOVERY_MONTHLY_CAP_VAR)
        .ok()
        .and_then(|v| v.trim().parse::<i32>().ok())
        .filter(|cap| *cap > 0)
        .unwrap_or(DISCOVERY_MONTHLY_CAP_DEFAULT)
}
