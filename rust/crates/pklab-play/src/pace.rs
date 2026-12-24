use std::time::{Duration, Instant};

const LATE: Duration = Duration::from_millis(100);
const SLICE: Duration = Duration::from_millis(2);
const SPIN: Duration = Duration::from_micros(700);

pub struct Pacer {
    due: Instant,
}

impl Pacer {
    pub fn new() -> Self {
        Self {
            due: Instant::now(),
        }
    }

    pub fn restart(&mut self) {
        self.due = Instant::now();
    }

    pub fn next(&mut self, period: Duration, now: Instant) -> Instant {
        self.due += period;
        if now.saturating_duration_since(self.due) > LATE {
            self.due = now;
        }
        self.due
    }

    pub fn wait(due: Instant, mut idle: impl FnMut()) {
        loop {
            idle();
            let left = due.saturating_duration_since(Instant::now());
            if left <= SPIN {
                break;
            }
            std::thread::sleep((left - SPIN).min(SLICE));
        }
        while Instant::now() < due {
            std::thread::yield_now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rhythm_has_no_drift_and_forgets_a_long_stop() {
        let mut pacer = Pacer::new();
        let start = pacer.due;
        let period = Duration::from_micros(16_743);
        for count in 1..=600 {
            let late = start + period * count + Duration::from_millis(u64::from(count % 5) * 7);
            assert_eq!(pacer.next(period, late), start + period * count);
        }
        let stopped = start + Duration::from_secs(60);
        assert_eq!(pacer.next(period, stopped), stopped);
        assert_eq!(pacer.next(period, stopped), stopped + period);
    }
}
