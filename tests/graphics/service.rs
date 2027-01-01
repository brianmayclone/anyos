//! The kernel's broker between programs and the workers of the graphics
//! service, with threads as processes: who gets which job, who may answer, and
//! what happens when a worker or the service is lost.
//! rustc --edition 2021 --crate-type rlib --crate-name libgpu_abi libs/libgpu_abi/src/lib.rs --out-dir /tmp
//! rustc --edition 2021 --test --extern libgpu_abi=/tmp/liblibgpu_abi.rlib tests/graphics/service.rs -o /tmp/service-test
extern crate alloc;
use std::{cell::Cell, sync::mpsc, thread, time::Duration};

#[path = "../../kernel/src/drivers/gpu/service.rs"]
mod service;
#[path = "../../kernel/src/drivers/gpu/service_fences.rs"]
mod service_fences;
use service::{Memory, Op, MARK};
#[path = "../../kernel/src/drivers/gpu/service_start.rs"]
mod service_start;
#[path = "../../drivers/gpu/routing.rs"]
mod routing;

mod adapters {
    use crate::routing::choice::Card;
    pub fn owner() -> u64 { crate::SPACE.get() }
    pub fn is_desktop() -> bool { owner() == crate::DESKTOP }
    pub fn screen() -> Option<Card> { Some(crate::INTEL) }
}
mod wishes {
    use crate::routing::choice::Wish;
    /// Program 101 should save power.
    pub fn of(space: u64) -> Wish { if space == 101 { Wish::Saving } else { Wish::Performance } }
}
const INTEL: routing::choice::Card = routing::choice::Card { bdf: 0x0010, vendor: 0x8086, device: 0x191b };
const DESKTOP: u64 = 90;
/// The service for the processor, which most tests use
fn open() -> Option<u32> { service::open(None) }
mod syscall {
    pub mod windows {
        pub fn is_or_was_started_by(_: u32) -> bool { false }
        pub fn native_to_dos_path(path: &str) -> String { path.into() }
    }
}

/// The real one lives in drivers/gpu/mod.rs, the parent of the broker.
fn register_3d_owner(_: u64) {}
#[macro_export]
macro_rules! serial_println { ($($t:tt)*) => {()} }

thread_local! {
    // A deterministic clock only for the startup test.
    static NOW: Cell<Option<u32>> = const { Cell::new(None) };
    static WATCH: Cell<Option<extern "C" fn()>> = const { Cell::new(None) };
    static STOP: Cell<Option<(u32, u64, u32, u32)>> = const { Cell::new(None) };
    static SPACE: Cell<u64> = const { Cell::new(0) };
    static USER: Cell<u16> = const { Cell::new(1000) };
}
mod arch {
    pub mod hal {
        /// Milliseconds, and those that `patience_ends` has skipped.
        pub fn timer_frequency_hz() -> u64 { 1000 }
        pub fn timer_current_ticks() -> u32 {
            if let Some(now) = crate::NOW.get() { return now; }
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u32
                + crate::SKIPPED.load(std::sync::atomic::Ordering::Relaxed)
        }
    }
}
mod drivers {
    pub mod module { pub mod device { pub struct Held; } }
}
mod fs {
    pub mod permissions { pub const PERM_MODIFY: u16 = 2; }
    pub mod vfs {
        pub mod tmpfs { pub fn native_path(_: &str) -> bool { true } }
        pub fn get_permissions(_: &str) -> Result<(u16, u16, u16), ()> { Ok((0, 0, 0)) }
        pub fn read_file_to_vec(_: &str) -> Result<Vec<u8>, ()> { Ok(crate::LIST.lock().unwrap().as_bytes().to_vec()) }
        pub mod shm {
            pub struct Anonymous;
            /// One page that stays, like a program's mapping of it.
            pub struct Object([usize; 1]);
            impl Object {
                pub fn zeroed(bytes: u64) -> Result<Self, ()> {
                    Ok(Self([Box::leak(vec![0u64; bytes as usize / 8].into_boxed_slice()).as_mut_ptr() as usize]))
                }
                pub fn frames(&self) -> &[usize] { &self.0 }
            }
        }
    }
}
mod memory {
    /// 16 GiB
    pub const FRAME_SIZE: usize = 4096;
    pub mod heap {
        pub const HEAP_MAX_SIZE: usize = 1 << 30;
        pub fn heap_stats() -> (usize, usize) { (0, HEAP_MAX_SIZE) }
    }
    pub mod physical {
        pub fn total_frames() -> usize { 4 << 20 }
        pub fn free_frame_count() -> usize { total_frames() }
    }
    pub mod physmap {
        pub fn phys_to_virt(frame: usize) -> Option<*mut u8> { Some(frame as *mut u8) }
    }
}
mod ipc {
    pub mod event_bus {
        pub const EVT_GPU_PROGRESS: u32 = 0x0104;
        pub const KERNEL: u32 = 0;
        pub struct EventData { pub words: [u32; 5] }
        pub fn channel_emit(channel: u32, _: u32, event: EventData) {
            crate::EVENTS.lock().unwrap().push((channel, event.words));
        }
    }
}
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap_or_else(|e| e.into_inner())
            }
        }
    }
}
mod task {
    pub mod loader {
        pub fn load_windows_suspended(_: &str, _: &str, driver: &str) -> Result<u32, &'static str> {
            Ok(match driver { "slow.json" => 76, "intel.json" => 78, "nvidia.json" => 79, _ => 77 })
        }
        pub fn load_and_run_linux_with_args(_: &str, _: &str, _: &str) -> Result<u32, &'static str> {
            Err("no processor service in this model")
        }
    }
    pub mod scheduler {
        pub struct Pd(u64);
        impl Pd { pub fn as_u64(&self) -> u64 { self.0 } }
        pub fn current_thread_page_directory() -> Option<Pd> { Some(Pd(crate::SPACE.get())) }
        pub mod frost {
            pub enum Scope { Thread(u32) }
            /// The service runs from here on.
            pub fn suspend(Scope::Thread(tid): Scope, on: bool) -> Option<u32> {
                assert!(!on && crate::service_start::is_ours(tid), "{tid} runs without a card of its own");
                crate::RESUMED.lock().unwrap().push(tid);
                Some(1)
            }
        }
        pub fn current_tid() -> u32 { crate::SPACE.get() as u32 }
        /// Only this or the end of its time wakes a thread, as in anyOS.
        pub fn wake_thread(tid: u32) { crate::SLEEPING.lock().unwrap().retain(|&(t, _)| t != tid); }
        pub fn current_thread_uid() -> u16 { crate::USER.get() }
        pub fn kill_linux_process(tid: u32) -> bool {
            crate::KILLED.lock().unwrap().push(tid);
            wake_thread(tid);
            true
        }
        pub fn spawn(watch: extern "C" fn(), _: u32, _: &str) -> u32 {
            crate::WATCH.set(Some(watch));
            42
        }
        pub fn exit_current(_: u32) {}
        pub fn sleep_until(tick: u32) { crate::NOW.set(Some(tick)); }
        pub fn thread_page_directory(_: u32) -> Option<Pd> { Some(Pd(crate::BOSS)) }
        pub fn try_waitpid(tid: u32) -> u32 {
            if matches!(tid, 78 | 79) {
                let ended = crate::STOP_ALL.load(std::sync::atomic::Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(1));
                return if ended { 0 } else { u32::MAX - 1 };
            }
            let now = crate::arch::hal::timer_current_ticks();
            if tid == 77 && now >= 29_990 {
                // Register one watchdog tick before its deadline. Simulate
                // exit after crossing it, before the broker receives release().
                if now >= 30_500 { return 0; }
                crate::as_process(crate::BOSS, || crate::service::register([7; 256], Some(tid)));
            }
            if crate::STOP.get().is_some_and(|s| s.0 == tid) || now > 125_000 {
                return 0;
            }
            u32::MAX - 1
        }
        pub fn terminate_windows_process(tid: u32, pd: u64, code: u32) -> bool {
            crate::STOP.set(Some((tid, pd, code, crate::arch::hal::timer_current_ticks())));
            true
        }
        pub fn user_retirement_requested() -> bool { false }
        pub fn prepare_to_block_until(end: u32) { crate::SLEEPING.lock().unwrap().push((current_tid(), end)); }
        pub fn arm_signal_sleep(until: Option<u32>) -> bool {
            if let Some(end) = until { prepare_to_block_until(end); }
            false
        }
        pub fn schedule() {
            let tid = current_tid();
            loop {
                {
                    let now = crate::arch::hal::timer_current_ticks();
                    let mut sleeping = crate::SLEEPING.lock().unwrap();
                    let Some(i) = sleeping.iter().position(|&(t, _)| t == tid) else { return };
                    if sleeping[i].1.wrapping_sub(now) as i32 <= 0 {
                        sleeping.swap_remove(i);
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        }
    }
}

const BOSS: u64 = 1;
/// What the driver manager has written about the cards
static LIST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// Processes that the broker has ended, in this order.
static KILLED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
/// Services whose first thread runs.
static RESUMED: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
static EVENTS: std::sync::Mutex<Vec<(u32, [u32; 5])>> = std::sync::Mutex::new(Vec::new());

/// Threads that sleep in the broker, and until when.
static SLEEPING: std::sync::Mutex<Vec<(u32, u32)>> = std::sync::Mutex::new(Vec::new());
static SKIPPED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn until_it_waits(space: u64) {
    let since = std::time::Instant::now();
    while !SLEEPING.lock().unwrap().iter().any(|&(tid, _)| tid == space as u32) {
        assert!(since.elapsed() < Duration::from_secs(30), "{space} does not wait");
        thread::sleep(Duration::from_micros(100));
    }
}
/// The time that nobody has skipped is short. So whoever returns was woken.
fn woken<T>(waits: thread::JoinHandle<T>) -> T {
    let since = SKIPPED.load(std::sync::atomic::Ordering::Relaxed);
    let from = std::time::Instant::now();
    let result = waits.join().unwrap();
    assert!(from.elapsed() < Duration::from_secs(4) && since == SKIPPED.load(std::sync::atomic::Ordering::Relaxed), "nobody woke it");
    result
}
/// Run `f` as the process `space` until it waits, and let its patience end.
fn patience_ends<T: Send + 'static>(space: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
    end_patience(space, process(space, f))
}
fn end_patience<T>(space: u64, waits: thread::JoinHandle<T>) -> T {
    until_it_waits(space);
    SKIPPED.fetch_add(6000, std::sync::atomic::Ordering::Relaxed);
    waits.join().unwrap()
}

/// Run `f` as the process `space`. It ends afterwards, like a program does.
fn process<T: Send + 'static>(space: u64, f: impl FnOnce() -> T + Send + 'static) -> thread::JoinHandle<T> {
    thread::spawn(move || {
        SPACE.set(space);
        f()
    })
}
fn as_process<T>(space: u64, f: impl FnOnce() -> T) -> T {
    let before = SPACE.replace(space);
    let result = f();
    SPACE.set(before);
    result
}
#[test]
fn startup_deadline_and_only_workers_of_the_registered_service() {
    let _turn = turn();
    assert!(!as_process(10, || service::join(Some(77))), "a Windows program for the service of Linux");
    service::release(BOSS);
    assert_eq!(service::in_use(None), None);
    *LIST.lock().unwrap() = "card=01:00.0 10de:1436\nvulkan=slow.json\ncard=02:00.0 10de:1436\nvulkan=next.json".into();
    assert_eq!(service_start::generation(), 0);
    // Let the caller exhaust its own 15 s first, then run the queued
    // watchdog with its own clock, starting at zero.
    NOW.set(Some(0));
    assert_eq!(service_start::ready(), None);
    assert_eq!(NOW.get(), Some(15_000));
    NOW.set(Some(0));
    WATCH.take().unwrap()();
    assert_eq!(STOP.take(), Some((76, BOSS, 1, 30_000)));
    // The next program gets the other card.
    NOW.set(Some(0));
    assert_eq!(service_start::ready(), None);
    NOW.set(Some(0));
    WATCH.take().unwrap()();
    NOW.set(None);
    assert_eq!(service::in_use(Some(76)), None);
    assert_eq!(service::in_use(Some(77)), Some(false));
    assert_ne!(service::card_generation(Some(77)), 0);
    assert!(!service::retire(77, Some(BOSS), true), "registration won the race");
    assert!(!as_process(10, || service::join(None)), "a Linux program for the service of Windows");
    assert!(!as_process(10, || service::join(Some(78))), "started by somebody else");
    assert!(as_process(10, || service::join(Some(77))));
    service::release(BOSS);
}

#[test]
fn the_desktop_and_a_program_on_two_cards() {
    let _turn = turn();
    *LIST.lock().unwrap() = "card=00:02.0 8086:191b\nvulkan=intel.json\ncard=01:00.0 10de:1436\nvulkan=nvidia.json".into();
    // Both services start at the first question, each in its own thread, and run until
    // the test ends them. They register like the real ones.
    let run = |tid: u32, space: u64| {
        let watch = WATCH.take().expect("somebody starts it");
        let thread = process(0, move || { NOW.set(None); watch() });
        let since = std::time::Instant::now();
        while !RESUMED.lock().unwrap().contains(&tid) {
            assert!(since.elapsed() < Duration::from_secs(20), "{tid} is the wrong card");
            thread::sleep(Duration::from_millis(1));
        }
        assert!(as_process(space, || service::register([tid as u8; 256], Some(tid))));
        thread
    };
    let first = |space: u64| { NOW.set(Some(0)); let r = as_process(space, service_start::ready); NOW.set(None); assert_eq!(r, None); };
    first(DESKTOP);
    let intel = run(78, 2);
    first(100);
    let nvidia = run(79, 3);
    let of = |space| as_process(space, service_start::ready);
    assert_eq!((of(DESKTOP), of(100), of(101)), (Some(Some(78)), Some(Some(79)), Some(Some(78))));
    assert!(WATCH.take().is_none(), "one service for each card");
    assert_eq!(service::caps(of(100).unwrap()), Some([79; 256]));
    let number = |space| as_process(space, service_start::generation);
    assert!(number(100) != 0 && number(101) != 0 && number(100) != number(101) && number(101) == number(DESKTOP));

    // Each gets a worker of its own card, and none of the other one.
    let work = |space: u64, boss: u32| {
        assert!(as_process(space, || service::join(Some(boss))));
        process(space, || while let Some(job) = service::next() { service::answer(id(&job), true, None); })
    };
    let (a, b) = (work(20, 78), work(21, 79));
    assert!(!as_process(20, || service::join(Some(79))), "one worker, one card");
    for part in [2, 3, 20, 21] {
        assert_eq!(as_process(part, || service::open(Some(79))), None, "{part} draws for others");
    }
    let desk = as_process(DESKTOP, || service::open(service_start::told().unwrap())).unwrap();
    let game = as_process(100, || service::open(service_start::told().unwrap())).unwrap();
    assert_eq!((service::in_use(Some(78)), service::in_use(Some(79))), (Some(true), Some(true)));
    assert!(as_process(DESKTOP, || service::control(desk, &[190])) && as_process(100, || service::control(game, &[190])));
    assert!(!as_process(100, || service::control(desk, &[190])) && !as_process(100, || service::close(desk)));

    // The driver of the faster card crashes: the desktop goes on, and the game loses its instance.
    service::release(3);
    assert!(!as_process(100, || service::control(game, &[190])));
    assert!(as_process(DESKTOP, || service::control(desk, &[190])));
    assert_eq!(service::in_use(Some(79)), None);
    assert_eq!(*KILLED.lock().unwrap(), [21]);
    b.join().unwrap();
    service::release(DESKTOP);
    assert_eq!(service::in_use(Some(78)), Some(false));
    service::release(2);
    a.join().unwrap();
    STOP_ALL.store(true, std::sync::atomic::Ordering::Relaxed);
    intel.join().unwrap();
    nvidia.join().unwrap();
    for space in [100, 101] { service::release(space); }
}
/// The processes of the services have ended.
static STOP_ALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The tests share one broker, so they take turns, each with a new service.
fn turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = TURN.lock().unwrap_or_else(|e| e.into_inner());
    service::release(BOSS);
    KILLED.lock().unwrap().clear();
    SLEEPING.lock().unwrap().clear();
    EVENTS.lock().unwrap().clear();
    assert!(as_process(BOSS, || service::register([7; 256], None)));
    guard
}
fn id(job: &service::Order) -> u32 { word(job, 0) }
fn op(job: &service::Order) -> u32 { word(job, 1) }
fn instance(job: &service::Order) -> u32 { word(job, 2) }
fn word(job: &service::Order, at: usize) -> u32 {
    u32::from_ne_bytes(job.job.bytes()[at * 4..][..4].try_into().unwrap())
}
/// A worker that says yes to everything and reports the jobs it has seen.
fn worker(space: u64) -> (thread::JoinHandle<()>, mpsc::Receiver<(u32, u32)>) {
    let (tell, seen) = mpsc::channel();
    assert!(as_process(space, || service::join(None)));
    let thread = process(space, move || {
        while let Some(job) = service::next() {
            let _ = tell.send((op(&job), instance(&job)));
            let memory = (op(&job) == Op::Memory as u32).then_some(Memory::Device(drivers::module::device::Held));
            service::answer(id(&job), true, memory);
        }
    });
    (thread, seen)
}

#[test]
fn every_program_has_a_worker_of_its_own() {
    let _turn = turn();
    let (one, seen_one) = worker(10);
    let (two, seen_two) = worker(11);
    let a = as_process(100, open).unwrap();
    let b = as_process(101, open).unwrap();
    assert!(a & MARK != 0 && a != b);
    for _ in 0..50 {
        assert!(as_process(100, || service::control(a, &[190])));
        assert!(as_process(101, || service::memory(b, 4096, 0, None)).is_some());
    }
    // Another program's instance is out of reach.
    assert!(!as_process(101, || service::control(a, &[190])));
    assert!(as_process(101, || service::memory(a, 4096, 0, None)).is_none());
    assert!(!as_process(101, || service::close(a)));
    assert!(as_process(100, || service::close(a)));
    assert_eq!(KILLED.lock().unwrap().len(), 1);
    service::release(101); // ends without closing
    let mut killed = KILLED.lock().unwrap().clone();
    killed.sort();
    assert_eq!(killed, [10, 11], "each worker ends with its program");
    one.join().unwrap();
    two.join().unwrap();
    let mut seen = [seen_one, seen_two].map(|s| s.iter().collect::<Vec<_>>());
    seen.sort_by_key(|s| s[0].1);
    for (jobs, own) in seen.iter().zip([a, b]) {
        assert_eq!(jobs.len(), 51);
        assert!(jobs.iter().all(|&(_, instance)| instance == own));
    }
}

#[test]
fn nobody_else_can_answer() {
    let _turn = turn();
    assert!(as_process(10, || service::join(None)) && as_process(11, || service::join(None)));
    let opened = process(100, open);
    let job = as_process(10, service::next).unwrap();
    // A spare worker, a program and the service itself all fail.
    for other in [11, 100, BOSS, 55] {
        assert!(!as_process(other, || service::answer(id(&job), true, None)));
        assert_eq!(as_process(other, service::is_worker), other == 11);
    }
    assert!(as_process(10, || service::answer(id(&job), true, None)));
    assert!(!as_process(10, || service::answer(id(&job), true, None)), "only once");
    let instance = opened.join().unwrap().unwrap();

    // Once the program has closed, a worker that goes on gets nothing any more.
    let waits = process(100, move || service::control(instance, &[190]));
    let job = as_process(10, service::next).unwrap();
    assert!(as_process(100, || service::close(instance)));
    assert_eq!(*KILLED.lock().unwrap(), [10]);
    assert!(!as_process(10, || service::answer(id(&job), true, None)));
    assert!(as_process(10, service::next).is_none() && !as_process(10, service::is_worker));
    assert!(!woken(waits), "told at once");
    service::release(10);
    service::release(100);
}

#[test]
fn a_silent_worker_is_ended() {
    let _turn = turn();
    assert!(as_process(10, || service::join(None)));
    let opened = process(100, open);
    let job = as_process(10, service::next).unwrap();
    assert!(as_process(10, || service::answer(id(&job), true, None)));
    let instance = opened.join().unwrap().unwrap();
    // A refusal is an answer.
    let refused = process(100, move || service::control(instance, &[190]));
    let job = as_process(10, service::next).unwrap();
    assert!(as_process(10, || service::answer(id(&job), false, None)));
    assert!(!refused.join().unwrap() && KILLED.lock().unwrap().is_empty());
    assert!(!patience_ends(100, move || service::control(instance, &[190])));
    assert_eq!(*KILLED.lock().unwrap(), [10]);
    // Nobody waits for it a second time.
    let since = std::time::Instant::now();
    assert!(!as_process(100, || service::control(instance, &[190])));
    assert!(since.elapsed() < Duration::from_secs(3));
    service::release(10);
    service::release(100);
}

#[test]
fn a_lost_worker_only_hits_its_program() {
    let _turn = turn();
    assert!(as_process(10, || service::join(None)));
    let opened = process(100, open);
    let job = as_process(10, service::next).unwrap();
    assert!(as_process(10, || service::answer(id(&job), true, None)));
    let a = opened.join().unwrap().unwrap();
    let (other, _seen) = worker(11);
    let b = as_process(101, open).unwrap();

    let waits = process(100, move || service::control(a, &[190]));
    let job = as_process(10, service::next).unwrap();
    assert_eq!(op(&job), Op::Control as u32);
    let since = std::time::Instant::now();
    service::release(10);
    assert!(!waits.join().unwrap());
    assert!(since.elapsed() < Duration::from_secs(3), "told at once, not after the timeout");
    assert!(!as_process(100, || service::control(a, &[190])));
    assert!(as_process(101, || service::control(b, &[190])));

    // The next worker does not inherit the instance, but takes a new one.
    let (next, seen) = worker(12);
    let c = as_process(100, open).unwrap();
    assert_eq!(seen.recv().unwrap(), (Op::Open as u32, c));
    service::release(100);
    service::release(101);
    next.join().unwrap();
    other.join().unwrap();
}

#[test]
fn limits_and_a_lost_service() {
    let _turn = turn();
    // Nobody takes the job: the program gets an answer after its patience.
    assert!(patience_ends(100, open).is_none());
    assert!(!as_process(BOSS, || service::join(None)), "the service does not work itself");
    for space in 10..14 {
        assert!(as_process(space, || service::join(None)));
    }
    assert!(!as_process(10, || service::join(None)), "once");
    assert!(!as_process(14, || service::join(None)), "enough spare ones");
    assert!(!as_process(200, || service::register([0; 256], None)), "one service");
    // The late job is gone, so this worker waits until the service ends.
    let waits = process(10, service::next);
    until_it_waits(10);
    service::release(BOSS);
    assert!(waits.join().unwrap().is_none());
    assert!(service::caps(None).is_none());
    assert!(!as_process(11, service::is_worker));
    assert_eq!(*KILLED.lock().unwrap(), [10, 11, 12, 13]);
}

#[test]
fn memory_goes_back_at_once() {
    let _turn = turn();
    let (thread, seen) = worker(10);
    let a = as_process(100, open).unwrap();
    let new = |bytes| as_process(100, || service::memory(a, bytes, 0, None)).map(|(_, id)| id);
    let pieces: Vec<u32> = (0..4096).map(|_| new(8192).unwrap()).collect();
    assert!(new(4096).is_none(), "the limit");
    let free = |space, instance, id| as_process(space, || service::free(instance, id, id as u64 * 4096));
    for &id in &pieces {
        as_process(100, || service::placed(a, id, id as u64 * 4096));
    }
    assert_eq!(as_process(100, || service::free(a, pieces[0], 4096)), None, "at another address");
    assert_eq!(free(101, a, pieces[0]), None, "of another program");
    assert_eq!(free(100, a ^ 1, pieces[0]), None, "of another instance");
    assert_eq!(free(100, a, pieces[0]), Some(8192));
    assert_eq!(free(100, a, pieces[0]), None, "only once");
    assert!(new(4096).is_some(), "room again");
    assert!(new(4096).is_none());
    // The worker has heard of it, in the right order.
    assert!(as_process(100, || service::control(a, &[190])));
    let jobs: Vec<u32> = seen.try_iter().map(|(op, _)| op).collect();
    assert_eq!(jobs[4097..], [Op::Free as u32, Op::Memory as u32, Op::Control as u32]);
    assert!(as_process(100, || service::close(a)));
    thread.join().unwrap();
}

#[test]
fn a_program_can_choose_numbers() {
    let _turn = turn();
    let (first, _a) = worker(10);
    let (second, _b) = worker(11);
    let a = as_process(100, open).unwrap();
    let b = as_process(101, open).unwrap();
    let new = |space, instance, n| {
        as_process(space, || service::memory(instance, 4096, 0, std::num::NonZeroU32::new(n))).map(|(_, id)| id)
    };
    assert_eq!(new(100, a, 7), Some(7));
    assert_eq!(new(100, a, 7), None, "in use");
    assert_eq!(new(101, b, 7), Some(7), "another program has its own numbers");
    assert_eq!(new(100, a, MARK | 7), None);
    // The kernel's own numbers avoid those of the program.
    let next = new(100, a, 0).unwrap();
    let own = next + 20..next + 40;
    for n in own.clone() {
        assert_eq!(new(100, a, n), Some(n));
    }
    let more: Vec<u32> = (0..40).map(|_| new(100, a, 0).unwrap()).collect();
    assert!(more.iter().all(|n| !own.contains(n)) && more.iter().any(|&n| n > next + 40));
    assert_eq!(as_process(100, || service::free(a, 7, 0)), Some(4096));
    assert_eq!(new(100, a, 7), Some(7), "free again");
    assert!(as_process(100, || service::close(a)));
    assert!(as_process(101, || service::close(b)));
    first.join().unwrap();
    second.join().unwrap();
}

/// Opens an instance for 100 whose worker 10 the test plays itself, with a board.
fn watched(channel: u32) -> (u32, impl Fn(usize) -> u64) {
    assert!(as_process(10, || service::join(None)));
    let opened = process(100, open);
    let job = as_process(10, service::next).unwrap();
    assert!(as_process(10, || service::answer(id(&job), true, None)));
    let instance = opened.join().unwrap().unwrap();
    let board = service_fences::Board::new().unwrap();
    let page = board.pages().frames()[0] as *const u64;
    assert!(as_process(100, || service::watch(instance, channel, board)));
    // The kernel writes it behind the compiler's back.
    (instance, move |word| { assert!(word < 512); unsafe { page.add(word).read_volatile() } })
}
fn event(instance: u32, timeline: u32, number: u64) -> [u32; 5] {
    [0x0104, instance, timeline, number as u32, (number >> 32) as u32]
}

#[test]
fn fences_and_commands_stay_in_order() {
    let _turn = turn();
    let (a, page) = watched(5);
    let fence = |space, line, n| as_process(space, || service::fence(a, line, n));
    let commands = |space, n: usize| as_process(space, || service::commands(a, vec![n as u8; n]));
    let big = (7 << 32) + 1;
    assert!(commands(100, 8) && fence(100, 3, 5) && commands(100, 65536) && fence(100, 3, big) && fence(100, 0, 1));
    // Nothing of this reaches the worker.
    assert!(!fence(100, 3, big) && !fence(100, 3, 4) && !fence(100, 1, 0) && !fence(100, 64, 1) && !fence(100, u32::MAX, 1));
    assert!(!commands(100, 0) && !commands(100, 6) && !commands(100, 65540));
    assert!(!fence(101, 4, 1) && !commands(101, 8));
    let second = service_fences::Board::new().unwrap();
    assert!(!as_process(100, || service::watch(a, 6, second)), "one board per instance");

    let jobs: Vec<_> = (0..5).map(|_| as_process(10, service::next).unwrap()).collect();
    assert_eq!(jobs.iter().map(op).collect::<Vec<_>>(), [6, 7, 6, 7, 7]);
    assert_eq!(jobs.iter().map(|j| j.data.len()).collect::<Vec<_>>(), [8, 0, 65536, 0, 0]);
    assert_eq!((word(&jobs[3], 3), word(&jobs[3], 6), word(&jobs[3], 7)), (3, 1, 7), "timeline and number");

    // Only the worker reports, and only what somebody has asked for.
    let reached = |space, line, n| as_process(space, || service::reached(line, n));
    assert!(!reached(100, 3, 5) && !reached(11, 3, 5) && !reached(10, 3, big + 1) && !reached(10, 9, 1) && !reached(10, 64, 1));
    assert!(EVENTS.lock().unwrap().is_empty() && (0..512).all(|w| page(w) == 0));
    assert!(reached(10, 0, 1) && reached(10, 3, big) && !reached(10, 3, 5), "a later one stands for the earlier ones");
    assert_eq!(*EVENTS.lock().unwrap(), [(5, event(a, 0, 1)), (5, event(a, 3, big))]);
    assert_eq!((page(0), page(3), page(64)), (1, big, 0));

    // After closing, the page stays and nothing comes any more.
    assert!(as_process(100, || service::close(a)));
    assert!(!reached(10, 3, big) && !fence(100, 3, big + 5) && !commands(100, 8));
    service::release(10);
    assert_eq!((page(3), page(64), EVENTS.lock().unwrap().len()), (big, 0, 2));
    service::release(100);
}

#[test]
fn a_lost_worker_is_reported_once() {
    let _turn = turn();
    let (a, page) = watched(5);
    let fence = |n| as_process(100, || service::fence(a, 1, n));
    assert!(fence(1));
    service::release(10);
    assert_eq!((page(1), page(64)), (0, 1));
    assert_eq!(*EVENTS.lock().unwrap(), [(5, event(a, u32::MAX, 0))]);
    assert!(!fence(2) && !as_process(100, || service::commands(a, vec![0; 8])));
    // The next instance has another number, and its board starts anew.
    assert!(as_process(100, || service::close(a)));
    let (b, page) = watched(5);
    assert!(b != a && page(64) == 0);
    // Whoever watches after the loss hears of it too.
    service::release(BOSS);
    assert_eq!(page(64), 1);
    assert_eq!(EVENTS.lock().unwrap()[1..], [(5, event(b, u32::MAX, 0))]);
    service::release(10);
    service::release(100);
    assert_eq!(EVENTS.lock().unwrap().len(), 2);
}

#[test]
fn a_program_far_ahead_waits_for_its_worker() {
    let _turn = turn();
    let (a, page) = watched(5);
    for n in 1..=64 {
        assert!(as_process(100, || service::fence(a, 0, n)));
    }
    let waits = process(100, move || service::commands(a, vec![1; 64]));
    until_it_waits(100);
    assert!(!waits.is_finished());
    for _ in 0..64 {
        assert_eq!(op(&as_process(10, service::next).unwrap()), 7);
    }
    let job = as_process(10, service::next).unwrap();
    assert_eq!((op(&job), word(&job, 8), job.data.len()), (6, 1, 64), "this one wants an answer");
    assert!(as_process(10, || service::answer(id(&job), true, None)));
    assert!(waits.join().unwrap());
    // Many bytes count as well. A worker that does not take them is ended.
    for _ in 0..16 {
        assert!(as_process(100, || service::commands(a, vec![1; 65536])));
    }
    assert!(!patience_ends(100, move || service::commands(a, vec![1; 4])));
    assert_eq!(*KILLED.lock().unwrap(), [10]);
    assert_eq!(page(64), 1);
    service::release(10);
    service::release(100);
}

#[test]
fn a_program_without_an_instance_takes_no_place() {
    let _turn = turn();
    // Far more programs than there are places, and all of them go on running.
    for space in 1000..1200 {
        let (thread, _seen) = worker(space);
        let instance = as_process(space + 1000, open).expect("a place");
        assert_eq!(service::in_use(None), Some(true));
        assert!(as_process(space + 1000, || service::close(instance)));
        assert_eq!(service::in_use(None), Some(false));
        thread.join().unwrap();
    }
    // The same without a worker, when opening fails.
    for space in 3000..3100 {
        assert!(patience_ends(space, open).is_none());
    }
    assert_eq!(service::in_use(None), Some(false));
    // Memory outlasts its instance, so the program keeps its place until then.
    let (thread, _seen) = worker(10);
    let a = as_process(100, open).unwrap();
    let (_, id) = as_process(100, || service::memory(a, 4096, 0, None)).unwrap();
    as_process(100, || service::placed(a, id, 4096));
    assert!(as_process(100, || service::close(a)));
    assert_eq!(service::in_use(None), Some(true));
    assert_eq!(as_process(100, || service::free(a, id, 4096)), Some(4096));
    assert_eq!(service::in_use(None), Some(false));
    thread.join().unwrap();
}

#[test]
fn a_user_leaves_room_for_others() {
    let _turn = turn();
    let mut threads = Vec::new();
    let mut next = 10_000;
    let mut open = |user, space: u64| {
        next += 1;
        let (thread, _) = worker(next);
        USER.set(user);
        let instance = as_process(space, open);
        USER.set(1000);
        if instance.is_none() {
            service::release(next); // nobody took this worker
            task::scheduler::wake_thread(next as u32);
        }
        threads.push(thread);
        instance.is_some()
    };
    // Many programs with one instance each.
    let programs = (0..70).filter(|&n| open(1000, 100 + n)).count();
    assert_eq!(programs, 64);
    assert!(open(1001, 300), "another user");
    assert!((301..364).all(|space| open(0, space)), "the system");
    assert!(!open(0, 364), "all places are taken");
    for space in 100..370 {
        service::release(space);
    }
    // Few programs with many instances.
    let instances = (0..8 * 32).filter(|n| open(1000, 400 + n / 32)).count();
    assert_eq!(instances, 192);
    assert!(open(1001, 500), "another user");
    for space in 400..501 {
        service::release(space);
    }
    assert_eq!(service::in_use(None), Some(false));
    threads.into_iter().for_each(|t| t.join().unwrap());
}

#[test]
fn answers_outlast_their_worker() {
    let _turn = turn();
    let (a, page) = watched(5);
    // Two threads wait. One has its answer when the worker ends, one has not.
    let waits = [100, 101].map(|_| process(100, move || service::control(a, &[190])));
    let first = as_process(10, service::next).unwrap();
    let second = as_process(10, service::next).unwrap();
    assert!(id(&first) != id(&second));
    until_it_waits(100);
    assert!(as_process(10, || service::answer(id(&first), true, None)));
    service::release(10);
    let mut results = waits.map(woken);
    results.sort();
    assert_eq!(results, [false, true]);
    assert_eq!((page(64), EVENTS.lock().unwrap().len()), (1, 1), "told once");
    service::release(100);
}

#[test]
fn a_full_queue_keeps_the_order_of_fences() {
    let _turn = turn();
    let (a, _page) = watched(5);
    let worker = process(10, || {
        let mut last = 0;
        while let Some(job) = service::next() {
            let number = u64::from_ne_bytes(job.job.bytes()[24..32].try_into().unwrap());
            assert!(number > last, "{number} after {last}");
            last = number;
            service::answer(id(&job), true, None);
        }
        last
    });
    // Several threads are ahead of the worker at once. A number that comes too
    // late is refused, but none that was accepted may overtake another.
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let programs: Vec<_> = (0..8).map(|_| process(100, move || {
        (0..5000).filter(|_| service::fence(a, 0, NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed))).count()
    })).collect();
    let accepted: usize = programs.into_iter().map(|p| p.join().unwrap()).sum();
    assert!(accepted > 1000, "{accepted}");
    service::release(BOSS);
    assert!(worker.join().unwrap() > 0);
}

#[test]
fn a_program_can_open_many_instances() {
    let _turn = turn();
    let (mut threads, mut opened) = (Vec::new(), Vec::new());
    for space in 10..42 {
        threads.push(worker(space).0);
        opened.push(as_process(100, crate::open).unwrap());
    }
    let (more, _seen) = worker(42);
    assert!(as_process(100, open).is_none(), "the limit");
    assert!(as_process(100, || service::close(opened[0])));
    assert!(as_process(100, open).is_some());
    service::release(100);
    assert_eq!(KILLED.lock().unwrap().len(), 33);
    threads.into_iter().chain([more]).for_each(|t| t.join().unwrap());
}
