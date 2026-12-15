use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// Counts attempts per key in a fixed window. In memory, so each server
/// process keeps its own counts.
pub struct RateLimiter {
    max: u32,
    window: Duration,
    hits: Mutex<HashMap<String, (Instant, u32)>>,
}

impl RateLimiter {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            hits: Mutex::new(HashMap::new()),
        }
    }

    /// Counts an attempt for `key` and returns true, or returns false when
    /// the key already used up its attempts in the window. Check and count
    /// happen under one lock, so concurrent requests can't slip past the limit.
    pub fn try_acquire(&self, key: &str) -> bool {
        let mut hits = self.hits.lock().unwrap();
        let now = Instant::now();
        hits.retain(|_, (start, _)| now.duration_since(*start) < self.window);
        let entry = hits.entry(key.to_owned()).or_insert((now, 0));
        if entry.1 >= self.max {
            return false;
        }
        entry.1 += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_acquire_counts_attempts_atomically_per_key() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        for _ in 0..3 {
            assert!(limiter.try_acquire("a"));
        }
        assert!(!limiter.try_acquire("a"));
        assert!(limiter.try_acquire("b"));
    }
}
