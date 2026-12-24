// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Runs the scripts of a page next to the user interface. A page that never
//! finishes a script stops only itself.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use anyos_std::ipc;
use anyos_std::process::Thread;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use libwebview::js::{ScriptRequest, ScriptResponse};
use libwebview::JsExecutionState;

use super::page_files;
use super::workspace::LINUX;

/// Address of a page that takes what a script sends to its extension.
const MAIL: &str = "/.anycode/";
const STACK: usize = 8 * 1024 * 1024;
/// A thread without work ends after this time.
const IDLE_MS: u32 = 5000;
/// A page cannot fill the memory of anyOS Studio with messages.
const LETTERS: usize = 4096;
const LARGEST_FILE: u32 = 64 * 1024 * 1024;

struct Lock<T> {
    held: AtomicBool,
    value: UnsafeCell<T>,
}

// The page state is never used by two threads: it is moved over.
unsafe impl<T> Sync for Lock<T> {}
unsafe impl<T> Send for Lock<T> {}

impl<T> Lock<T> {
    const fn new(value: T) -> Self {
        Self { held: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    fn with<R>(&self, run: impl FnOnce(&mut T) -> R) -> R {
        while self.held.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            anyos_std::process::yield_cpu();
        }
        let result = run(unsafe { &mut *self.value.get() });
        self.held.store(false, Ordering::Release);
        result
    }
}

pub enum Job {
    /// A script of the page, by its place in the document.
    Script(Option<usize>, String),
    /// Lets this much time pass.
    Time(u64),
}

enum Desk {
    Empty,
    Todo(Job, JsExecutionState),
    Doing,
    Done(JsExecutionState),
}

struct Shared {
    desk: Lock<Desk>,
    /// A thread takes work from the desk.
    alive: AtomicBool,
    channel: u32,
    waiting: AtomicU32,
    cancelled: Arc<AtomicBool>,
}

pub struct Worker {
    shared: Arc<Shared>,
}

/// What scripts sent: page, kind and text.
pub type Letter = (String, String, Vec<u8>);

static STARTING: Lock<Option<Arc<Shared>>> = Lock::new(None);
static THREADS: Lock<Vec<Thread>> = Lock::new(Vec::new());
static LETTERBOX: Lock<Vec<Letter>> = Lock::new(Vec::new());
static ROOTS: Lock<Vec<(String, Vec<String>)>> = Lock::new(Vec::new());
static NOTICE: AtomicBool = AtomicBool::new(false);

/// Names the folders that a page may read. None closes them all.
pub fn open_folders(page: &str, roots: Option<Vec<String>>) {
    ROOTS.with(|all| {
        all.retain(|(p, _)| p != page);
        if let Some(roots) = roots {
            all.push((String::from(page), roots));
        }
    });
}

/// Reads a file by its address, if its page may.
pub fn read(address: &str) -> Option<Vec<u8>> {
    let (page, path) = page_files::split(address)?;
    let path = ROOTS.with(|all| {
        let (_, roots) = all.iter().find(|(p, _)| p == page)?;
        page_files::allowed(path, roots)
    })?;
    let path = alloc::format!("{LINUX}{path}");
    let mut stat = [0u32; 7];
    if anyos_std::fs::stat(&path, &mut stat) != 0 || stat[1] > LARGEST_FILE {
        return None;
    }
    anyos_std::fs::read_to_vec(&path).ok()
}

pub fn letters() -> Vec<Letter> {
    LETTERBOX.with(core::mem::take)
}

/// Answers what scripts load and send. Nothing here reaches a network.
pub fn answer(request: &ScriptRequest) -> Option<ScriptResponse> {
    let (page, path) = page_files::split(&request.url)?;
    let reply = |status: u16, kind: &str, body: Vec<u8>| {
        Some(ScriptResponse {
            status,
            status_text: String::from(if status == 404 { "Not Found" } else { "OK" }),
            headers: alloc::vec![
                (String::from("content-type"), String::from(kind)),
                (String::from("access-control-allow-origin"), String::from("*")),
            ],
            body,
        })
    };
    if let Some(kind) = path.strip_prefix(MAIL) {
        if request.method == "POST" {
            LETTERBOX.with(|all| {
                if all.len() < LETTERS {
                    all.push((String::from(page), String::from(kind), request.body.clone()));
                }
            });
            notify();
        }
        return reply(204, "text/plain", Vec::new());
    }
    match read(&request.url) {
        Some(body) => reply(200, page_files::kind(path), body),
        None => reply(404, "text/plain", Vec::new()),
    }
}

extern "C" fn ready(_: u64) {
    NOTICE.store(false, Ordering::Release);
    super::webviews::turn();
}

fn notify() {
    if !NOTICE.swap(true, Ordering::AcqRel) {
        libanyui_client::marshal_dispatch(ready, 0);
    }
}

/// Gives back the memory of threads that have ended.
pub fn tidy() {
    THREADS.with(|all| all.retain_mut(|t| t.try_join().is_none()));
}

impl Worker {
    pub fn new(page: &str) -> Self {
        let name = alloc::format!("anycode.{}.{page}", anyos_std::process::getpid());
        Self {
            shared: Arc::new(Shared {
                desk: Lock::new(Desk::Empty),
                alive: AtomicBool::new(false),
                channel: ipc::evt_chan_create(&name),
                waiting: AtomicU32::new(0),
                cancelled: Arc::new(AtomicBool::new(false)),
            }),
        }
    }

    /// Only one job at a time. Gives the state back if no thread can start.
    pub fn run(&self, job: Job, state: JsExecutionState) -> Result<(), JsExecutionState> {
        let shared = &self.shared;
        let wake = shared.desk.with(|desk| {
            *desk = Desk::Todo(job, state);
            shared.waiting.swap(0, Ordering::AcqRel)
        });
        if wake != 0 {
            ipc::evt_chan_emit_to(shared.channel, wake, &[0; 5]);
        }
        if shared.alive.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        // The new thread takes over `STARTING` before another one may start.
        while STARTING.with(|s| s.is_some()) {
            anyos_std::process::sleep(1);
        }
        STARTING.with(|s| *s = Some(shared.clone()));
        match Thread::spawn_with_stack(work, STACK, "anycode-page") {
            Ok(thread) => {
                THREADS.with(|all| all.push(thread));
                Ok(())
            }
            Err(_) => {
                STARTING.with(|s| *s = None);
                shared.alive.store(false, Ordering::Release);
                match shared.desk.with(|desk| core::mem::replace(desk, Desk::Empty)) {
                    Desk::Todo(_, state) => Err(state),
                    _ => Ok(()),
                }
            }
        }
    }

    pub fn finished(&self) -> Option<JsExecutionState> {
        self.shared.desk.with(|desk| match core::mem::replace(desk, Desk::Empty) {
            Desk::Done(state) => Some(state),
            other => {
                *desk = other;
                None
            }
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // A running script ends at its next step. The thread drops the state.
        self.shared.cancelled.store(true, Ordering::Release);
        let wake = self.shared.waiting.swap(0, Ordering::AcqRel);
        if wake != 0 {
            ipc::evt_chan_emit_to(self.shared.channel, wake, &[0; 5]);
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        ipc::evt_chan_destroy(self.channel);
    }
}

fn work() {
    if let Some(shared) = STARTING.with(Option::take) {
        serve(&shared);
    }
    anyos_std::process::exit(0);
}

fn serve(shared: &Shared) {
    let sub = ipc::evt_chan_subscribe(shared.channel, 0);
    let mut last = anyos_std::sys::uptime_ms();
    while !shared.cancelled.load(Ordering::Acquire) {
        let idle = anyos_std::sys::uptime_ms().wrapping_sub(last);
        let todo = shared.desk.with(|desk| match core::mem::replace(desk, Desk::Doing) {
            Desk::Todo(job, state) => Some((job, state)),
            other => {
                *desk = other;
                // Below the lock, so that no job is left without a thread.
                if idle >= IDLE_MS {
                    shared.alive.store(false, Ordering::Release);
                } else {
                    shared.waiting.store(sub, Ordering::Release);
                }
                None
            }
        });
        let Some((job, mut state)) = todo else {
            if idle >= IDLE_MS {
                break;
            }
            if sub == 0 {
                anyos_std::process::sleep(5);
            } else {
                ipc::evt_chan_wait(shared.channel, sub, IDLE_MS - idle);
                ipc::evt_chan_poll(shared.channel, sub, &mut [0; 5]);
            }
            continue;
        };
        state.set_cancellation(Some(shared.cancelled.clone()));
        match job {
            Job::Script(place, text) => state.execute_script_at(place, text),
            Job::Time(passed) => {
                state.run_worker_tasks(passed, 32);
            }
        }
        state.set_cancellation(None);
        last = anyos_std::sys::uptime_ms();
        shared.desk.with(|desk| *desk = Desk::Done(state));
        notify();
    }
    if sub != 0 {
        ipc::evt_chan_unsubscribe(shared.channel, sub);
    }
}
