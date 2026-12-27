//! Where a program spends its processor time, and whether its sound was ready in
//! time. Only with `MXE_PROFILE=FILE`, for measurements by developers.
//!
//! The timer of the kernel interrupts whichever thread runs. The handler counts the
//! place in a table without locks; a thread writes the table to the file now and then.
//! `FILE.PID.steps` gets the busiest threads of every two seconds and where they
//! were, working or waiting.
//! `FILE.PID.calls` says where every thread is, also the ones that wait.
use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

const PLACES: usize = 1 << 15;
const EVERY_US: i64 = 1000;
/// What the processor was doing, in the upper bits of a key.
const KINDS: [&str; 3] = ["host", "translated", "program"];

const ADDRESS: u64 = (1 << 47) - 1;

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
static CALLS: [AtomicUsize; 49] = [const { AtomicUsize::new(0) }; 49];
static ANSWER: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicU64 = AtomicU64::new(0);

/// Asks a thread where it is: first the place in the host or in translated code,
/// then the calls of the program. One that waits is woken for a moment and waits again.
fn ask(thread: libc::c_long) -> Option<Vec<usize>> {
    ANSWER.store(0, Release);
    ASKED.store(thread as u64, Release);
    unsafe { libc::syscall(libc::SYS_tgkill, std::process::id(), thread, libc::SIGPROF) };
    for _ in 0..500 {
        std::thread::sleep(Duration::from_micros(100));
        let n = ANSWER.load(Acquire);
        if n != 0 {
            return Some(CALLS[..n].iter().map(|c| c.load(Relaxed)).collect());
        }
    }
    None
}

fn threads() -> Vec<libc::c_long> {
    let me = unsafe { libc::syscall(libc::SYS_gettid) };
    let Ok(all) = std::fs::read_dir("/proc/self/task") else { return Vec::new() };
    all.flatten().filter_map(|t| t.file_name().to_str()?.parse().ok()).filter(|t| *t != me).collect()
}

fn place(at: usize) -> String {
    if (HOST[0].load(Relaxed)..HOST[1].load(Relaxed)).contains(&at) {
        return format!("host {:#x}", at - HOST[0].load(Relaxed));
    }
    crate::dyld::describe(at).unwrap_or_else(|| "translated".into())
}

fn calls() -> String {
    let mut text = String::new();
    for thread in threads() {
        let found = ask(thread);
        text += &format!("thread {thread}{}\n", if found.is_none() { ": no answer" } else { "" });
        found.iter().flatten().for_each(|call| text += &format!("  {}\n", place(*call)));
    }
    text
}

/// The ticks that each thread has used.
fn used() -> HashMap<libc::c_long, u64> {
    let ticks = |t: libc::c_long| {
        let stat = std::fs::read_to_string(format!("/proc/self/task/{t}/stat")).or_else(|_| std::fs::read_to_string(format!("/proc/{t}/stat"))).ok()?;
        let mut rest = stat.rsplit_once(')')?.1.split_whitespace().skip(11);
        Some(rest.next()?.parse::<u64>().ok()? + rest.next()?.parse::<u64>().ok()?)
    };
    threads().into_iter().filter_map(|t| Some((t, ticks(t)?))).collect()
}

/// Watches the threads for two seconds that worked most in the time before.
fn step(since: Instant, before: &mut HashMap<libc::c_long, u64>) -> String {
    let now = used();
    let mut busy: Vec<(u64, libc::c_long)> = now.iter().map(|(t, n)| (n - before.get(t).copied().unwrap_or(0).min(*n), *t)).filter(|b| b.0 != 0).collect();
    *before = now;
    busy.sort_unstable_by(|a, b| b.cmp(a));
    let mut text = format!("== {:.1} s, {} ticks of {} threads\n", since.elapsed().as_secs_f32(), busy.iter().map(|b| b.0).sum::<u64>(), busy.len());
    busy.truncate(4);
    let mut found: Vec<HashMap<String, u32>> = vec![HashMap::new(); busy.len()];
    if busy.is_empty() {
        std::thread::sleep(Duration::from_secs(1));
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) && !busy.is_empty() {
        std::thread::sleep(Duration::from_millis(2));
        for (n, (_, thread)) in busy.iter().enumerate() {
            let Some(calls) = ask(*thread) else { continue };
            *found[n].entry(calls.iter().take(7).map(|c| place(*c)).collect::<Vec<_>>().join(" < ")).or_default() += 1;
        }
    }
    for ((ticks, thread), places) in busy.iter().zip(found) {
        let name = std::fs::read_to_string(format!("/proc/self/task/{thread}/comm")).unwrap_or_default();
        text += &format!("{ticks} ticks, thread {thread} {}, {} samples\n", name.trim(), places.values().sum::<u32>());
        let mut places: Vec<_> = places.into_iter().collect();
        places.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        places.iter().take(10).for_each(|(place, n)| text += &format!("  {n} {place}\n"));
    }
    text
}

unsafe extern "C" fn sample(_: libc::c_int, _: *mut libc::siginfo_t, context: *mut libc::c_void) {
    #[cfg(target_arch = "aarch64")]
    let ip = (*(context as *const libc::ucontext_t)).uc_mcontext.pc as usize;
    #[cfg(target_arch = "x86_64")]
    let ip = (*(context as *const libc::ucontext_t)).uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
    let me = libc::syscall(libc::SYS_gettid) as u64;
    if ASKED.compare_exchange(me, 0, AcqRel, Relaxed).is_ok() {
        CALLS[0].store(ip, Relaxed);
        let mut n = 1;
        if crate::arm64::caller().is_some() {
            crate::arm64::each_call(|call| {
                CALLS[n].store(call, Relaxed);
                n += 1;
                n < CALLS.len()
            });
        }
        ANSWER.store(n, Release);
        return;
    }
    let at = ip;
    // Translated code has no address that means anything. The function that it
    // returns to does, and it is in the registers of the program at any time.
    let (kind, place) = if (HOST[0].load(Relaxed)..HOST[1].load(Relaxed)).contains(&at) {
        (0, at)
    } else if let Some(from) = crate::arm64::caller() {
        (1, from)
    } else {
        (2, at)
    };
    let key = (place as u64 & ADDRESS) | (kind + 1) << 60;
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

/// The samples of all places so far.
fn counts() -> HashMap<u64, u64> {
    (0..PLACES).map(|n| (KEYS[n].load(Relaxed), COUNTS[n].load(Relaxed))).filter(|p| p.1 != 0).collect()
}

fn named(key: u64) -> String {
    let (kind, at) = ((key >> 60) as usize - 1, (key & ADDRESS) as usize);
    let name = if kind == 0 { format!("{:#x}", at - HOST[0].load(Relaxed)) } else { crate::dyld::describe(at).unwrap_or_else(|| format!("{at:#x}")) };
    format!("{} {name}", KINDS[kind])
}

/// One line for each place, most time first: samples, kind, address and name.
fn write(path: &std::path::Path, since: Instant, counts: &HashMap<u64, u64>) {
    let mut all: Vec<(u64, u64)> = counts.iter().map(|(key, n)| (*n, *key)).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    let mut sum = [0u64; 3];
    all.iter().for_each(|&(n, key)| sum[(key >> 60) as usize - 1] += n);
    let mut text = format!("after {:.1} s: {} lost", since.elapsed().as_secs_f32(), LOST.load(Relaxed));
    KINDS.iter().zip(sum).for_each(|(kind, n)| text += &format!(", {kind} {n}"));
    text += &format!("\n{}\n", SOUND.describe());
    for (n, key) in all.into_iter().take(400) {
        text += &format!("{n} {}\n", named(key));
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
    let beside = move |path: &std::path::Path, end| {
        let mut other = path.as_os_str().to_owned();
        other.push(end);
        other
    };
    let _ = std::thread::Builder::new().spawn(move || {
        let mut steps = std::fs::File::create(beside(&path, ".steps"));
        let mut before = HashMap::new();
        loop {
            let text = step(since, &mut before);
            if let Ok(file) = &mut steps {
                let _ = file.write_all(text.as_bytes());
            }
            write(&path, since, &counts());
            let _ = std::fs::write(beside(&path, ".calls"), calls());
        }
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
