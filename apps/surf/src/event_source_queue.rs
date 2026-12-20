//! Bounded FIFO for the worker-to-UI mailbox.
extern crate alloc;
use alloc::collections::VecDeque;

pub(crate) type NoticeQueue<T> = VecDeque<T>;
const MAX_NOTICES: usize = 64;

pub(crate) fn enqueue<T>(queue: &mut NoticeQueue<T>, notice: T) -> Result<(), T> {
    if queue.len() == MAX_NOTICES {
        Err(notice)
    } else {
        queue.push_back(notice);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backpressure_preserves_order_and_pending_notice() {
        let mut queue = NoticeQueue::new();
        for i in 0..MAX_NOTICES {
            assert_eq!(enqueue(&mut queue, i), Ok(()));
        }
        assert_eq!(enqueue(&mut queue, MAX_NOTICES), Err(MAX_NOTICES));
        assert_eq!(queue.pop_front(), Some(0));
        assert_eq!(enqueue(&mut queue, MAX_NOTICES), Ok(()));
        for i in 1..=MAX_NOTICES {
            assert_eq!(queue.pop_front(), Some(i));
        }
        assert_eq!(queue.pop_front(), None);
    }
}
