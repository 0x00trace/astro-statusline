//! Predictions from a single session update. Every result is checked to be a finite number in
//! range, since the inputs are whatever arrived on stdin.

/// The length of the 5-hour rate-limit window, in seconds.
pub const FIVE_HOURS: f64 = 5.0 * 3600.0;
/// The length of the 7-day rate-limit window, in seconds.
pub const SEVEN_DAYS: f64 = 7.0 * 86400.0;

/// The length of a spend limit's `period` that resets at `resets_at`, in seconds: a day, a week,
/// or the calendar month before `resets_at`, in UTC, from the same day and time of the month
/// before (or that month's last day, when it's shorter). `None` for any other period, or a
/// monthly `resets_at` before 1970 or from the year 5000.
pub fn period_length(period: &str, resets_at: f64) -> Option<f64> {
    match period {
        "daily" => Some(86400.0),
        "weekly" => Some(SEVEN_DAYS),
        "monthly" => {
            if !(0.0..95_617_584_000.0).contains(&resets_at) {
                return None;
            }
            // `as` rounds toward zero, and the range check keeps it in range.
            let seconds = resets_at as i64;
            let days = seconds / 86400;
            let (year, month, day) = civil_from_days(days);
            let (year, month) = if month == 1 {
                (year - 1, 12)
            } else {
                (year, month - 1)
            };
            let start = days_from_civil(year, month, day.min(days_in_month(year, month)));
            // The start is at the same time of day, so the length is in whole days.
            Some(((days - start) * 86400) as f64)
        }
        _ => None,
    }
}

/// The date `days` after 1970-01-01, as (year, month, day), for days not before it. From Howard
/// Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The days from 1970-01-01 to a date not before it. From Howard Hinnant's `days_from_civil`.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Too early in a window, a burst of use would project wildly, so pace waits for this share of it.
const MIN_ELAPSED_SHARE: f64 = 0.15;

/// How far back a fill rate looks, in seconds. Older samples describe a different pace of work,
/// and after this long idle there is no current pace to predict from.
const FILL_LOOKBACK: i64 = 15 * 60;

/// A fill rate needs samples at least this many seconds apart.
const MIN_FILL_SPAN: i64 = 60;

/// Where a rate limit is headed at the average pace since its window started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// The percentage used by the time the window resets.
    pub projected: f64,
    /// Seconds from now until 100%, when that comes before the reset. `0` once at or past it.
    pub eta: Option<f64>,
}

/// Seconds from `now` until `resets_at`, when that is within one `window` from now.
pub fn resets_in(resets_at: f64, now: i64, window: f64) -> Option<f64> {
    let left = resets_at - now as f64;
    (left > 0.0 && left <= window).then_some(left)
}

/// The percentage a rate limit would have used by `now` at the even pace that reaches 100% right
/// as it resets at `resets_at`: the share of the `window` gone so far. From 0 up to, not including,
/// 100. This takes the window to have started one `window` before it resets.
pub fn target(resets_at: f64, now: i64, window: f64) -> Option<f64> {
    let elapsed = window - resets_in(resets_at, now, window)?;
    Some(elapsed / window * 100.0)
}

/// The pace of a rate limit `used` percent through a `window` that resets at `resets_at`. This
/// takes the window to have started one `window` before it resets.
pub fn pace(used: f64, resets_at: f64, now: i64, window: f64) -> Option<Pace> {
    if !(used > 0.0 && used <= 1000.0) {
        return None;
    }
    let elapsed = window - resets_in(resets_at, now, window)?;
    if elapsed < window * MIN_ELAPSED_SHARE {
        return None;
    }
    let projected = used * window / elapsed;
    // Reaching 100% before the reset and projecting at least 100% are the same test, so an eta
    // appears exactly when the projection says the limit will be hit.
    let eta = if used >= 100.0 {
        Some(0.0)
    } else if projected >= 100.0 {
        Some(elapsed * (100.0 - used) / used)
    } else {
        None
    };
    projected.is_finite().then_some(Pace { projected, eta })
}

/// Seconds after the last of `samples` until its percentage reaches 100, at the rate it rose
/// across the latest unbroken stretch of the last `FILL_LOOKBACK` seconds before `now`. The
/// stretch ends at a missing value, a drop (such as a compaction), or a sample that isn't older
/// than the one after it. `samples` are `(seconds since the epoch, percentage)`, oldest first.
pub fn fill_eta(samples: &[(i64, Option<f64>)], now: i64) -> Option<f64> {
    let (&(last_t, last), earlier) = samples.split_last()?;
    let last = last.filter(|last| (0.0..100.0).contains(last))?;
    let since = now.checked_sub(FILL_LOOKBACK)?;
    if last_t < since || last_t > now {
        return None;
    }
    let mut first = (last_t, last);
    for &(t, value) in earlier.iter().rev() {
        match value {
            Some(value) if t < first.0 && t >= since && value <= first.1 => first = (t, value),
            _ => break,
        }
    }
    let (span, rise) = (last_t - first.0, last - first.1);
    if span < MIN_FILL_SPAN || rise <= 0.0 {
        return None;
    }
    let eta = (100.0 - last) / (rise / span as f64);
    eta.is_finite().then_some(eta)
}

/// Dollars per hour over the session so far, idle time included.
pub fn cost_rate(usd: f64, duration_ms: f64) -> Option<f64> {
    if !(usd >= 0.0 && duration_ms >= 60_000.0) {
        return None;
    }
    let rate = usd / (duration_ms / 3_600_000.0);
    rate.is_finite().then_some(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_738_400_000;

    /// A 5-hour window `hours_left` from resetting.
    fn five_hour(used: f64, hours_left: f64) -> Option<Pace> {
        pace(used, NOW as f64 + hours_left * 3600.0, NOW, FIVE_HOURS)
    }

    #[test]
    fn measures_a_spend_limit_s_period() {
        const DAY: f64 = 86400.0;
        assert_eq!(period_length("daily", 1_739_577_600.0), Some(DAY));
        assert_eq!(period_length("weekly", 1_739_577_600.0), Some(7.0 * DAY));
        let month = |resets_at: f64| period_length("monthly", resets_at).map(|s| s / DAY);
        // 2025-03-01 00:00 UTC: February, 28 days.
        assert_eq!(month(1_740_787_200.0), Some(28.0));
        // 2024-03-01: February of a leap year.
        assert_eq!(month(1_709_251_200.0), Some(29.0));
        // 2025-01-01: December of the year before.
        assert_eq!(month(1_735_689_600.0), Some(31.0));
        // 2025-02-15 00:00: from 2025-01-15.
        assert_eq!(month(1_739_577_600.0), Some(31.0));
        // 2025-03-31 12:00: from February's last day, at the same time, 2025-02-28 12:00.
        assert_eq!(month(1_743_422_400.0), Some(31.0));
        // A fraction of a second doesn't change it.
        assert_eq!(month(1_740_787_200.75), Some(28.0));
        // 1970-01-31 00:00, from 1969-12-31.
        assert_eq!(month(2_592_000.0), Some(31.0));
        for odd in [-1.0, f64::NAN, f64::INFINITY, 95_617_584_000.0, 1e300] {
            assert_eq!(month(odd), None, "{odd}");
        }
        assert_eq!(period_length("yearly", 1_739_577_600.0), None);
        assert_eq!(period_length("", 1_739_577_600.0), None);
    }

    #[test]
    fn counts_down_to_a_reset_within_the_window() {
        assert_eq!(resets_in(NOW as f64 + 90.0, NOW, FIVE_HOURS), Some(90.0));
        assert_eq!(
            resets_in(NOW as f64 + FIVE_HOURS, NOW, FIVE_HOURS),
            Some(FIVE_HOURS)
        );
        assert_eq!(resets_in(NOW as f64, NOW, FIVE_HOURS), None);
        assert_eq!(resets_in(NOW as f64 - 1.0, NOW, FIVE_HOURS), None);
        assert_eq!(
            resets_in(NOW as f64 + FIVE_HOURS + 1.0, NOW, FIVE_HOURS),
            None
        );
        assert_eq!(resets_in(1e300, NOW, SEVEN_DAYS), None);
    }

    #[test]
    fn targets_the_share_of_the_window_gone() {
        let target = |hours_left: f64| target(NOW as f64 + hours_left * 3600.0, NOW, FIVE_HOURS);
        assert_eq!(target(2.5), Some(50.0));
        assert_eq!(target(1.0), Some(80.0));
        // Just reset, and a second before the next reset.
        assert_eq!(target(5.0), Some(0.0));
        let last = target(1.0 / 3600.0).unwrap();
        assert!(last > 99.99 && last < 100.0, "{last}");
        // Past the reset, or long before the window began.
        assert_eq!(target(0.0), None);
        assert_eq!(target(6.0), None);
        assert_eq!(super::target(f64::NAN, NOW, SEVEN_DAYS), None);
        assert_eq!(super::target(1e300, NOW, SEVEN_DAYS), None);
    }

    #[test]
    fn projects_the_average_pace_to_the_reset() {
        // 4 of 5 hours gone and 40% used: 50% by the reset, and no limit hit.
        assert_eq!(
            five_hour(40.0, 1.0),
            Some(Pace {
                projected: 50.0,
                eta: None
            })
        );
        // 2.5 hours gone and 60% used: 120% by the reset, and 100% in another 1h40m.
        let pace = five_hour(60.0, 2.5).unwrap();
        assert_eq!(pace.projected, 120.0);
        assert_eq!(pace.eta, Some(6000.0));
        // Exactly on pace for 100% hits it right at the reset.
        assert_eq!(five_hour(80.0, 1.0).unwrap().eta, Some(3600.0));
    }

    #[test]
    fn says_now_once_the_limit_is_reached() {
        assert_eq!(five_hour(100.0, 1.0).unwrap().eta, Some(0.0));
        assert_eq!(five_hour(130.0, 1.0).unwrap().eta, Some(0.0));
    }

    #[test]
    fn waits_until_enough_of_the_window_has_passed() {
        // 15% of 5 hours is 45 minutes.
        assert_eq!(five_hour(10.0, 5.0 - 0.74), None);
        assert!(five_hour(10.0, 5.0 - 0.75).is_some());
    }

    #[test]
    fn has_no_pace_for_odd_input() {
        assert_eq!(five_hour(0.0, 1.0), None);
        assert_eq!(five_hour(-5.0, 1.0), None);
        assert_eq!(five_hour(1e308, 1.0), None);
        assert_eq!(five_hour(f64::NAN, 1.0), None);
        assert_eq!(five_hour(50.0, 0.0), None);
        assert_eq!(five_hour(50.0, -1.0), None);
        assert_eq!(five_hour(50.0, 6.0), None);
        assert_eq!(pace(50.0, 1e300, NOW, SEVEN_DAYS), None);
        assert_eq!(pace(50.0, f64::NAN, NOW, SEVEN_DAYS), None);
        assert_eq!(pace(50.0, NOW as f64 + 3600.0, i64::MIN, FIVE_HOURS), None);
    }

    #[test]
    fn predicts_when_the_context_fills_from_its_recent_rise() {
        // 40% to 60% over ten minutes: 2% a minute, so 20 more minutes to 100%.
        let samples = [
            (NOW - 600, Some(40.0)),
            (NOW - 300, Some(50.0)),
            (NOW, Some(60.0)),
        ];
        assert_eq!(fill_eta(&samples, NOW), Some(1200.0));
        // Counted from the last sample, while it's recent.
        assert_eq!(fill_eta(&samples, NOW + 120), Some(1200.0));
        // A flat stretch slows the rate down.
        let flat = [
            (NOW - 600, Some(50.0)),
            (NOW - 300, Some(50.0)),
            (NOW, Some(60.0)),
        ];
        assert_eq!(fill_eta(&flat, NOW), Some(2400.0));
    }

    #[test]
    fn measures_only_since_the_last_break() {
        let after = |before: Option<f64>| {
            fill_eta(
                &[
                    (NOW - 900, Some(10.0)),
                    (NOW - 600, before),
                    (NOW - 300, Some(40.0)),
                    (NOW, Some(60.0)),
                ],
                NOW,
            )
        };
        // Unbroken from 10%: 50 points in 15 minutes.
        assert_eq!(after(Some(20.0)), Some(720.0));
        // A compaction to 5% or a missing value starts the stretch afresh at 40%.
        assert_eq!(after(Some(90.0)), Some(600.0));
        assert_eq!(after(None), Some(600.0));
        // Samples past the lookback don't count.
        let old = [
            (NOW - 1000, Some(0.0)),
            (NOW - 300, Some(40.0)),
            (NOW, Some(60.0)),
        ];
        assert_eq!(fill_eta(&old, NOW), Some(600.0));
    }

    #[test]
    fn has_no_fill_eta_without_a_recent_rise() {
        let none = |samples: &[(i64, Option<f64>)]| fill_eta(samples, NOW);
        assert_eq!(none(&[]), None);
        assert_eq!(none(&[(NOW, Some(50.0))]), None);
        // Under a minute apart, falling, flat, full, or missing.
        assert_eq!(none(&[(NOW - 59, Some(10.0)), (NOW, Some(50.0))]), None);
        assert_eq!(none(&[(NOW - 300, Some(60.0)), (NOW, Some(50.0))]), None);
        assert_eq!(none(&[(NOW - 300, Some(50.0)), (NOW, Some(50.0))]), None);
        assert_eq!(none(&[(NOW - 300, Some(50.0)), (NOW, Some(100.0))]), None);
        assert_eq!(none(&[(NOW - 300, Some(50.0)), (NOW, None)]), None);
        assert_eq!(none(&[(NOW - 300, Some(-50.0)), (NOW, Some(-10.0))]), None);
        // Idle past the lookback, a last sample from the future, or out-of-order times.
        assert_eq!(
            fill_eta(&[(NOW - 300, Some(40.0)), (NOW, Some(60.0))], NOW + 901),
            None
        );
        assert_eq!(
            none(&[(NOW - 300, Some(40.0)), (NOW + 5, Some(60.0))]),
            None
        );
        assert_eq!(none(&[(NOW, Some(40.0)), (NOW, Some(60.0))]), None);
        assert_eq!(
            fill_eta(&[(0, Some(40.0)), (60, Some(60.0))], i64::MIN),
            None
        );
        // A tiny rise, far from full, is a very long time, but still a number.
        let slow = none(&[(NOW - 900, Some(0.0)), (NOW, Some(1e-300))]);
        assert!(slow.is_some_and(f64::is_finite), "{slow:?}");
    }

    #[test]
    fn averages_cost_over_the_session() {
        assert_eq!(cost_rate(1.5, 1_800_000.0), Some(3.0));
        assert_eq!(cost_rate(0.0, 3_600_000.0), Some(0.0));
        assert_eq!(cost_rate(1.0, 59_999.0), None);
        assert_eq!(cost_rate(-1.0, 3_600_000.0), None);
        assert_eq!(cost_rate(f64::NAN, 3_600_000.0), None);
        assert_eq!(cost_rate(1e308, 60_000.0), None);
    }
}
