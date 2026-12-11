//! Which instances of a repeating calendar event are stored.
//!
//! A repeating event is one series. Google, Outlook and the phone each expand
//! it into instances, some of them for decades ahead, and every stored
//! instance is searched and offered to projects like any other record. So an
//! instance of a series is stored once it is within [`SERIES_AHEAD_DAYS`] of
//! now, and stays stored after it has passed. An event that happens once is
//! stored however far ahead it is.
//!
//! The calendar skills apply this when they write, and
//! `virtues::api::calendar::trim_series` removes stored instances beyond it.

use chrono::{DateTime, Duration, Utc};

/// How far ahead instances of a series are stored.
pub const SERIES_AHEAD_DAYS: i64 = 60;

/// The latest start an instance of a series may have to be stored at `now`.
pub fn series_horizon(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::days(SERIES_AHEAD_DAYS)
}

/// Whether an event is left out for now: an instance of a series
/// (`series_id` is set) that starts after the horizon.
pub fn is_beyond_horizon(series_id: Option<&str>, started_at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    series_id.is_some() && started_at > series_horizon(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_far_instances_of_a_series_are_left_out() {
        let now = "2026-12-03T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let near = now + Duration::days(SERIES_AHEAD_DAYS - 1);
        let far = now + Duration::days(SERIES_AHEAD_DAYS + 1);
        assert!(!is_beyond_horizon(Some("cal:standup"), near, now));
        assert!(is_beyond_horizon(Some("cal:standup"), far, now));
        assert!(!is_beyond_horizon(Some("cal:standup"), now - Duration::days(400), now), "a past instance stays");
        assert!(!is_beyond_horizon(None, now + Duration::days(900), now), "an event that happens once is kept however far ahead");
    }
}
