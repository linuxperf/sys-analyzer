use std::time::Duration;

pub struct Backoff {
    initial: Duration,
    max: Duration,
    next: Duration,
}

impl Backoff {
    pub fn new(initial: Duration, max: Duration) -> Self {
        Self {
            initial,
            max,
            next: initial,
        }
    }

    pub fn next_delay(&mut self) -> Duration {
        let delay = self.next;
        self.next = delay.saturating_mul(2).min(self.max);
        delay
    }

    pub fn reset(&mut self) {
        self.next = self.initial;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnect_delay_doubles_up_to_the_maximum_and_resets_after_acceptance() {
        let mut backoff = Backoff::new(Duration::from_millis(150), Duration::from_secs(1));
        for millis in [150, 300, 600, 1000, 1000] {
            assert_eq!(backoff.next_delay(), Duration::from_millis(millis));
        }

        backoff.reset();
        assert_eq!(backoff.next_delay(), Duration::from_millis(150));
    }
}
