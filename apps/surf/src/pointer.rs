//! Input retained while the tab's DOM belongs to the script worker.
extern crate alloc;
use alloc::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Action {
    Move,
    Button(u32), // Full mask on press and zero on release.
    Cancel,
}

#[derive(Clone, Copy)]
pub(crate) struct CanvasInput {
    pub ctrl_id: u32,
    pub point: (i32, i32, i32),
    pub action: Action,
    pub time: u32,
    pub mark: i32,
    pub keys_before: usize,
}

#[derive(Default)]
pub(crate) struct PointerQueue {
    pending: VecDeque<CanvasInput>,
    // Keep the original point even if the renderer parks the tile before blur.
    press: Option<CanvasInput>,
}

impl PointerQueue {
    pub fn clear(&mut self) {
        self.press = None;
        self.pending.clear();
    }

    /// Drop queued clicks on tab switch, but finish a gesture that may
    /// already have reached the page before the worker took its DOM.
    pub fn leave_page(&mut self) {
        let last = self.pending.back().copied().or(self.press);
        self.clear();
        if let Some(input) = last {
            self.pending.push_back(CanvasInput {
                action: Action::Cancel,
                keys_before: 0,
                ..input
            });
        }
    }

    /// Deliver keys that came before this press while the previous DOM
    /// target still has focus. Leave the press queued if a key navigates.
    pub fn take_key_prefix(&mut self) -> usize {
        let count = self.pending.front().map_or(0, |event| event.keys_before);
        if count != 0 {
            for event in &mut self.pending {
                event.keys_before = event.keys_before.saturating_sub(count);
            }
        }
        count
    }

    pub fn pop_front(&mut self) -> Option<CanvasInput> {
        self.pending.pop_front()
    }

    pub fn cancel_for(&mut self, ctrl_id: u32) -> bool {
        let Some(press) = self.press.filter(|p| p.ctrl_id == ctrl_id) else {
            return false;
        };
        self.enqueue(CanvasInput {
            action: Action::Cancel,
            keys_before: 0,
            ..press
        });
        true
    }

    pub fn enqueue(&mut self, input: CanvasInput) {
        if input.action == Action::Move
            && self
                .pending
                .back()
                .is_some_and(|p| p.action == Action::Move)
        {
            self.pending.pop_back();
        }
        if self.pending.len() >= 128 {
            // A dropped release or second button cannot complete an older press.
            self.clear();
            self.pending.push_back(CanvasInput {
                action: Action::Cancel,
                keys_before: 0,
                ..input
            });
        }
        match input.action {
            Action::Button(1) => self.press = Some(input),
            Action::Move => {}
            _ => self.press = None,
        }
        self.pending.push_back(input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_keys_stay_before_the_next_press() {
        let mut queue = PointerQueue::default();
        for keys_before in [2, 2, 5] {
            queue.enqueue(CanvasInput {
                ctrl_id: 1,
                point: (0, 0, 0),
                action: Action::Button(1),
                time: 0,
                mark: 0,
                keys_before,
            });
        }
        for expected in [2, 0, 3] {
            assert_eq!(queue.take_key_prefix(), expected);
            assert_eq!(queue.take_key_prefix(), 0);
            queue.pop_front();
        }
    }

    #[test]
    fn overflow_cancels_before_a_buffered_release() {
        let mut queue = PointerQueue::default();
        let event = CanvasInput {
            ctrl_id: 1,
            point: (10, 10, 0),
            action: Action::Button(3),
            time: 1,
            mark: 0,
            keys_before: 0,
        };
        queue.enqueue(event);
        for time in 2..=128 {
            queue.enqueue(CanvasInput {
                time,
                action: Action::Button(2),
                ..event
            });
        }
        queue.enqueue(CanvasInput {
            action: Action::Button(0),
            ..event
        });
        assert_eq!(queue.pop_front().unwrap().action, Action::Cancel);
        assert_eq!(queue.pop_front().unwrap().action, Action::Button(0));
        assert!(queue.pop_front().is_none());
    }

    #[test]
    fn blur_after_parking_uses_the_original_press_even_after_delivery() {
        for busy in [false, true] {
            let mut queue = PointerQueue::default();
            let press = CanvasInput {
                ctrl_id: 7,
                point: (10, 20, 30),
                action: Action::Button(1),
                time: 4,
                mark: 5,
                keys_before: 0,
            };
            queue.enqueue(press);
            if !busy {
                queue.pop_front();
            }
            assert!(!queue.cancel_for(8));
            assert!(queue.cancel_for(7));
            assert!(!queue.cancel_for(7));
            if busy {
                assert_eq!(queue.pop_front().unwrap().action, Action::Button(1));
            }
            let cancel = queue.pop_front().unwrap();
            assert_eq!(cancel.action, Action::Cancel);
            assert_eq!(
                (cancel.point, cancel.mark, cancel.time),
                (press.point, press.mark, press.time)
            );
        }
    }

    #[test]
    fn leaving_a_busy_page_retains_only_cancellation() {
        let press = CanvasInput {
            ctrl_id: 7,
            point: (10, 20, 30),
            action: Action::Button(1),
            time: 4,
            mark: 5,
            keys_before: 0,
        };
        for tail in [None, Some(Action::Cancel), Some(Action::Button(0))] {
            let mut queue = PointerQueue::default();
            queue.enqueue(press);
            queue.pop_front();
            if let Some(action) = tail {
                queue.enqueue(CanvasInput { action, ..press });
            }
            queue.leave_page();
            queue.leave_page();
            queue.enqueue(CanvasInput {
                action: Action::Move,
                ..press
            });
            assert_eq!(queue.pop_front().unwrap().action, Action::Cancel);
            assert_eq!(queue.pop_front().unwrap().action, Action::Move);
            assert!(queue.pop_front().is_none());
        }
    }
}
