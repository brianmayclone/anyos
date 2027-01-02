use alloc::{boxed::Box, format, string::String};
use core::sync::atomic::{AtomicPtr, Ordering};

use anyos_std::{authorization::{Action, Approval, LinuxWork}, ipc, process, sys};

use crate::config::LxeConfig;

/// EX_NOPERM only for a declined or expired prompt in the Store progress protocol.
pub const APPROVAL_FAILED: u32 = 77;

const PIPE_NAME: &str = "lxed";
pub(crate) const NOT_RUNNING: &str = "lxed is not running";
const REQUEST_TIMEOUT_MS: u32 = 8_000;
const LEASE_TIMEOUT_MS: u32 = 120_000;
const RELEASE_TIMEOUT_MS: u32 = 30_000;

pub enum LeaseKind {
    Run,
    /// Changes packages while Linux programs run and start.
    Install,
    /// Has the environment for itself.
    Write,
}

pub struct RuntimeLease {
    kind: LeaseKind,
    _approval: Option<Approval>,
    _work: Option<LinuxWork>,
    active: bool,
}

pub struct RuntimeStatus {
    pub root: String,
    pub rootfs: String,
    pub active_runs: u32,
    pub active_processes: u32,
    pub writer: u32,
    pub syncs: u32,
}

impl RuntimeLease {
    pub fn release(self) {}
}

impl Drop for RuntimeLease {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let _ = match self.kind {
            LeaseKind::Run => request("END_RUN", 1_000),
            // lxed answers after it has looked at the files. Whoever waits for
            // this program asks for the state of the installation next.
            LeaseKind::Install | LeaseKind::Write => request("END_WRITE", RELEASE_TIMEOUT_MS),
        };
        self.active = false;
    }
}

pub fn acquire_run(config: &mut LxeConfig, label: &str) -> Result<RuntimeLease, String> {
    acquire(config, LeaseKind::Run, &format!("BEGIN_RUN {}", label), None)
}

/// Keep the desktop responsive while a package operation owns the rootfs.
/// Returning false cancels only this pending launch.
/// `waiting` gets whether lxed prepares the folder of root, see
/// `homes::administrator`.
pub fn acquire_gui(config: &mut LxeConfig, mut waiting: impl FnMut(bool) -> bool) -> Result<RuntimeLease, String> {
    acquire(config, LeaseKind::Run, "BEGIN_RUN gui", Some(&mut waiting))
}

/// The packages this run of `lxe` changes, named in the question.
static SUBJECT: AtomicPtr<String> = AtomicPtr::new(core::ptr::null_mut());

/// Called once, before the command begins.
pub(crate) fn set_subject(text: String) {
    SUBJECT.store(Box::into_raw(Box::new(text)), Ordering::Release);
}

fn subject() -> &'static str {
    // Never freed or changed after it has been stored.
    unsafe { SUBJECT.load(Ordering::Acquire).as_ref() }.map_or("", String::as_str)
}

/// Asks an administrator. The approval holds for this thread.
pub(crate) fn approve(action: Action) -> Result<Approval, String> {
    let subject = match action {
        Action::LinuxPackages | Action::LinuxSetup => subject(),
        _ => "",
    };
    action.request_for(subject).map_err(|error| {
        if crate::package::REPORT_PROGRESS.load(core::sync::atomic::Ordering::Relaxed) {
            anyos_std::eprintln!("[ERROR] {}", error);
            let denied = error == anyos_std::authorization::NOT_APPROVED;
            process::exit(if denied { APPROVAL_FAILED } else { 1 });
        }
        String::from(error)
    })
}

/// Only setting up, repairing and deleting the environment wait until no Linux
/// program runs. Package changes merely wait for each other.
pub fn acquire_write(config: &mut LxeConfig, label: &str) -> Result<RuntimeLease, String> {
    // Finder synchronization changes desktop shortcuts only. Actual runtime
    // maintenance is shared across accounts. Ask before taking the writer lock.
    let approval = if label == "apps" { None } else {
        let action = match label {
            "init" | "manager-install" => Action::LinuxRuntime,
            "repair" | "manager-repair" | "ldconfig" => Action::LinuxRepair,
            "manager-delete" => Action::LinuxRemoval,
            _ => Action::LinuxPackages,
        };
        // `--with-setup` asked for both at once. No other approval counts here.
        if matches!(action, Action::LinuxRuntime | Action::LinuxPackages) && Action::LinuxSetup.allowed() {
            None
        } else {
            Some(approve(action)?)
        }
    };
    let (kind, verb) = match label {
        "init" | "repair" | "manager-install" | "manager-repair" | "manager-delete" => {
            (LeaseKind::Write, "BEGIN_WRITE")
        }
        _ => (LeaseKind::Install, "BEGIN_INSTALL"),
    };
    let mut lease = acquire(config, kind, &format!("{} {}", verb, label), None)?;
    lease._approval = approval;
    if label != "apps" {
        lease._work = LinuxWork::begin();
    }
    Ok(lease)
}

/// The lease of an installation for an account that needs no question. None if
/// somebody else has it.
pub(crate) fn try_install(config: &mut LxeConfig) -> Option<RuntimeLease> {
    if !Action::LinuxPackages.allowed() {
        return None;
    }
    let response = request("BEGIN_INSTALL finish", REQUEST_TIMEOUT_MS).ok()?;
    if !response.starts_with("OK") {
        return None;
    }
    apply_config_fields(config, &response);
    Some(RuntimeLease { kind: LeaseKind::Install, active: true, _approval: None, _work: LinuxWork::begin() })
}

pub fn status() -> Result<RuntimeStatus, String> {
    let response = request("STATUS", REQUEST_TIMEOUT_MS)?;
    parse_status_response(&response).ok_or_else(|| String::from("lxed returned malformed status"))
}

pub fn track_process(tid: u32) -> Result<(), String> {
    let response = request(&format!("TRACK_PROCESS {}", tid), REQUEST_TIMEOUT_MS)?;
    if response.starts_with("OK") {
        Ok(())
    } else {
        Err(response)
    }
}

pub fn untrack_process(tid: u32) {
    let _ = request(&format!("UNTRACK_PROCESS {}", tid), 2_000);
}

pub fn sync_rootfs() {
    let _ = request("SYNC", REQUEST_TIMEOUT_MS);
}

fn acquire(
    config: &mut LxeConfig,
    kind: LeaseKind,
    command: &str,
    mut waiting: Option<&mut dyn FnMut(bool) -> bool>,
) -> Result<RuntimeLease, String> {
    // lxed answers late while it prepares the root on a slow disk after a
    // system start. Its first answer may take as long as a lease.
    let mut retry_ms = 100;
    let deadline = sys::uptime_ms().wrapping_add(LEASE_TIMEOUT_MS);
    let mut preparing = false;
    loop {
        let response = match waiting.as_mut() {
            Some(pump) => request_while(command, LEASE_TIMEOUT_MS, &mut || pump(preparing)),
            None => request(command, LEASE_TIMEOUT_MS),
        };
        match response {
            Ok(response) => {
                if response.starts_with("OK") {
                    apply_config_fields(config, &response);
                    return Ok(RuntimeLease { kind, active: true, _approval: None, _work: None });
                }
                if !response.starts_with("BUSY") {
                    return Err(response);
                }
                preparing = response.contains("preparing");
                if retry_ms == 100 {
                    if preparing {
                        anyos_std::eprintln!("LXE prepares your Linux folder once. This can take a few minutes.");
                    } else if response == "BUSY\tandroid" {
                        anyos_std::eprintln!("Android is being unpacked. Waiting for it to finish.");
                    } else if response.contains("writer=") {
                        anyos_std::eprintln!("LXE is updating the Linux environment. Waiting for it to finish.");
                    } else {
                        anyos_std::eprintln!("LXE is in use. Close Linux apps to continue.");
                    }
                }
            }
            Err(err) => return Err(err),
        }
        if let Some(pump) = waiting.as_mut() {
            // Interactive launches can outlast the CLI timeout on large installs.
            let retry = sys::uptime_ms().wrapping_add(retry_ms);
            loop {
                if !pump(preparing) {
                    return Err(String::from("launch cancelled"));
                }
                if deadline_reached(sys::uptime_ms(), retry) {
                    break;
                }
                process::sleep(30);
            }
        } else {
            // Another installation may take long. lxed notices if it dies.
            if !preparing && !matches!(kind, LeaseKind::Install) && deadline_reached(sys::uptime_ms(), deadline) {
                return Err(String::from("timeout waiting for lxed runtime lease"));
            }
            process::sleep(retry_ms);
        }
        retry_ms = (retry_ms * 2).min(500);
    }
}

fn request(command: &str, timeout_ms: u32) -> Result<String, String> {
    request_while(command, timeout_ms, &mut || true)
}

fn request_while(
    command: &str,
    timeout_ms: u32,
    pump: &mut dyn FnMut() -> bool,
) -> Result<String, String> {
    ensure_daemon()?;

    let tid = process::getpid();
    let reply_name = format!("lxed-{}", tid);
    let old_reply = ipc::pipe_open(&reply_name);
    if old_reply != 0 && old_reply != u32::MAX {
        let _ = ipc::pipe_close(old_reply);
    }
    let reply_pipe = ipc::pipe_create(&reply_name);
    if reply_pipe == 0 || reply_pipe == u32::MAX {
        return Err(String::from("failed to create lxed reply pipe"));
    }

    let result = request_with_reply_pipe(tid, command, reply_pipe, timeout_ms, pump);
    let _ = ipc::pipe_close(reply_pipe);
    result
}

fn request_with_reply_pipe(
    tid: u32,
    command: &str,
    reply_pipe: u32,
    timeout_ms: u32,
    pump: &mut dyn FnMut() -> bool,
) -> Result<String, String> {
    let daemon_pipe = ipc::pipe_open(PIPE_NAME);
    if daemon_pipe == 0 || daemon_pipe == u32::MAX {
        return Err(String::from("lxed pipe is not available"));
    }

    let line = format!("{}\t{}\n", tid, command);
    if ipc::pipe_write(daemon_pipe, line.as_bytes()) == u32::MAX {
        return Err(String::from("failed to write lxed request"));
    }

    let notice = sys::uptime_ms().wrapping_add(1_000);
    let deadline = sys::uptime_ms().wrapping_add(timeout_ms);
    let mut buf = [0u8; 512];
    loop {
        let n = ipc::pipe_read(reply_pipe, &mut buf);
        if n != 0 && n != u32::MAX {
            return core::str::from_utf8(&buf[..n as usize])
                .map(|s| String::from(s.trim()))
                .map_err(|_| String::from("lxed returned non-utf8 response"));
        }
        if deadline_reached(sys::uptime_ms(), deadline) {
            return Err(String::from("timeout waiting for lxed response"));
        }
        // Callers show a notice. Leave it out for an answer within a second.
        if deadline_reached(sys::uptime_ms(), notice) && !pump() {
            return Err(String::from("launch cancelled"));
        }
        process::sleep(20);
    }
}

fn ensure_daemon() -> Result<(), String> {
    if pipe_available() {
        return Ok(());
    }

    let tid = process::spawn("/System/bin/svc", "/System/bin/svc start lxed");
    if tid != 0 && tid != u32::MAX {
        let _ = process::waitpid(tid);
    }

    let deadline = sys::uptime_ms().wrapping_add(5_000);
    while !deadline_reached(sys::uptime_ms(), deadline) {
        if pipe_available() {
            return Ok(());
        }
        process::sleep(50);
    }
    Err(String::from(NOT_RUNNING))
}

fn pipe_available() -> bool {
    let pipe_id = ipc::pipe_open(PIPE_NAME);
    pipe_id != 0 && pipe_id != u32::MAX
}

fn apply_config_fields(config: &mut LxeConfig, response: &str) {
    for field in response.split('\t') {
        if let Some(value) = field.strip_prefix("root=") {
            if !value.is_empty() {
                config.root = String::from(value);
            }
        } else if let Some(value) = field.strip_prefix("rootfs=") {
            if !value.is_empty() {
                config.rootfs = String::from(value);
            }
        }
    }
}

fn parse_status_response(response: &str) -> Option<RuntimeStatus> {
    if !response.starts_with("OK") {
        return None;
    }
    let mut status = RuntimeStatus {
        root: String::new(),
        rootfs: String::new(),
        active_runs: 0,
        active_processes: 0,
        writer: 0,
        syncs: 0,
    };
    for field in response.split('\t') {
        if let Some(value) = field.strip_prefix("root=") {
            status.root = String::from(value);
        } else if let Some(value) = field.strip_prefix("rootfs=") {
            status.rootfs = String::from(value);
        } else if let Some(value) = field.strip_prefix("active_runs=") {
            status.active_runs = parse_u32(value).unwrap_or(0);
        } else if let Some(value) = field.strip_prefix("active_processes=") {
            status.active_processes = parse_u32(value).unwrap_or(0);
        } else if let Some(value) = field.strip_prefix("writer=") {
            status.writer = parse_u32(value).unwrap_or(0);
        } else if let Some(value) = field.strip_prefix("syncs=") {
            status.syncs = parse_u32(value).unwrap_or(0);
        }
    }
    Some(status)
}

fn parse_u32(raw: &str) -> Option<u32> {
    let mut value = 0u32;
    for b in raw.bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(value)
}

fn deadline_reached(now: u32, deadline: u32) -> bool {
    now.wrapping_sub(deadline) < 0x8000_0000
}
