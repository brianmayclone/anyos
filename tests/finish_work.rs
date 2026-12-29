//! Work that was begun comes to its end, and nothing stays behind of callers
//! that are gone.
extern crate alloc;
#[macro_export]
macro_rules! serial_println { ($($a:tt)*) => { println!($($a)*) } }
#[path = "../kernel/src/sync/finish.rs"]
mod finish;
use finish::finish;
use std::sync::{atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::SeqCst}, Arc, Mutex, MutexGuard};
use std::time::Duration;

static ENDED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static ONE: Mutex<()> = Mutex::new(());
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
mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 { 0 }
        pub fn timer_frequency_hz() -> u64 { 1000 }
    }
}
mod task {
    pub mod scheduler {
        use crate::*;
        pub fn current_tid() -> u32 { ME.with(|me| *me) }
        pub fn has_ended(tid: u32) -> bool { ENDED.lock().unwrap().contains(&tid) }
        pub fn exit_current(_: u32) -> ! { loop { std::thread::park() } }
        pub fn sleep_until(_: u32) { std::thread::sleep(Duration::from_millis(3)); }
        pub fn wake_thread(_: u32) {}
        /// An ended thread never comes back from here.
        pub fn contention_backoff(_: &mut u32) {
            while has_ended(current_tid()) {
                std::thread::park();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
/// One test at a time, with two workers and one too many
fn begin() -> MutexGuard<'static, ()> {
    static START: std::sync::Once = std::sync::Once::new();
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    START.call_once(|| {
        let here = std::thread::current().id();
        assert_eq!(finish(move |_| std::thread::current().id() == here), Some(true), "early");
        for _ in 0..3 {
            std::thread::spawn(|| finish::worker());
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(finish(move |_| std::thread::current().id() == here), Some(false));
    });
    one
}
struct Counted(Arc<AtomicUsize>);
impl Drop for Counted {
    fn drop(&mut self) { self.0.fetch_add(1, SeqCst); }
}
fn until(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..1000 {
        if ready() { return; }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("{what}");
}
/// Start work in a thread of its own, returns its number.
fn ask<R: Send + 'static>(work: impl FnOnce(finish::Caller) -> R + Send + 'static) -> u32 {
    let (to, from) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        to.send(ME.with(|me| *me)).unwrap();
        finish(work);
    });
    from.recv().unwrap()
}
fn end(tid: u32) { ENDED.lock().unwrap().push(tid); }
fn wait_for(flag: Arc<AtomicBool>) -> impl FnOnce(finish::Caller) + Send {
    move |_| while !flag.load(SeqCst) { std::thread::sleep(Duration::from_millis(1)) }
}
type Shared<T> = Arc<T>;
fn count() -> Shared<AtomicUsize> { Arc::default() }

#[test]
fn gives_the_result() {
    let _one = begin();
    std::thread::scope(|s| {
        for i in 0..12 {
            s.spawn(move || assert_eq!(finish(move |_| i * 2), Some(i * 2)));
        }
    });
}

#[test]
fn begun_work_goes_on_and_its_result_is_dropped() {
    let _one = begin();
    let (begun, go) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (dropped, saw) = (count(), count());
    let (b, g, d, s) = (begun.clone(), go.clone(), dropped.clone(), saw.clone());
    let tid = ask(move |caller| {
        b.store(true, SeqCst);
        wait_for(g)(caller);
        s.fetch_add(1 + caller.gone() as usize, SeqCst);
        Counted(d)
    });
    until("begins", || begun.load(SeqCst));
    end(tid);
    go.store(true, SeqCst);
    until("result dropped", || dropped.load(SeqCst) == 1);
    assert_eq!(saw.load(SeqCst), 2, "to its end, and it knew");
}

#[test]
fn a_ready_result_that_nobody_takes_is_dropped() {
    let _one = begin();
    for _ in 0..200 {
        let dropped = count();
        let own = Counted(dropped.clone());
        let tid = ask(move |_| own);
        end(tid);
        // Taken by the caller, dropped without being begun, or after it was ready
        until("dropped", || dropped.load(SeqCst) == 1);
    }
    assert_eq!(finish(|_| 5), Some(5));
}

#[test]
fn a_full_list_without_callers_does_not_stop_it() {
    let _one = begin();
    let (go, dropped, ran) = (Arc::new(AtomicBool::new(false)), count(), count());
    let mut callers = vec![ask(wait_for(go.clone())), ask(wait_for(go.clone()))];
    std::thread::sleep(Duration::from_millis(30));
    for _ in 0..14 {
        let (own, r) = (Counted(dropped.clone()), ran.clone());
        callers.push(ask(move |_| { let _own = own; r.fetch_add(1, SeqCst); }));
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(finish(|_| 1), None, "full");
    let refused = count();
    let own = Counted(refused.clone());
    assert!(finish(move |_| drop(own)).is_none());
    assert_eq!(refused.load(SeqCst), 1, "refused work gives back what it owns");
    callers.into_iter().for_each(end);
    go.store(true, SeqCst);
    until("all cleaned up", || dropped.load(SeqCst) == 14);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(dropped.load(SeqCst), 14, "each once");
    assert_eq!(ran.load(SeqCst), 0, "nobody waits for it, so it is not begun");
    assert_eq!(finish(|_| 1), Some(1));
}
