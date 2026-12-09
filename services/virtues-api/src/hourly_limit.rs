//! A cap on how many times one account may do something in an hour.
//!
//! It counts in this process, which is enough while one instance serves the
//! API. The box holds its own devices to fewer, so this only stops a client
//! that talks to this service directly with a box key.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(3600);

pub struct HourlyLimit {
    max: usize,
    recent: Mutex<HashMap<String, Vec<Instant>>>,
}

impl HourlyLimit {
    pub fn new(max: usize) -> Self {
        Self { max, recent: Mutex::new(HashMap::new()) }
    }

    /// Counts one use by `account` at `now` and says whether it is within
    /// the limit. A use over the limit is not counted.
    pub fn allow(&self, account: &str, now: Instant) -> bool {
        let mut recent = self.recent.lock().expect("hourly limit lock");
        recent.retain(|_, used| {
            used.retain(|t| now.duration_since(*t) < WINDOW);
            !used.is_empty()
        });
        let used = recent.entry(account.to_owned()).or_default();
        if used.len() >= self.max {
            return false;
        }
        used.push(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_held_to_the_limit_and_others_are_not() {
        let limit = HourlyLimit::new(3);
        let now = Instant::now();
        for _ in 0..3 {
            assert!(limit.allow("acct_a", now));
        }
        assert!(!limit.allow("acct_a", now));
        assert!(limit.allow("acct_b", now));
        assert!(limit.allow("acct_a", now + WINDOW));
    }
}
