//! Send pacing inside the Africa/Johannesburg window.
//!
//! `plan` is a pure function: the caller passes `now` (read from the Clock, never the system
//! clock) and a seed, and gets the same times back every time. Calendar rules use the
//! Africa/Johannesburg zone, never the server's zone.

use chrono::{DateTime, Days, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Africa::Johannesburg;

/// The daily send window, as Johannesburg wall-clock times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// First moment a send may go out (inclusive).
    pub start: NaiveTime,
    /// Sends stay strictly before this moment.
    pub end: NaiveTime,
}

impl Window {
    /// The standard window: 08:00 to 18:00 Johannesburg.
    pub fn working_day() -> Self {
        Self {
            start: NaiveTime::from_hms_opt(8, 0, 0).unwrap_or(NaiveTime::MIN),
            end: NaiveTime::from_hms_opt(18, 0, 0).unwrap_or(NaiveTime::MIN),
        }
    }
}

/// SplitMix64: a tiny deterministic generator, so a plan is repeatable from its seed.
fn next_random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A random gap in `lo..=hi` seconds.
fn draw_gap(state: &mut u64, lo: i64, hi: i64) -> chrono::Duration {
    let span = u64::try_from(hi - lo).unwrap_or(0).saturating_add(1);
    let offset = i64::try_from(next_random(state) % span).unwrap_or(0);
    chrono::Duration::seconds(lo + offset)
}

/// The UTC moment of a Johannesburg wall-clock time on `date`.
fn at_local(date: NaiveDate, time: NaiveTime) -> Option<DateTime<Utc>> {
    Johannesburg
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|local| local.with_timezone(&Utc))
}

/// Plan `n` send times, one per item, in order.
///
/// - The first item goes at the window start when `now` is at or before it, one random gap
///   after `now` when `now` is inside the window, and at the next day's start when `now` is
///   at or past the end.
/// - Each later item goes one random gap (`gap` seconds, both ends included) after the
///   previous one. An item that would land at or after the window end, or that would be the
///   `cap`-plus-first send of the day, moves to the next day's window start instead.
/// - `already_sent_today` counts sends already made on the Johannesburg day of `now`.
/// - Every returned time is inside the window. Bad input (`n` or `cap` zero, an empty window)
///   returns nothing.
pub fn plan(
    now: DateTime<Utc>,
    window: Window,
    gap: (i64, i64),
    already_sent_today: u32,
    cap: u32,
    n: usize,
    seed: u64,
) -> Vec<DateTime<Utc>> {
    if n == 0 || cap == 0 || window.start >= window.end {
        return Vec::new();
    }
    let (lo, hi) = (gap.0.min(gap.1).max(0), gap.0.max(gap.1).max(0));
    let mut rng = seed;
    let mut date = now.with_timezone(&Johannesburg).date_naive();
    let mut sent = already_sent_today;
    let Some(first_start) = at_local(date, window.start) else {
        return Vec::new();
    };
    let mut candidate = if now <= first_start {
        first_start
    } else {
        now + draw_gap(&mut rng, lo, hi)
    };
    let mut times = Vec::with_capacity(n);
    while times.len() < n {
        let (Some(day_start), Some(day_end)) =
            (at_local(date, window.start), at_local(date, window.end))
        else {
            break;
        };
        if sent >= cap || candidate >= day_end {
            let Some(next) = date.checked_add_days(Days::new(1)) else {
                break;
            };
            date = next;
            sent = 0;
            candidate = at_local(date, window.start).unwrap_or(day_end);
            continue;
        }
        candidate = candidate.max(day_start);
        times.push(candidate);
        sent += 1;
        candidate += draw_gap(&mut rng, lo, hi);
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone, Timelike};
    use chrono_tz::Africa::Johannesburg;

    fn win() -> Window {
        Window {
            start: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
            end: NaiveTime::from_hms_opt(18, 0, 0).unwrap(),
        }
    }

    fn utc(day: u32, h: u32, m: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, h, m, s).unwrap()
    }

    fn local_secs(t: DateTime<Utc>) -> u32 {
        t.with_timezone(&Johannesburg)
            .time()
            .num_seconds_from_midnight()
    }

    fn local_day(t: DateTime<Utc>) -> chrono::NaiveDate {
        t.with_timezone(&Johannesburg).date_naive()
    }

    #[test]
    fn thirty_offers_fit_the_window() {
        let start = utc(10, 6, 0, 0);
        let times = plan(start, win(), (180, 360), 0, 500, 30, 7);
        assert_eq!(times.len(), 30);
        assert_eq!(times[0], start, "08:00 local is the window start");
        for pair in times.windows(2) {
            let gap = (pair[1] - pair[0]).num_seconds();
            assert!((180..=360).contains(&gap), "gap {gap} out of range");
        }
        let last = *times.last().unwrap();
        assert!(
            last < utc(10, 16, 0, 0),
            "last send must be before 18:00 local"
        );
    }

    #[test]
    fn nothing_after_the_window() {
        let start = utc(10, 6, 0, 0);
        let times = plan(start, win(), (180, 360), 0, 500, 200, 11);
        assert_eq!(times.len(), 200);
        let mut day_changes = 0;
        for t in &times {
            let s = local_secs(*t);
            assert!(
                (8 * 3600..18 * 3600).contains(&s),
                "{t} is outside 08:00 to 18:00 local"
            );
        }
        for pair in times.windows(2) {
            assert!(pair[1] > pair[0]);
            if local_day(pair[1]) != local_day(pair[0]) {
                day_changes += 1;
                assert_eq!(
                    local_secs(pair[1]),
                    8 * 3600,
                    "a new day starts at 08:00 exactly"
                );
            } else {
                let gap = (pair[1] - pair[0]).num_seconds();
                assert!((180..=360).contains(&gap));
            }
        }
        assert!(day_changes >= 1, "200 items cannot fit one window");
    }

    #[test]
    fn late_start_rolls_to_next_day() {
        // 17:59:00 local is 15:59:00Z.
        let times = plan(utc(10, 15, 59, 0), win(), (180, 360), 0, 500, 5, 3);
        assert_eq!(times.len(), 5);
        assert_eq!(times[0], utc(11, 6, 0, 0), "starts next day 08:00 local");
        for pair in times.windows(2) {
            let gap = (pair[1] - pair[0]).num_seconds();
            assert!((180..=360).contains(&gap));
        }
    }

    #[test]
    fn before_the_window_starts_at_window_start() {
        let times = plan(utc(10, 3, 0, 0), win(), (180, 360), 0, 500, 2, 1);
        assert_eq!(times[0], utc(10, 6, 0, 0));
    }

    #[test]
    fn inside_the_window_waits_one_gap_from_now() {
        let now = utc(10, 8, 0, 0);
        let times = plan(now, win(), (180, 360), 0, 500, 3, 1);
        let first = (times[0] - now).num_seconds();
        assert!((180..=360).contains(&first));
    }

    #[test]
    fn cap_rolls_the_rest_to_the_next_day() {
        let now = utc(10, 6, 0, 0);
        let times = plan(now, win(), (180, 360), 28, 30, 5, 5);
        assert_eq!(times.len(), 5);
        // Two fit today, the remaining three start the next day at 08:00.
        assert_eq!(times[0], now);
        assert!(times[1] < utc(10, 16, 0, 0));
        assert_eq!(times[2], utc(11, 6, 0, 0));
        assert!(times[4] - times[2] <= Duration::seconds(720));
    }

    #[test]
    fn cap_already_used_starts_next_day() {
        let times = plan(utc(10, 9, 0, 0), win(), (180, 360), 30, 30, 2, 5);
        assert_eq!(times[0], utc(11, 6, 0, 0));
    }

    #[test]
    fn same_seed_same_plan_and_degenerate_inputs_are_empty() {
        let now = utc(10, 6, 0, 0);
        assert_eq!(
            plan(now, win(), (180, 360), 0, 500, 20, 9),
            plan(now, win(), (180, 360), 0, 500, 20, 9)
        );
        assert_ne!(
            plan(now, win(), (180, 360), 0, 500, 20, 9),
            plan(now, win(), (180, 360), 0, 500, 20, 10)
        );
        assert!(plan(now, win(), (180, 360), 0, 0, 5, 1).is_empty());
        assert!(plan(now, win(), (180, 360), 0, 500, 0, 1).is_empty());
        let bad = Window {
            start: win().end,
            end: win().start,
        };
        assert!(plan(now, bad, (180, 360), 0, 500, 5, 1).is_empty());
    }

    #[test]
    fn swapped_or_zero_gaps_still_plan() {
        let times = plan(utc(10, 6, 0, 0), win(), (360, 180), 0, 500, 10, 2);
        for pair in times.windows(2) {
            let gap = (pair[1] - pair[0]).num_seconds();
            assert!((180..=360).contains(&gap));
        }
        let times = plan(utc(10, 6, 0, 0), win(), (0, 0), 0, 500, 10, 2);
        assert_eq!(times.len(), 10);
    }
}
