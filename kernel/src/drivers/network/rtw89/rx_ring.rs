//! Bound each drain to the producer position observed at entry.
pub(super) fn ready(next: usize, producer: usize, slots: usize) -> Option<usize> {
    if producer >= slots || next >= slots {
        return None;
    }
    Some(if producer >= next {
        producer - next
    } else {
        slots - next + producer
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_consumer_and_wrap_position() {
        for next in 0..32 {
            for available in 0..32 {
                assert_eq!(ready(next, (next + available) % 32, 32), Some(available));
            }
        }
    }

    #[test]
    fn invalid_indices_never_look_like_empty_queues() {
        assert_eq!(ready(0, 0, 0), None);
        assert_eq!(ready(0, 32, 32), None);
        assert_eq!(ready(32, 0, 32), None);
        assert_eq!(ready(0, 0xfff, 32), None);
    }
}
