//! WXE own-process services. The registry stores configuration. This table
//! holds live PE process identities and the request/reply state only. It
//! cannot invoke a native service or adopt an unrelated PID.
use super::{current_process_pd, service_request, read_user_u64, read_user_utf16_z, spawn_child, write_user_u32};
use crate::sync::spinlock::Spinlock;
use crate::syscall::handlers::{
    helpers::{copy_to_user_bytes, copy_user_bytes},
    sys_sleep, sys_uptime_ms,
};
use crate::task::{scheduler, users::windows_setup};
use alloc::{string::String, vec::Vec};

// Shared with libwxecore/services.c. Op 1 is the DACL checker.
const START: u32 = 2;
const QUERY: u32 = 3;
const CONTROL: u32 = 4;
const CONNECT: u32 = 5;
const READY: u32 = 6;
const STATUS: u32 = 7;
const POLL: u32 = 8;
const REPLY: u32 = 9;
const FAILED: u32 = 10;
const REQUEST: u32 = 11;
const DENIED: u32 = 5;
const INVALID: u32 = 87;
const PENDING: u32 = 997;
const TIMEOUT: u32 = 1053;
const ALREADY_RUNNING: u32 = 1056;
const LOGON_FAILED: u32 = 1069;
const NOT_ACTIVE: u32 = 1062;
const NO_CONTROLLER: u32 = 1063;
const ABORTED: u32 = 1067;
const MAX_ARGS: usize = 8192;
const MAX_FAILURES: usize = 32;
const STOPPED: u32 = 1;
const START_PENDING: u32 = 2;
const STOP_PENDING: u32 = 3;
const RUNNING: u32 = 4;

#[derive(Clone, Copy, PartialEq)]
enum Request {
    Idle,
    Queued(u32),
    InHandler,
    Abandoned,
    Replied(u32),
}

struct Service {
    name: String,
    args: Vec<u8>,
    starter: u64,
    pid: u32,
    process: u64,
    ready: bool,
    status: [u32; 7],
    control: Request,
    controller: u64,
}

impl Service {
    fn finished(&self) -> bool {
        self.starter == 0 && self.controller == 0 && self.process == 0
    }

    // A timed-out caller must never receive a late response to a
    // different control. Drain an in-progress callback before reusing it.
    fn release_controller(&mut self) {
        self.controller = 0;
        self.control = if self.control == Request::InHandler {
            Request::Abandoned
        } else {
            Request::Idle
        };
    }

    fn snapshot(&self) -> [u32; 9] {
        let mut result = [0; 9];
        result[..7].copy_from_slice(&self.status);
        if self.status[1] != STOPPED {
            result[7] = self.pid;
        }
        result
    }
}
static SERVICES: Spinlock<Vec<Service>> = Spinlock::new(Vec::new());

/// A service that ran and ended by itself with an error.
struct Failure {
    name: String,
    /// Its process ended without the status SERVICE_STOPPED.
    crashed: bool,
    code: u32,
}
/// What services.exe has not fetched yet. Without it nobody restarts anything,
/// and only the latest failures stay.
static FAILURES: Spinlock<Vec<Failure>> = Spinlock::new(Vec::new());

pub(super) fn cleanup(pd: u64) {
    let mut failed = None;
    let mut list = SERVICES.lock();
    for s in list.iter_mut() {
        if s.starter == pd {
            s.starter = 0;
        }
        if s.controller == pd {
            s.release_controller();
        }
        if s.process == pd {
            s.process = 0;
            let crashed = s.status[1] != STOPPED;
            let code = if crashed { ABORTED } else { s.status[3] };
            if s.ready && code != 0 {
                failed = Some(Failure { name: s.name.clone(), crashed, code });
            }
            if crashed {
                s.status = [16, STOPPED, 0, ABORTED, 0, 0, 0];
            }
            if matches!(s.control, Request::Queued(_) | Request::InHandler) {
                s.control = Request::Replied(ABORTED);
            }
        }
    }
    list.retain(|s| !s.finished());
    drop(list);
    if let Some(failure) = failed {
        let mut list = FAILURES.lock();
        if list.len() >= MAX_FAILURES {
            list.remove(0);
        }
        list.push(failure);
    }
}

/// Gives the next failure to services.exe: crashed, error, name.
fn failure(output: u64) -> Result<(), u32> {
    let next = {
        let mut list = FAILURES.lock();
        if list.is_empty() {
            return Err(PENDING);
        }
        list.remove(0)
    };
    let mut bytes = Vec::with_capacity(8 + 257 * 2);
    bytes.extend(u32::from(next.crashed).to_le_bytes());
    bytes.extend(next.code.to_le_bytes());
    bytes.extend(next.name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    let written = copy_to_user_bytes(output, &bytes, 8 + 257 * 2);
    if written { Ok(()) } else { Err(INVALID) }
}

fn name_at(ptr: u64) -> Result<String, u32> {
    let name = read_user_utf16_z(ptr, 257).ok_or(INVALID)?;
    if name.is_empty() || name.contains(['/', '\\']) {
        return Err(INVALID);
    }
    Ok(name.to_uppercase())
}

/// Programs may report the types of an own and a shared process together, with
/// the flags for the desktop and for a user.
pub(super) fn service_type(kind: u32) -> bool {
    kind & 0x30 != 0 && kind & !0x1f0 == 0
}

fn send_status(addr: u64, status: [u32; 9], count: usize) -> Result<(), u32> {
    let mut bytes = [0; 36];
    for (dst, field) in bytes.chunks_exact_mut(4).zip(status) {
        dst.copy_from_slice(&field.to_le_bytes());
    }
    if !copy_to_user_bytes(addr, &bytes[..count * 4], bytes.len()) {
        return Err(INVALID);
    }
    Ok(())
}

/// The arguments for ServiceMain. The first one is the name of the service.
fn arguments(name: &str, packet: u64, bytes: u64) -> Result<Vec<u8>, u32> {
    let data = packet.checked_add(16).ok_or(INVALID)?;
    if !(6..=MAX_ARGS as u64).contains(&bytes) || bytes % 2 != 0 {
        return Err(INVALID);
    }
    let args = copy_user_bytes(data, bytes as usize, MAX_ARGS).ok_or(INVALID)?;
    let count = u32::from_le_bytes(args[..4].try_into().unwrap());
    if !(1..=33).contains(&count)
        || args[args.len() - 2..] != [0; 2]
        || args[4..].chunks_exact(2).filter(|s| *s == [0; 2]).count() != count as usize
    {
        return Err(INVALID);
    }
    let supplied = args[4..]
        .chunks_exact(2)
        .map(|w| u16::from_le_bytes([w[0], w[1]]))
        .take_while(|v| *v != 0);
    if core::char::decode_utf16(supplied)
        .collect::<Result<String, _>>()
        .map_err(|_| INVALID)?
        .to_uppercase()
        != name
    {
        return Err(INVALID);
    }
    Ok(args)
}

fn start(pd: u64, key: u64, packet: u64, bytes: u64) -> Result<(), u32> {
    let account = windows_setup::for_service().ok_or(LOGON_FAILED)?;
    let name = name_at(key)?;
    let image = read_user_u64(packet).ok_or(INVALID)?;
    let tail = packet
        .checked_add(8)
        .and_then(read_user_u64)
        .ok_or(INVALID)?;
    let args = arguments(&name, packet, bytes)?;
    // Only the existing PE loader may start the process. Do not retain
    // arguments from the parent's address space across the syscall.
    run(pd, name, args, || spawn_child(image, tail, 1, 0, Some(account)) as u32)
}

/// An ordinary account names a service and gives its arguments. Everything
/// else comes from the registry of the machine, see `service_request`.
fn request(pd: u64, key: u64, packet: u64, bytes: u64) -> Result<(), u32> {
    if !super::elevate::may_ask() || !crate::syscall::syscall_capability_allowed(crate::syscall::SYS_SPAWN)
        || super::restrict::spawn_forbidden()
    {
        return Err(DENIED);
    }
    let name = name_at(key)?;
    wait_for_end(&name);
    let found = service_request::find(&name)?;
    let args = arguments(&name, packet, bytes)?;
    if SERVICES.lock().iter().any(|s| s.name == name) {
        return Err(ALREADY_RUNNING);
    }
    if !found.needs.iter().all(|other| SERVICES.lock().iter().any(|s| s.name == *other && s.status[1] == RUNNING)) {
        return Err(1068); // ERROR_SERVICE_DEPENDENCY_FAIL
    }
    run(pd, name, args, || found.launch())
}

/// A service reports its end shortly before its process is gone. Who starts it
/// again in between waits for that, a process that hangs then counts as running.
fn wait_for_end(name: &str) {
    let begin = sys_uptime_ms();
    while SERVICES.lock().iter().any(|s| s.name == name && s.status[1] == STOPPED)
        && sys_uptime_ms().wrapping_sub(begin) < 5_000
    {
        sys_sleep(5);
    }
}

/// Starts the process and waits until the service is there.
fn run(pd: u64, name: String, args: Vec<u8>, spawn: impl FnOnce() -> u32) -> Result<(), u32> {
    wait_for_end(&name);
    {
        let mut list = SERVICES.lock();
        if list.iter().any(|s| s.name == name) {
            return Err(ALREADY_RUNNING);
        }
        if list.len() >= 64 {
            return Err(8);
        }
        list.push(Service {
            name: name.clone(),
            args,
            starter: pd,
            pid: 0,
            process: 0,
            ready: false,
            status: [16, START_PENDING, 0, 0, 0, 0, 30_000],
            control: Request::Idle,
            controller: 0,
        });
    }

    let pid = spawn();
    {
        let mut list = SERVICES.lock();
        let entry = list
            .iter_mut()
            .find(|s| s.name == name && s.starter == pd)
            .ok_or(ABORTED)?;
        entry.pid = pid;
        if pid == 0 {
            list.retain(|s| s.name != name);
            return Err(2);
        }
    }
    let begin = sys_uptime_ms();
    loop {
        // Detach only a loader-created, owned PE after it actually
        // connected and started its ServiceMain thread.
        let ready = SERVICES.lock().iter().any(|s| s.pid == pid && s.ready);
        let running = scheduler::poll_windows_child(pid, ready) == Some(None);
        let timeout = sys_uptime_ms().wrapping_sub(begin) >= 30_000;
        if ready || !running || timeout {
            let mut list = SERVICES.lock();
            let entry = list.iter_mut().find(|s| s.pid == pid).ok_or(ABORTED)?;
            entry.starter = 0;
            let accepted = ready || (!running && entry.ready);
            if !accepted {
                entry.process = 0;
            }
            list.retain(|s| !s.finished());
            drop(list);
            if accepted {
                return Ok(());
            }
            if running && timeout {
                scheduler::kill_thread(pid);
                return Err(TIMEOUT);
            }
            return Err(ABORTED);
        }
        sys_sleep(5);
    }
}

fn connect(pd: u64, output: u64) -> Result<(), u32> {
    let pid = scheduler::current_tid();
    let args = {
        let mut list = SERVICES.lock();
        let Some(s) = list.iter_mut().find(|s| s.pid == pid && pid != 0) else {
            // A new child can run before the launch syscall publishes its PID.
            return Err(if list.iter().any(|s| s.pid == 0) {
                PENDING
            } else {
                NO_CONTROLLER
            });
        };
        if s.process != 0 || s.ready {
            return Err(ALREADY_RUNNING);
        }
        s.process = pd;
        core::mem::take(&mut s.args)
    };
    if !copy_to_user_bytes(output, &args, MAX_ARGS) {
        return Err(INVALID);
    }
    Ok(())
}

fn control(pd: u64, key: u64, code: u32, output: u64) -> Result<(), u32> {
    let name = name_at(key)?;
    {
        let mut list = SERVICES.lock();
        let s = list.iter_mut().find(|s| s.name == name).ok_or(NOT_ACTIVE)?;
        match s.status[1] {
            STOPPED => return Err(NOT_ACTIVE),
            START_PENDING | STOP_PENDING => return Err(1061),
            _ => {}
        }
        match code {
            1 if s.status[2] & 1 != 0 => (),
            CONTROL => (),
            _ => return Err(1052),
        }
        if s.control != Request::Idle || s.process == pd {
            return Err(1061);
        }
        s.control = Request::Queued(code);
        s.controller = pd;
    }
    let begin = sys_uptime_ms();
    loop {
        let timeout = sys_uptime_ms().wrapping_sub(begin) >= 30_000;
        {
            let mut list = SERVICES.lock();
            let s = list
                .iter_mut()
                .find(|s| s.name == name && s.controller == pd)
                .ok_or(ABORTED)?;
            let response = match s.control {
                Request::Replied(code) => Some(code),
                _ if timeout => Some(TIMEOUT),
                _ => None,
            };
            if let Some(result) = response {
                let status = s.snapshot();
                s.release_controller();
                list.retain(|s| !s.finished());
                drop(list);
                if result != 0 {
                    return Err(result);
                }
                return send_status(output, status, 7);
            }
        }
        sys_sleep(5);
    }
}

pub(super) fn dispatch(op: u32, a: u64, b: u64, c: u64) -> Result<(), u32> {
    let pd = current_process_pd().ok_or(DENIED)?;
    if op == QUERY {
        let name = name_at(a)?;
        let result = SERVICES
            .lock()
            .iter()
            .find(|s| s.name == name)
            .map(Service::snapshot);
        let Some(status) = result else {
            return Err(NOT_ACTIVE);
        };
        // Every account may ask whether a service of the machine runs.
        return send_status(b, status, 9);
    }
    if op == REQUEST {
        return request(pd, a, b, c);
    }
    // Existing WXE machine-hive permissions are an upper bound, even for
    // direct raw calls. A service starts as the account of approved
    // installations, whoever of the two managers starts it.
    if !windows_setup::manages() {
        return Err(DENIED);
    }
    match op {
        START => return start(pd, a, b, c),
        CONTROL => return control(pd, a, b as u32, c),
        CONNECT => return connect(pd, a),
        FAILED => return failure(a),
        _ => {}
    }
    let tid = scheduler::current_tid();
    if op == STATUS {
        let data = copy_user_bytes(a, 28, 28).ok_or(INVALID)?;
        let mut status = [0u32; 7];
        for (field, bytes) in status.iter_mut().zip(data.chunks_exact(4)) {
            *field = u32::from_le_bytes(bytes.try_into().unwrap());
        }
        if !service_type(status[0]) || !(1..=7).contains(&status[1]) {
            return Err(13);
        }
        let mut list = SERVICES.lock();
        let s = list
            .iter_mut()
            .find(|s| s.process == pd)
            .ok_or(NO_CONTROLLER)?;
        if s.status[1] == STOPPED {
            return Err(NOT_ACTIVE);
        }
        status[0] = s.status[0]; // the registered type stays
        s.status = status;
        return Ok(());
    }

    let mut list = SERVICES.lock();
    let s = list
        .iter_mut()
        .find(|s| s.process == pd && s.pid == tid)
        .ok_or(NO_CONTROLLER)?;
    match op {
        READY => s.ready = true,
        POLL => {
            if let Request::Queued(code) = s.control {
                s.control = Request::InHandler;
                drop(list);
                if !write_user_u32(a, code) {
                    return Err(INVALID);
                }
            } else if s.status[1] == STOPPED {
                return Err(NOT_ACTIVE);
            } else {
                return Err(PENDING);
            }
        }
        REPLY if s.control == Request::InHandler => s.control = Request::Replied(a as u32),
        REPLY if s.control == Request::Abandoned => s.control = Request::Idle,
        _ => return Err(INVALID),
    }
    Ok(())
}
