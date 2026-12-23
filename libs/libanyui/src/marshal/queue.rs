//! Single UI consumer, multiple producers. Register the wait destination
//! under the same lock as the empty check so a producer cannot miss a wake.
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

type Destination = (u32, u32);

struct State<T, const N: usize> {
    buf: [Option<T>; N],
    head: usize,
    tail: usize,
    waiting: Option<Destination>,
}

pub(super) struct Queue<T, const N: usize> {
    locked: AtomicBool,
    state: UnsafeCell<State<T, N>>,
}

// All access to state is serialized by with_lock. No references escape.
unsafe impl<T: Send, const N: usize> Sync for Queue<T, N> {}

impl<T: Copy, const N: usize> Queue<T, N> {
    pub(super) const fn new() -> Self {
        assert!(N > 1);
        Self {
            locked: AtomicBool::new(false),
            state: UnsafeCell::new(State {
                buf: [None; N],
                head: 0,
                tail: 0,
                waiting: None,
            }),
        }
    }

    fn with_lock<R>(&self, f: impl FnOnce(&mut State<T, N>) -> R) -> R {
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let result = f(unsafe { &mut *self.state.get() });
        self.locked.store(false, Ordering::Release);
        result
    }

    /// The first producer in a burst signals after releasing the queue.
    pub(super) fn push(&self, item: T) -> Result<Option<Destination>, T> {
        self.with_lock(|s| {
            let next = (s.head + 1) % N;
            if next == s.tail {
                return Err(item);
            }
            s.buf[s.head] = Some(item);
            s.head = next;
            Ok(s.waiting.take())
        })
    }

    pub(super) fn len(&self) -> usize {
        self.with_lock(|s| (s.head + N - s.tail) % N)
    }

    pub(super) fn pop(&self) -> Option<T> {
        self.with_lock(|s| {
            if s.tail == s.head {
                return None;
            }
            let item = s.buf[s.tail].take();
            s.tail = (s.tail + 1) % N;
            item
        })
    }

    pub(super) fn prepare_wait(&self, dest: Destination) -> bool {
        self.with_lock(|s| {
            if s.head != s.tail {
                return false;
            }
            s.waiting = Some(dest);
            true
        })
    }

    pub(super) fn end_wait(&self) {
        self.with_lock(|s| s.waiting = None);
    }
}
