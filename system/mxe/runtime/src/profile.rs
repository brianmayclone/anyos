//! Where a program spends its processor time, and whether its sound was ready in
//! time. Only with `MXE_PROFILE=FILE`, for measurements by developers.
//!
//! The timer of the kernel interrupts whichever thread runs. The handler counts the
//! place in a table without locks; a thread writes the table to the file now and then.
//! `FILE.PID.calls` says where every thread is, also the ones that wait.
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

const PLACES: usize = 1 << 15;
const EVERY_US: i64 = 1000;
/// What the processor was doing, in the upper bits of a key.
const KINDS: [&str; 3] = ["host", "translated", "program"];

static ON: AtomicBool = AtomicBool::new(false);
static KEYS: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
static COUNTS: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
static LOST: AtomicU64 = AtomicU64::new(0);
static HOST: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

extern "C" {
    static __ehdr_start: u8;
    static _etext: u8;
}

pub fn on() -> bool {
    ON.load(Relaxed)
}

/// The calls of the thread that was asked last, and how many there are. Zero while it has not answered.
static CALLS: [AtomicUsize; 48] = [const { AtomicUsize::new(0) }; 48];
static ANSWER: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);

/// Asks every thread where it is. One that waits is woken for a moment and waits again.
fn calls() -> String {
    let mut text = String::new();
    let me = unsafe { libc::syscall(libc::SYS_gettid) };
    let Ok(all) = std::fs::read_dir("/proc/self/task") else { return "no list of threads\n".into() };
    for thread in all.flatten().filter_map(|t| t.file_name().to_str()?.parse::<libc::c_long>().ok()).filter(|t| *t != me) {
        ANSWER.store(0, Release);
        ASKED.store(thread as u64, Release);
        unsafe { libc::syscall(libc::SYS_tgkill, std::process::id(), thread, libc::SIGPROF) };
        let mut n = 0;
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(1));
            n = ANSWER.load(Acquire);
            if n != 0 {
                break;
            }
        }
        text += &format!("thread {thread}{}\n", if n == 0 { ": no answer" } else { "" });
        for call in CALLS.iter().take(n.saturating_sub(1)) {
            let at = call.load(Relaxed);
            text += &format!("  {}\n", crate::dyld::describe(at).unwrap_or_else(|| format!("{at:#x}")));
        }
    }
    text
}

unsafe extern "C" fn sample(_: libc::c_int, _: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let me = libc::syscall(libc::SYS_gettid) as u64;
    if ASKED.compare_exchange(me, 0, AcqRel, Relaxed).is_ok() {
        let mut n = 0;
        if crate::arm64::caller().is_some() {
            crate::arm64::each_call(|call| {
                CALLS[n].store(call, Relaxed);
                n += 1;
                n < CALLS.len()
            });
        }
        ANSWER.store(n + 1, Release);
        return;
    }
    let at = (*(context as *const libc::ucontext_t)).uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
    // Translated code has no address that means anything. The function that it
    // returns to does, and it is in the registers of the program at any time.
    let (kind, place) = if (HOST[0].load(Relaxed)..HOST[1].load(Relaxed)).contains(&at) {
        (0, at)
    } else if let Some(from) = crate::arm64::caller() {
        (1, from)
    } else {
        (2, at)
    };
    let key = (place as u64 & (1 << 56) - 1) | (kind + 1) << 60;
    let mut slot = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 49) as usize % PLACES;
    for _ in 0..64 {
        let old = KEYS[slot].load(Relaxed);
        if old == key || old == 0 && KEYS[slot].compare_exchange(0, key, Relaxed, Relaxed).map_or_else(|k| k == key, |_| true) {
            COUNTS[slot].fetch_add(1, Relaxed);
            return;
        }
        slot = (slot + 1) % PLACES;
    }
    LOST.fetch_add(1, Relaxed);
}

/// One line for each place, most time first: samples, kind, address and name.
fn write(path: &std::path::Path, since: Instant) {
    let mut all: Vec<(u64, u64)> = (0..PLACES).map(|n| (COUNTS[n].load(Relaxed), KEYS[n].load(Relaxed))).filter(|p| p.0 != 0).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    let mut sum = [0u64; 3];
    all.iter().for_each(|&(n, key)| sum[(key >> 60) as usize - 1] += n);
    let mut text = format!("after {:.1} s: {} lost", since.elapsed().as_secs_f32(), LOST.load(Relaxed));
    KINDS.iter().zip(sum).for_each(|(kind, n)| text += &format!(", {kind} {n}"));
    text += &format!("\n{}\n", SOUND.describe());
    for (n, key) in all.into_iter().take(400) {
        let (kind, at) = ((key >> 60) as usize - 1, (key & (1 << 56) - 1) as usize);
        let name = if kind == 0 { format!("{:#x}", at - HOST[0].load(Relaxed)) } else { crate::dyld::describe(at).unwrap_or_else(|| format!("{at:#x}")) };
        text += &format!("{n} {} {name}\n", KINDS[kind]);
    }
    let _ = std::fs::write(path, text);
}

/// The timer outlives `exec`, the handler does not. So it stops before one.
pub fn tick(run: bool) {
    if on() {
        let every = libc::timeval { tv_sec: 0, tv_usec: if run { EVERY_US } else { 0 } };
        unsafe { libc::setitimer(libc::ITIMER_PROF, &libc::itimerval { it_interval: every, it_value: every }, std::ptr::null_mut()) };
    }
}

/// Before the first instruction of the program.
pub fn start() {
    let Some(path) = std::env::var_os("MXE_PROFILE") else { return };
    // Every process has a file of its own.
    let path = std::path::PathBuf::from(format!("{}.{}", path.to_string_lossy(), std::process::id()));
    unsafe {
        HOST[0].store(&raw const __ehdr_start as usize, Relaxed);
        HOST[1].store(&raw const _etext as usize, Relaxed);
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = sample as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        libc::sigaction(libc::SIGPROF, &action, std::ptr::null_mut());
    }
    ON.store(true, Relaxed);
    tick(true);
    let since = Instant::now();
    let _ = std::thread::Builder::new().spawn(move || loop {
        std::thread::sleep(Duration::from_secs(2));
        write(&path, since);
        let mut other = path.clone().into_os_string();
        other.push(".calls");
        let _ = std::fs::write(other, calls());
    });
}

/// How the program kept up with the sound card.
pub struct Sound {
    /// Times in microseconds since the start, 0 for none.
    asked: AtomicU64,
    parts: AtomicU64,
    frames: AtomicU64,
    late: AtomicU64,
    work: AtomicU64,
    longest: AtomicU64,
}
pub static SOUND: Sound = Sound {
    asked: AtomicU64::new(0), parts: AtomicU64::new(0), frames: AtomicU64::new(0),
    late: AtomicU64::new(0), work: AtomicU64::new(0), longest: AtomicU64::new(0),
};
impl Sound {
    fn now() -> u64 {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
        t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
    }
    /// The loop of the device asked how much is still to be heard and computes the next part now.
    pub fn asked(&self) {
        self.asked.store(Self::now(), Relaxed);
    }
    /// A part arrived when `queued` frames were still to be heard.
    pub fn wrote(&self, frames: u64, queued: u64) {
        let asked = self.asked.swap(0, Relaxed);
        if asked != 0 {
            let took = Self::now() - asked;
            self.work.fetch_add(took, Relaxed);
            self.longest.fetch_max(took, Relaxed);
            // The first part always finds an empty queue.
            if self.parts.fetch_add(1, Relaxed) > 0 && queued == 0 {
                self.late.fetch_add(1, Relaxed);
            }
        }
        self.frames.fetch_add(frames, Relaxed);
    }
    fn describe(&self) -> String {
        let (parts, frames, work) = (self.parts.load(Relaxed), self.frames.load(Relaxed), self.work.load(Relaxed));
        if parts == 0 {
            return "no sound".into();
        }
        format!("sound: {parts} parts, {:.1} s, {} late, computing took {:.2} % of the time, at most {} us for a part",
            frames as f64 / 48000., self.late.load(Relaxed), work as f64 / (frames.max(1) as f64 / 48000. * 1e4), self.longest.load(Relaxed))
    }
}
