//! Work goes on to its end when the caller is ended, and only then is it lost.
extern crate alloc;
#[path = "../kernel/src/sync/finish.rs"]
mod finish;
use finish::finish;
use std::sync::{atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst}, Arc, Mutex, MutexGuard};
use std::time::Duration;

static ENDED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static SPAWN_FAILS: AtomicBool = AtomicBool::new(false);
static ONE: Mutex<()> = Mutex::new(());
static ME_OF_CALLER: AtomicU32 = AtomicU32::new(0);
static NEXT: AtomicU32 = AtomicU32::new(1);
std::thread_local!(static ME: u32 = NEXT.fetch_add(1, SeqCst));

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self { Self(std::sync::Mutex::new(v)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
        }
    }
}
mod task {
    pub mod scheduler {
        use crate::*;
        pub fn pinned_current_tid() -> u32 { ME.with(|me| *me) }
        pub fn has_ended(tid: u32) -> bool { ENDED.lock().unwrap().contains(&tid) }
        pub fn exit_current(_: u32) {}
        pub fn spawn(entry: extern "C" fn(), _: u8, _: &str) -> u32 {
            if SPAWN_FAILS.load(SeqCst) {
                return 0;
            }
            std::thread::spawn(move || entry());
            1
        }
        /// An ended thread never comes back from here.
        pub fn contention_backoff(_: &mut u32) {
            while has_ended(pinned_current_tid()) {
                std::thread::park();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
fn alone() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
struct Counted(Arc<AtomicUsize>);
impl Drop for Counted {
    fn drop(&mut self) { self.0.fetch_add(1, SeqCst); }
}

#[test]
fn gives_the_result() {
    let _one = alone();
    std::thread::scope(|s| {
        for i in 0..12 {
            s.spawn(move || assert_eq!(finish(move |_| i * 2), Some(i * 2)));
        }
    });
}

#[test]
fn goes_on_without_the_caller() {
    let _one = alone();
    let (steps, dropped) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (s, d) = (steps.clone(), dropped.clone());
    std::thread::spawn(move || {
        ME_OF_CALLER.store(ME.with(|me| *me), SeqCst);
        finish(move |caller| {
            assert!(!caller.gone());
            ENDED.lock().unwrap().push(ME_OF_CALLER.load(SeqCst));
            assert!(caller.gone());
            s.fetch_add(1, SeqCst);
            Counted(d)
        });
        unreachable!("an ended thread goes on");
    });
    for _ in 0..500 {
        std::thread::sleep(Duration::from_millis(2));
        if dropped.load(SeqCst) == 1 { break; }
    }
    assert_eq!((steps.load(SeqCst), dropped.load(SeqCst)), (1, 1), "done, and the result is freed");
    assert_eq!(finish(|_| 5), Some(5));
}

#[test]
fn too_much_is_refused() {
    let _one = alone();
    let (go, refused) = (Arc::new(AtomicBool::new(false)), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..40 {
            let (wait, refused, open) = (go.clone(), &refused, go.clone());
            s.spawn(move || {
                let work = move |_: finish::Caller| while !wait.load(SeqCst) { std::thread::yield_now() };
                if finish(work).is_none() && refused.fetch_add(1, SeqCst) == 9 {
                    open.store(true, SeqCst);
                }
            });
        }
    });
    assert!(refused.load(SeqCst) >= 10);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(finish(|_| 1), Some(1), "free again");
}

#[test]
fn without_a_thread_it_does_not_wait() {
    let _one = alone();
    std::thread::sleep(Duration::from_millis(50));
    SPAWN_FAILS.store(true, SeqCst);
    assert_eq!(finish(|_| 1), None);
    SPAWN_FAILS.store(false, SeqCst);
    assert_eq!(finish(|_| 2), Some(2));
}
