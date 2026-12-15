//! At most one write per interval while a slider is dragged; the last value is kept so the end of the drag can flush it.

use std::time::{Duration, Instant};

/// How often a monitor may be written to while a slider moves.
pub const WRITE_EVERY: Duration = Duration::from_millis(100);

pub struct Throttle {
    last: Option<Instant>,
    every: Duration,
}

impl Throttle {
    pub fn new(every: Duration) -> Throttle {
        Throttle { last: None, every }
    }

    /// True (and the clock restarts) when a write is allowed at `now`.
    pub fn ready(&mut self, now: Instant) -> bool {
        match self.last {
            Some(t) if now.saturating_duration_since(t) < self.every => false,
            _ => {
                self.last = Some(now);
                true
            }
        }
    }

    /// Forgets the last write, so the next one goes at once (the drag ended).
    pub fn reset(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_write_per_interval() {
        let mut t = Throttle::new(Duration::from_millis(100));
        let start = Instant::now();
        assert!(t.ready(start));
        assert!(!t.ready(start + Duration::from_millis(40)));
        assert!(!t.ready(start + Duration::from_millis(99)));
        assert!(t.ready(start + Duration::from_millis(100)));
    }

    #[test]
    fn reset_allows_the_next_write() {
        let mut t = Throttle::new(Duration::from_millis(100));
        let start = Instant::now();
        assert!(t.ready(start));
        t.reset();
        assert!(t.ready(start + Duration::from_millis(1)));
    }
}
