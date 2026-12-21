//! Return to input polling even if system messages arrive continuously.
pub(super) fn drain(mut next: impl FnMut() -> bool, mut now: impl FnMut() -> u32) -> (bool, bool) {
    // The common case is an empty queue. Avoid a clock read in that case.
    let mut start = None;
    for _ in 0..64 {
        if !next() {
            return (start.is_some(), false);
        }
        let current = now();
        if current.wrapping_sub(*start.get_or_insert(current)) >= 4 {
            return (true, true);
        }
    }
    (true, true)
}

#[cfg(test)]
mod tests {
    use super::drain;

    #[test]
    fn idle_and_short_batches_allow_sleep() {
        assert_eq!(drain(|| false, || unreachable!()), (false, false));
        let mut work = 0..3;
        assert_eq!(drain(|| work.next().is_some(), || 0), (true, false));
    }

    #[test]
    fn bursts_resume_in_order_without_sleep() {
        let mut work = 0..130;
        for (consumed, resume) in [(64, true), (128, true), (130, false)] {
            assert_eq!(drain(|| work.next().is_some(), || 1), (true, resume));
            assert_eq!(work.start, consumed);
        }
    }

    #[test]
    fn time_budget_survives_clock_wrap() {
        let mut clock = u32::MAX - 2;
        assert_eq!(
            drain(
                || true,
                || {
                    clock = clock.wrapping_add(1);
                    clock
                }
            ),
            (true, true)
        );
        assert_eq!(clock, 2);
    }
}
