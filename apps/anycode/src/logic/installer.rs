//! Runs lxe in a worker thread to look up sizes and to install workloads.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::{ipc, process};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use super::workloads::{error_text, plan, progress, Failure, Needs, Size, Step, SETUP};

const LXE: &str = "/System/bin/lxe";
/// Exit status of lxe when the administrator did not approve.
const NOT_APPROVED: u32 = 77;

pub enum Outcome {
    Planned(Option<Size>),
    Installed,
    Failed(Failure, String),
}

struct Request {
    commands: Vec<String>,
    install: bool,
    /// Without the Linux environment there is no list of packages.
    unknown_size: bool,
}

// One job at a time. The worker only shares these values with the UI.
static REQUEST: AtomicPtr<Request> = AtomicPtr::new(core::ptr::null_mut());
static RESULT: AtomicPtr<Outcome> = AtomicPtr::new(core::ptr::null_mut());
/// Errors of lxe when a server cannot be reached.
const NETWORK: &[&str] = &["download failed", "failed to download", "Unable to resolve", "failed with status 0"];

/// Dropping a thread waits for its end, so it is kept until the next job.
/// Only the UI thread uses this.
static mut WORKER: Option<process::Thread> = None;
static INSTALLING: AtomicBool = AtomicBool::new(false);
/// The Linux environment is being installed, the tools follow.
static SETTING_UP: AtomicBool = AtomicBool::new(false);
static BLOCKED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static STEP: AtomicU32 = AtomicU32::new(0);
static PERCENT: AtomicU32 = AtomicU32::new(0);

fn take<T>(slot: &AtomicPtr<T>) -> Option<Box<T>> {
    let p = slot.swap(core::ptr::null_mut(), Ordering::AcqRel);
    (!p.is_null()).then(|| unsafe { Box::from_raw(p) })
}

pub fn busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

/// Changes to LXE need it for themselves, no language server may run.
pub fn installing() -> bool {
    INSTALLING.load(Ordering::Acquire)
}

/// Other Linux programs run and LXE waits until they are closed.
pub fn blocked() -> bool {
    BLOCKED.load(Ordering::Acquire)
}

pub fn setting_up() -> bool {
    SETTING_UP.load(Ordering::Acquire)
}

pub fn state() -> (Step, u32) {
    let step = match STEP.load(Ordering::Acquire) {
        0 => Step::Prepare,
        1 => Step::Download,
        2 => Step::Install,
        _ => Step::Build,
    };
    (step, PERCENT.load(Ordering::Acquire))
}

/// Unpacking must finish, or packages would be left in pieces.
pub fn can_cancel() -> bool {
    busy() && !matches!(state().0, Step::Install | Step::Build)
}

pub fn cancel() {
    CANCEL.store(true, Ordering::Release);
}

pub fn outcome() -> Option<Outcome> {
    take(&RESULT).map(|o| *o)
}

/// Starts to look up the size or to install. False while a job runs.
pub fn start(needs: &Needs, install: bool) -> bool {
    if BUSY.swap(true, Ordering::AcqRel) {
        return false;
    }
    drop(take(&RESULT));
    CANCEL.store(false, Ordering::Release);
    BLOCKED.store(false, Ordering::Release);
    SETTING_UP.store(false, Ordering::Release);
    INSTALLING.store(install, Ordering::Release);
    STEP.store(0, Ordering::Release);
    PERCENT.store(0, Ordering::Release);
    let commands = needs.commands(if install { "install" } else { "plan" });
    let request = Request { commands, install, unknown_size: needs.setup };
    REQUEST.store(Box::into_raw(Box::new(request)), Ordering::Release);
    let thread = process::Thread::spawn_with_stack(worker, 256 * 1024, "anycode-tools").ok();
    let ok = thread.is_some();
    unsafe { *core::ptr::addr_of_mut!(WORKER) = thread };
    if !ok {
        drop(take(&REQUEST));
        INSTALLING.store(false, Ordering::Release);
        BUSY.store(false, Ordering::Release);
    }
    ok
}

fn worker() {
    let outcome = take(&REQUEST).map(|request| work(&request));
    // Not busy first: whoever sees the outcome may start the next job.
    INSTALLING.store(false, Ordering::Release);
    BUSY.store(false, Ordering::Release);
    if let Some(outcome) = outcome {
        RESULT.store(Box::into_raw(Box::new(outcome)), Ordering::Release);
    }
}

/// False if no adapter has a connection. lxe would try for over a minute.
fn online() -> bool {
    anyos_std::net::adapters().iter().any(|a| a.link && a.enabled && a.ip != [0; 4])
}

fn work(request: &Request) -> Outcome {
    if request.install && !online() {
        return Outcome::Failed(Failure::Network, String::new());
    }
    if !request.install && request.unknown_size {
        return Outcome::Planned(None);
    }
    let mut size = Some(Size::default());
    let count = request.commands.len().max(1) as u32;
    for (index, command) in request.commands.iter().enumerate() {
        SETTING_UP.store(command == SETUP, Ordering::Release);
        let mut planned = None;
        let mut detail = String::new();
        let code = run(command, |line| {
            if line.starts_with("LXE is in use") {
                BLOCKED.store(true, Ordering::Release);
            } else if let Some((step, percent)) = progress(line) {
                BLOCKED.store(false, Ordering::Release);
                STEP.store(step as u32, Ordering::Release);
                let all = (index as u32 * 100 + percent) / count;
                PERCENT.fetch_max(all, Ordering::AcqRel);
            } else if let Some(size) = plan(line) {
                planned = Some(size);
            } else if let Some(error) = error_text(line) {
                // The first error names the cause, later ones only repeat it.
                if detail.is_empty() {
                    detail = String::from(error);
                }
            }
        });
        let failure = match code {
            _ if CANCEL.load(Ordering::Acquire) => Some(Failure::Cancelled),
            Some(0) => None,
            Some(NOT_APPROVED) => Some(Failure::NotApproved),
            _ if BLOCKED.load(Ordering::Acquire) => Some(Failure::InUse),
            _ if detail.contains("Not enough disk space") => Some(Failure::NoSpace),
            _ if detail.contains("case-sensitive") => Some(Failure::Names),
            _ if NETWORK.iter().any(|text| detail.contains(text)) => Some(Failure::Network),
            _ => Some(Failure::Failed),
        };
        if request.install {
            if let Some(failure) = failure {
                return Outcome::Failed(failure, detail);
            }
        } else {
            size = size.zip(planned).map(|(a, b)| Size {
                download: a.download + b.download,
                disk: a.disk + b.disk,
            });
        }
    }
    if request.install {
        Outcome::Installed
    } else {
        Outcome::Planned(size)
    }
}

/// Runs one command and reports its lines. None if it could not start.
fn run(command: &str, mut line: impl FnMut(&str)) -> Option<u32> {
    let pipe = ipc::pipe_create(&format!("anycode-tools-{}", process::getpid()));
    if matches!(pipe, 0 | u32::MAX) {
        return None;
    }
    let tid = process::spawn_piped(LXE, command, pipe);
    if matches!(tid, 0 | u32::MAX) {
        ipc::pipe_close(pipe);
        return None;
    }
    let mut pending: Vec<u8> = Vec::new();
    let mut data = [0u8; 2048];
    let mut killed = false;
    let status = loop {
        // Look at the state first, so that the last output is not lost.
        let status = process::try_waitpid(tid);
        loop {
            let n = ipc::pipe_read(pipe, &mut data);
            if matches!(n, 0 | u32::MAX) {
                break;
            }
            for &byte in &data[..n as usize] {
                if byte == b'\n' {
                    line(String::from_utf8_lossy(&pending).trim());
                    pending.clear();
                } else if pending.len() < 1024 {
                    pending.push(byte);
                }
            }
        }
        if status != process::STILL_RUNNING {
            break status;
        }
        if !killed && CANCEL.load(Ordering::Acquire) && can_cancel() {
            process::kill(tid);
            killed = true;
        }
        process::sleep(30);
    };
    ipc::pipe_close(pipe);
    Some(status)
}
