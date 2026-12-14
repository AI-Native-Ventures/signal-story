//! Signal Story rules that are pure functions: no I/O, no clock reads, no database.

/// The Clock every calendar rule reads, with the test clock offset.
pub mod clock;
/// Failed-payment ladder (retry, call, pause, take down) as a pure function of dates and counts.
pub mod dunning;
/// Fit score rules (port of Colony's outreachFitScore.ts).
pub mod fit;
/// Mac job queue types: job types, typed inputs, retry states and the daily cap.
pub mod jobs;
/// Cancel and hand-over rules: end of cycle, take-down moment, address move due date, hand-over done.
pub mod leaving;
/// The number filter: no owner phone number reaches an entrepreneur.
pub mod number_filter;
/// Phase 2 runtime: the job lease, test mode and test clock keys, and the Johannesburg day.
pub mod p2_runtime;
/// Phase 3 settings: the preview to payment rules as typed keys (prices, billing cycle, sign-in, previews, takeover).
pub mod p3_settings;
/// Phase 4 settings: the add-on price keys first (the rest of Phase 4's keys land here).
pub mod p4_settings;
/// Phase 6 (running lean): typed settings for budgets, failures, trust, browser and stand-in.
pub mod p6;
pub mod pacing;
pub mod replies;
/// The three admin roles, the nine permissions and which role holds which.
pub mod roles;
/// Typed admin settings: the registry of keys, their kinds, ranges and defaults.
pub mod settings;
/// Phase 2 (getting clients) settings: sending, messages, discovery, pipeline, jobs, test mode.
pub mod settings_p2;
/// Phase 5 (entrepreneurs) settings, chained into the one registry in `settings`.
pub mod settings_p5;
/// Pipeline stage machine: which stage moves are allowed, move-on percent and stuck cards.
pub mod stage;
/// Test mode: whether an effect runs or is simulated.
pub mod testmode;
