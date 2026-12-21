//! Poll with elapsed milliseconds and the worker's completed percentage.
//! Round up to avoid displaying zero before the worker has finished.
#[derive(Default)]
pub struct Estimate {
    last: u32,
    total_ms: u64,
}

impl Estimate {
    pub fn remaining(&mut self, elapsed: u32, pct: u32) -> Option<u64> {
        if elapsed < 2000 || !(5..100).contains(&pct) {
            return None;
        }
        let now = u64::from(elapsed);
        if pct > self.last {
            let total = now * 100 / u64::from(pct);
            self.total_ms = if self.last == 0 {
                total
            } else {
                (self.total_ms + 2 * total) / 3
            };
            self.last = pct;
        }
        // If a slow operation overruns the prediction, wait for a new sample.
        let left = self.total_ms.checked_sub(now)?;
        Some(left.max(1).div_ceil(5000) * 5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits_for_signal_and_resamples_after_stalls() {
        let mut eta = Estimate::default();
        assert_eq!(eta.remaining(1000, 10), None);
        assert_eq!(eta.remaining(3000, 0), None);
        assert_eq!(eta.remaining(5000, 25), Some(15));
        assert_eq!(eta.remaining(10000, 50), Some(10));
        assert_eq!(eta.remaining(19999, 50), Some(5));
        assert_eq!(eta.remaining(21000, 50), None);
        assert!(eta.remaining(22000, 55).unwrap() > 0);
        assert_eq!(eta.remaining(23000, 100), None);
    }
    #[test]
    fn wide_arithmetic() {
        assert!(Estimate::default().remaining(u32::MAX, 5).unwrap() > 0);
    }
}
