//! Johannesburg wall clock helpers. All notice rules are in local time.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

/// The only time zone Signal Story shows or reasons in.
pub const JOHANNESBURG: Tz = chrono_tz::Africa::Johannesburg;

/// The Johannesburg wall clock reading of an instant.
pub fn local(at: DateTime<Utc>) -> NaiveDateTime {
    at.with_timezone(&JOHANNESBURG).naive_local()
}

/// The Johannesburg calendar date of an instant.
pub fn local_date(at: DateTime<Utc>) -> NaiveDate {
    local(at).date()
}

/// The instant at which Johannesburg shows `date` at `time`.
///
/// Johannesburg has no daylight saving, so the wall clock reading is never
/// skipped or repeated. The retry and the fixed-offset fallback only keep this
/// function total if that changes; the test `at_local_never_needs_its_fallbacks`
/// proves they are not reached today, so they cannot hide a bad input.
pub fn at_local(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let wanted = date.and_time(time);
    let mut probe = wanted;
    for _ in 0..4 {
        match JOHANNESBURG.from_local_datetime(&probe) {
            chrono::LocalResult::Single(t) | chrono::LocalResult::Ambiguous(t, _) => {
                return t.with_timezone(&Utc);
            }
            chrono::LocalResult::None => probe += Duration::hours(1),
        }
    }
    // Last resort: the fixed +02:00 offset Johannesburg has used since 1944.
    Utc.from_utc_datetime(&(wanted - Duration::hours(2)))
}

/// True when the Johannesburg time of day is inside the quiet window
/// `[from, to)`. The window may wrap midnight (18:00 to 08:00). Equal bounds
/// mean there is no quiet window.
pub fn in_quiet_hours(at: DateTime<Utc>, from: NaiveTime, to: NaiveTime) -> bool {
    let t = local(at).time();
    if from == to {
        false
    } else if from < to {
        from <= t && t < to
    } else {
        t >= from || t < to
    }
}

/// The next time the quiet window ends (`to`) strictly after `at`.
pub fn next_quiet_end(at: DateTime<Utc>, to: NaiveTime) -> DateTime<Utc> {
    let today = at_local(local_date(at), to);
    if today > at {
        today
    } else {
        tomorrow_at(at, to)
    }
}

/// `to` on the Johannesburg day after `at`.
pub fn tomorrow_at(at: DateTime<Utc>, to: NaiveTime) -> DateTime<Utc> {
    let today = local_date(at);
    at_local(today.succ_opt().unwrap_or(today), to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().expect("test instant")
    }
    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).expect("test time")
    }
    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("test date")
    }

    #[test]
    fn day_boundary_is_johannesburg_not_utc() {
        let at = utc("2026-12-08T23:30:00Z");
        assert_eq!(local_date(at), date(2026, 12, 9));
        assert_eq!(local(at).time(), t(1, 30));
        // Just before the boundary it is still the 8th.
        assert_eq!(local_date(utc("2026-12-08T21:59:00Z")), date(2026, 12, 8));
        assert_eq!(local_date(utc("2026-12-08T22:00:00Z")), date(2026, 12, 9));
    }

    #[test]
    fn at_local_never_needs_its_fallbacks() {
        // The retry and fixed-offset fallbacks in at_local are for a future
        // zone rule change. Prove they are not reached today: every half hour
        // of 2026 and 2027 maps to an instant that reads back as the same wall
        // clock time.
        let mut d = date(2026, 1, 1);
        while d < date(2028, 1, 1) {
            for h in 0..24 {
                for m in [0, 30] {
                    let want = d.and_time(t(h, m));
                    let got = local(at_local(d, t(h, m)));
                    assert_eq!(got, want, "{want}");
                }
            }
            d = d.succ_opt().expect("date in range");
        }
    }

    #[test]
    fn at_local_round_trips() {
        assert_eq!(
            at_local(date(2026, 12, 9), t(8, 0)),
            utc("2026-12-09T06:00:00Z")
        );
        let at = utc("2026-12-09T13:17:00Z");
        let l = local(at);
        assert_eq!(at_local(l.date(), l.time()), at);
    }

    #[test]
    fn quiet_window_wrapping_midnight() {
        let (from, to) = (t(18, 0), t(8, 0));
        // 07:59 JHB is 05:59Z, 08:00 is 06:00Z, 17:59 is 15:59Z, 18:00 is 16:00Z.
        assert!(in_quiet_hours(utc("2026-12-09T05:59:00Z"), from, to));
        assert!(!in_quiet_hours(utc("2026-12-09T06:00:00Z"), from, to));
        assert!(!in_quiet_hours(utc("2026-12-09T15:59:00Z"), from, to));
        assert!(in_quiet_hours(utc("2026-12-09T16:00:00Z"), from, to));
        // 23:00 and 00:00 JHB.
        assert!(in_quiet_hours(utc("2026-12-09T21:00:00Z"), from, to));
        assert!(in_quiet_hours(utc("2026-12-09T22:00:00Z"), from, to));
    }

    #[test]
    fn quiet_window_not_wrapping_and_empty() {
        // 12:00 to 14:00 JHB is 10:00Z to 12:00Z.
        let (from, to) = (t(12, 0), t(14, 0));
        assert!(!in_quiet_hours(utc("2026-12-09T09:59:00Z"), from, to));
        assert!(in_quiet_hours(utc("2026-12-09T10:00:00Z"), from, to));
        assert!(!in_quiet_hours(utc("2026-12-09T12:00:00Z"), from, to));
        // Equal bounds: no quiet window at all.
        assert!(!in_quiet_hours(
            utc("2026-12-09T10:00:00Z"),
            t(8, 0),
            t(8, 0)
        ));
    }

    #[test]
    fn next_quiet_end_picks_today_or_tomorrow() {
        let to = t(8, 0);
        // 07:59 JHB: today 08:00.
        assert_eq!(
            next_quiet_end(utc("2026-12-09T05:59:00Z"), to),
            utc("2026-12-09T06:00:00Z")
        );
        // 18:00 JHB: tomorrow 08:00.
        assert_eq!(
            next_quiet_end(utc("2026-12-09T16:00:00Z"), to),
            utc("2026-12-10T06:00:00Z")
        );
        // Exactly 08:00 is not strictly after: the next day.
        assert_eq!(
            next_quiet_end(utc("2026-12-09T06:00:00Z"), to),
            utc("2026-12-10T06:00:00Z")
        );
        // 01:30 JHB on the 9th (23:30Z on the 8th): 08:00 on the 9th.
        assert_eq!(
            next_quiet_end(utc("2026-12-08T23:30:00Z"), to),
            utc("2026-12-09T06:00:00Z")
        );
    }

    #[test]
    fn tomorrow_at_uses_the_johannesburg_day() {
        // 23:30Z on the 8th is the 9th in Johannesburg, so tomorrow is the 10th.
        assert_eq!(
            tomorrow_at(utc("2026-12-08T23:30:00Z"), t(8, 0)),
            utc("2026-12-10T06:00:00Z")
        );
        assert_eq!(
            tomorrow_at(utc("2026-12-09T10:00:00Z"), t(8, 0)),
            utc("2026-12-10T06:00:00Z")
        );
    }
}
