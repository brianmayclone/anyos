// SPDX-License-Identifier: MIT
//! The debugging interface of Win32 for PE32+ programs: a thread attaches to
//! other processes, waits for their events and lets them go on.
//!
//! Every event stops the whole process until the debugger continues it. The
//! thread that reports waits inside its system call, all others are suspended
//! and therefore hold no lock of the kernel. A program reports its exceptions
//! itself, before it looks for a handler. Its registers at that moment lie in
//! a CONTEXT in its own memory, which the debugger reads and edits in place.
//!
//! Lock order: `STATE`, then the process table or the scheduler.

use super::{
    current_process_pd, handles, last_error_address, remote, write_user_u32, PAGE_SIZE, WXE_PROCESSES,
};
use crate::memory::address::PhysAddr;
use crate::sync::spinlock::Spinlock;
use crate::syscall::handlers::{helpers, sys_sleep, sys_uptime_ms};
use crate::task::{abi::AbiPersonality, debug::Regs, scheduler};
use crate::task::scheduler::frost::{suspend, Scope};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

pub(super) const SERVICE: u32 = 0x0325;

// Event codes of DEBUG_EVENT
const EXCEPTION: u32 = 1;
const CREATE_THREAD: u32 = 2;
const CREATE_PROCESS: u32 = 3;
const EXIT_THREAD: u32 = 4;
const EXIT_PROCESS: u32 = 5;
const LOAD_DLL: u32 = 6;
const UNLOAD_DLL: u32 = 7;
const OUTPUT_STRING: u32 = 8;

const CONTINUE: u32 = 0x0001_0002;
const NOT_HANDLED: u32 = 0x8001_0001;
const BREAKPOINT: u32 = 0x8000_0003;

/// Rights that Windows asks for: suspend, write, read and operate on memory
const DEBUG_RIGHTS: u32 = 0x0800 | 0x20 | 0x10 | 0x08;
const LIMITED_QUERY: u32 = 0x1000;

/// EXCEPTION_RECORD of a 64-bit program
const RECORD_BYTES: usize = 152;
/// Four numbers of 32 bits and the data
const EVENT_BYTES: usize = 16 + RECORD_BYTES;
const BEING_DEBUGGED: u64 = 2;

struct Event {
    code: u32,
    tid: u32,
    first_chance: bool,
    data: [u8; RECORD_BYTES],
    /// CONTEXT in the memory of the reporting thread, 0 for its real registers
    context: u64,
    /// The process stands still for this event.
    holds: bool,
    /// Where the reporting thread waits for the decision
    verdict: Option<Arc<AtomicU32>>,
}

struct Target {
    /// Thread that attached
    owner: u32,
    pid: u32,
    /// 0 after the end of the process
    pd: u64,
    /// The first event was handed out and is not continued yet.
    delivered: bool,
    events: VecDeque<Event>,
}

struct Owner {
    tid: u32,
    pd: u64,
    kill_on_exit: bool,
}

struct State {
    owners: Vec<Owner>,
    targets: Vec<Target>,
}

static STATE: Spinlock<State> = Spinlock::new(State { owners: Vec::new(), targets: Vec::new() });
/// Without a debugger the hooks cost one load.
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

pub(super) fn active() -> bool {
    ACTIVE.load(Ordering::Acquire) != 0
}

fn numbers(values: &[u64]) -> [u8; RECORD_BYTES] {
    let mut data = [0; RECORD_BYTES];
    for (slot, value) in data.chunks_exact_mut(8).zip(values) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    data
}

impl Event {
    fn new(code: u32, tid: u32, values: &[u64]) -> Self {
        Self { code, tid, first_chance: true, data: numbers(values), context: 0, holds: false, verdict: None }
    }

    /// A breakpoint that no instruction of the program has caused. Windows
    /// starts a thread for it. Here the first thread reports it where it is.
    fn break_in(tid: u32, address: u64) -> Self {
        // Code and flags, no nested record, address, no parameters
        Self::new(EXCEPTION, tid, &[u64::from(BREAKPOINT), 0, address, 0])
    }

    fn decide(&self, verdict: u32) {
        if let Some(waiting) = &self.verdict {
            waiting.store(verdict, Ordering::Release);
        }
    }
}

impl State {
    fn live(&mut self, pd: u64) -> Option<&mut Target> {
        self.targets.iter_mut().find(|t| t.pd == pd && pd != 0)
    }

    fn remove(&mut self, index: usize) -> Target {
        ACTIVE.fetch_sub(1, Ordering::AcqRel);
        self.targets.swap_remove(index)
    }
}

fn process(pd: u64) -> Scope {
    Scope::Process(PhysAddr::new(pd))
}

/// Suspend counts that events have added to every thread of a process.
pub(super) fn holds(pd: u64) -> u32 {
    if !active() {
        return 0;
    }
    STATE.lock().live(pd).map_or(0, |t| t.events.iter().filter(|e| e.holds).count() as u32)
}

/// Hand an event of the current process to its debugger and wait. True if the
/// debugger has dealt with it.
fn report(mut event: Event) -> bool {
    let Some(pd) = current_process_pd() else { return false };
    let verdict = Arc::new(AtomicU32::new(0));
    event.verdict = Some(verdict.clone());
    event.holds = true;
    {
        let mut state = STATE.lock();
        let Some(target) = state.live(pd) else { return false };
        target.events.push_back(event);
        // Before the debugger can see the event
        suspend(process(pd), true);
    }
    loop {
        match verdict.load(Ordering::Acquire) {
            0 if scheduler::user_retirement_requested() => return false,
            0 => { sys_sleep(1); }
            decision => return decision == CONTINUE,
        }
    }
}

fn notify(code: u32, tid: u32, values: &[u64]) {
    if active() {
        report(Event::new(code, tid, values));
    }
}

/// Before the first instruction of a new thread of the current process.
pub(super) fn thread_started(tid: u32, teb: u64, start: u64) {
    notify(CREATE_THREAD, tid, &[teb, start]);
}

pub(super) fn library_loaded(base: u64) {
    notify(LOAD_DLL, scheduler::current_tid(), &[base]);
}

pub(super) fn library_unloaded(base: u64) {
    notify(UNLOAD_DLL, scheduler::current_tid(), &[base]);
}

/// The end of the current thread. Its own debuggees lose their debugger.
pub(super) fn thread_ends(code: u32) {
    if active() {
        let tid = scheduler::current_tid();
        release(|owner| owner.tid == tid);
        notify(EXIT_THREAD, tid, &[u64::from(code)]);
    }
}

/// Text of OutputDebugString
pub(super) fn output(text: u64, units: usize, wide: bool) {
    notify(OUTPUT_STRING, scheduler::current_tid(), &[text, units as u64 + 1, u64::from(wide)]);
}

/// A process is gone, as a debuggee or as a debugger.
pub(super) fn process_ended(pd: u64) {
    if !active() {
        return;
    }
    let code = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)
        .and_then(|p| handles::exit_code_of(&p.handles.status));
    {
        let mut state = STATE.lock();
        if let Some(target) = state.live(pd) {
            let code = code.or_else(|| scheduler::windows_exit_request(target.pid)).unwrap_or(1);
            target.pd = 0;
            // What nobody has seen yet says nothing about a process that ended.
            target.events.truncate(usize::from(target.delivered));
            for event in &mut target.events {
                event.holds = false;
            }
            let event = Event::new(EXIT_PROCESS, target.pid, &[u64::from(code)]);
            target.events.push_back(event);
        }
    }
}

/// Whether this process debugs others.
pub(super) fn owns(pd: u64) -> bool {
    active() && STATE.lock().owners.iter().any(|owner| owner.pd == pd)
}

/// Ends the debuggees as well, so the caller may have to wait.
pub(super) fn owner_ended(pd: u64) {
    if active() {
        release(|owner| owner.pd == pd);
    }
}

/// Debuggers end. Windows ends their debuggees too, unless told otherwise.
fn release(gone: impl Fn(&Owner) -> bool) {
    loop {
        let (target, kill) = {
            let mut state = STATE.lock();
            let Some(owner) = state.owners.iter().position(&gone) else { return };
            let (tid, kill) = (state.owners[owner].tid, state.owners[owner].kill_on_exit);
            let Some(index) = state.targets.iter().position(|t| t.owner == tid) else {
                state.owners.swap_remove(owner);
                continue;
            };
            (state.remove(index), kill)
        };
        if kill && target.pd != 0 {
            scheduler::terminate_windows_process(target.pid, target.pd, 0xc000_013a);
        }
        let_go(target);
    }
}

/// Everything that waits for this debugger goes on without one.
fn let_go(target: Target) {
    if target.pd != 0 {
        mark(target.pd, false);
    }
    for event in &target.events {
        // Its own breakpoint must not end the program.
        let own = event.code == EXCEPTION && event.context == 0;
        event.decide(if own { CONTINUE } else { NOT_HANDLED });
        if event.holds && target.pd != 0 {
            suspend(process(target.pd), false);
        }
    }
}

/// `BeingDebugged` in the process environment block
fn mark(pd: u64, debugged: bool) {
    let peb = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd).map(|p| p.peb_base);
    if let Some(peb) = peb {
        let _ = remote::store(pd, peb + BEING_DEBUGGED, &[u8::from(debugged)]);
    }
}

/// `target` is a handle to the process.
fn attach(handle: u64) -> Result<u64, u32> {
    let pd = handles::process_space(handle, DEBUG_RIGHTS)?;
    let own = current_process_pd().ok_or(6u32)?;
    if pd == own {
        return Err(5);
    }
    let tid = scheduler::current_tid();
    // Its threads stand still while the list of what it consists of is made.
    let mut state = STATE.lock();
    if state.live(pd).is_some() {
        return Err(87); // ERROR_INVALID_PARAMETER, as in Windows
    }
    suspend(process(pd), true);
    let made = describe(pd);
    let Ok((pid, mut events)) = made else {
        suspend(process(pd), false);
        return made.map(|_| 0);
    };
    if let Some(last) = events.back_mut() {
        last.holds = true;
    }
    if !state.owners.iter().any(|o| o.tid == tid) {
        state.owners.push(Owner { tid, pd: own, kill_on_exit: true });
    }
    state.targets.push(Target { owner: tid, pid, pd, delivered: false, events });
    ACTIVE.fetch_add(1, Ordering::AcqRel);
    drop(state);
    mark(pd, true);
    Ok(1)
}

/// The events that tell a new debugger about a running process
fn describe(pd: u64) -> Result<(u32, VecDeque<Event>), u32> {
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd).ok_or(87u32)?;
    if process.pe32_imports.is_some() {
        return Err(50); // 32-bit programs report no exceptions yet
    }
    let (pid, _) = process.identity.ok_or(87u32)?;
    let mut events = VecDeque::new();
    events.push_back(Event::new(CREATE_PROCESS, pid, &[process.main_image_base, process.teb_base, 0]));
    for (tid, teb) in process.workers.threads() {
        events.push_back(Event::new(CREATE_THREAD, tid, &[teb, 0]));
    }
    let mut ntdll = 0;
    for module in process.modules.iter().filter(|m| m.base != 0 && m.base != process.main_image_base) {
        if module.name.eq_ignore_ascii_case("ntdll.dll") {
            ntdll = module.base;
        }
        events.push_back(Event::new(LOAD_DLL, pid, &[module.base]));
    }
    events.push_back(Event::break_in(pid, ntdll));
    Ok((pid, events))
}

/// DebugBreakProcess
fn break_in(handle: u64) -> Result<u64, u32> {
    let pd = handles::process_space(handle, DEBUG_RIGHTS)?;
    let mut state = STATE.lock();
    let target = state.live(pd).ok_or(5u32)?;
    let mut event = Event::break_in(target.pid, 0);
    event.holds = true;
    target.events.push_back(event);
    suspend(process(pd), true);
    Ok(1)
}

/// The next event of one of the caller's debuggees
fn wait(ms: u32, out: u64) -> Result<u64, u32> {
    let tid = scheduler::current_tid();
    if !helpers::is_user_range_writable(out, EVENT_BYTES as u64) {
        return Err(998);
    }
    let start = sys_uptime_ms();
    loop {
        let found = {
            let mut state = STATE.lock();
            if !state.owners.iter().any(|o| o.tid == tid) {
                return Err(6);
            }
            state.targets.iter_mut().find(|t| t.owner == tid && !t.delivered && !t.events.is_empty()).map(|t| {
                t.delivered = true;
                let event = &t.events[0];
                let mut bytes = [0u8; EVENT_BYTES];
                let head = [event.code, t.pid, event.tid, u32::from(event.first_chance)];
                for (slot, value) in bytes.chunks_exact_mut(4).zip(head) {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
                bytes[16..].copy_from_slice(&event.data);
                bytes
            })
        };
        if let Some(bytes) = found {
            return if helpers::copy_to_user_bytes(out, &bytes, EVENT_BYTES) { Ok(1) } else { Err(998) };
        }
        if ms != u32::MAX && sys_uptime_ms().wrapping_sub(start) >= ms {
            return Err(121); // ERROR_SEM_TIMEOUT
        }
        if scheduler::user_retirement_requested() {
            return Err(6);
        }
        sys_sleep(1);
    }
}

fn go_on(pid: u32, tid: u32, status: u32) -> Result<u64, u32> {
    if !matches!(status, CONTINUE | NOT_HANDLED) {
        return Err(87);
    }
    let owner = scheduler::current_tid();
    let mut state = STATE.lock();
    let index = state.targets.iter()
        .position(|t| t.owner == owner && t.pid == pid && t.delivered && t.events[0].tid == tid)
        .ok_or(87u32)?;
    let target = &mut state.targets[index];
    target.delivered = false;
    let Some(event) = target.events.pop_front() else { return Err(87) };
    event.decide(status);
    if event.holds && target.pd != 0 {
        suspend(process(target.pd), false);
    }
    if event.code == EXIT_PROCESS {
        state.remove(index);
    }
    Ok(1)
}

fn detach(pid: u32) -> Result<u64, u32> {
    let owner = scheduler::current_tid();
    let target = {
        let mut state = STATE.lock();
        let index = state.targets.iter().position(|t| t.owner == owner && t.pid == pid).ok_or(5u32)?;
        state.remove(index)
    };
    let_go(target);
    Ok(1)
}

/// The current thread has an exception. The record and the registers lie in
/// its memory.
fn exception(record: u64, context: u64, first_chance: bool) -> bool {
    let Some(data) = helpers::copy_user_bytes(record, RECORD_BYTES, RECORD_BYTES) else { return false };
    let mut event = Event::new(EXCEPTION, scheduler::current_tid(), &[]);
    event.data.copy_from_slice(&data);
    event.first_chance = first_chance;
    event.context = context;
    report(event)
}

// Offsets in CONTEXT
const MXCSR: u64 = 52;
const FLAGS: u64 = 68;
const GENERAL: u64 = 120;
const FLOATING: u64 = 256;

/// Space and address of the CONTEXT of a thread that waits with an exception
fn reported(tid: u32) -> Option<(u64, u64)> {
    if !active() {
        return None;
    }
    let state = STATE.lock();
    state.targets.iter().filter(|t| t.pd != 0).find_map(|t| {
        let event = t.events.iter().find(|e| e.tid == tid && e.context != 0)?;
        Some((t.pd, event.context))
    })
}

/// Does the thread wait with an exception that a debugger has to answer?
pub(super) fn reports(tid: u32) -> bool {
    reported(tid).is_some()
}

/// Registers of a thread that waits with an exception. None for any other.
pub(super) fn registers(tid: u32, fpu: &mut [u8; 512]) -> Option<Option<Regs>> {
    let (pd, at) = reported(tid)?;
    let mut general = [0u8; 17 * 8];
    let mut flags = [0u8; 4];
    let read = remote::fetch(pd, at + GENERAL, &mut general)
        .and_then(|()| remote::fetch(pd, at + FLAGS, &mut flags))
        .and_then(|()| remote::fetch(pd, at + FLOATING, fpu));
    if read.is_err() {
        return Some(None);
    }
    let of = |i: usize| u64::from_le_bytes(general[i * 8..i * 8 + 8].try_into().unwrap());
    Some(Some(Regs {
        rax: of(0), rcx: of(1), rdx: of(2), rbx: of(3), rsp: of(4), rbp: of(5), rsi: of(6), rdi: of(7),
        r8: of(8), r9: of(9), r10: of(10), r11: of(11), r12: of(12), r13: of(13), r14: of(14), r15: of(15),
        rip: of(16), rflags: u64::from(u32::from_le_bytes(flags)), cs: 0x2b, ss: 0x23,
        ..Regs::default()
    }))
}

/// Replace them. None for a thread without a reported exception.
pub(super) fn set_registers(tid: u32, new: &Regs, control: bool, general: bool, fpu: Option<&[u8; 512]>) -> Option<bool> {
    /// What a program may choose: the arithmetic flags, TF and DF
    const CHANGEABLE: u32 = 0xdd5;
    let (pd, at) = reported(tid)?;
    let put = |offset: u64, bytes: &[u8]| remote::store(pd, at + offset, bytes);
    let write = || -> Result<(), u32> {
        if general {
            let first = [new.rax, new.rcx, new.rdx, new.rbx];
            let rest = [
                new.rbp, new.rsi, new.rdi, new.r8, new.r9, new.r10, new.r11, new.r12, new.r13, new.r14, new.r15,
            ];
            for (i, value) in first.into_iter().enumerate() {
                put(GENERAL + 8 * i as u64, &value.to_le_bytes())?;
            }
            for (i, value) in rest.into_iter().enumerate() {
                put(GENERAL + 8 * (5 + i as u64), &value.to_le_bytes())?;
            }
        }
        if control {
            put(GENERAL + 32, &new.rsp.to_le_bytes())?;
            put(GENERAL + 128, &new.rip.to_le_bytes())?;
            let flags = new.rflags as u32 & CHANGEABLE | 0x202;
            put(FLAGS, &flags.to_le_bytes())?;
        }
        if let Some(fpu) = fpu {
            put(FLOATING, fpu)?;
            put(MXCSR, &fpu[24..28])?;
        }
        Ok(())
    };
    Some(write().is_ok())
}

/// 0 attaches to the process behind a handle, 1 waits for an event, 2 goes on
/// after one, 3 detaches, 4 chooses what the end of the debugger does. 5 is
/// the report of a program about its exception, 6 DebugBreakProcess and 7
/// asks whether a process has a debugger.
pub(super) fn service(op: u64, first: u64, second: u64, third: u64) -> u64 {
    if op == 5 {
        return u64::from(active() && exception(first, second, third != 0));
    }
    let result = if scheduler::current_thread_abi() == AbiPersonality::WindowsI386 {
        Err(50)
    } else {
        match op {
            0 => attach(first),
            1 => wait(first as u32, second),
            2 => go_on(first as u32, (first >> 32) as u32, second as u32),
            3 => detach(first as u32),
            4 => {
                let tid = scheduler::current_tid();
                match STATE.lock().owners.iter_mut().find(|o| o.tid == tid) {
                    Some(owner) => {
                        owner.kill_on_exit = first != 0;
                        Ok(1)
                    }
                    None => Err(6),
                }
            }
            6 => break_in(first),
            7 => handles::process_space(first, LIMITED_QUERY)
                .map(|pd| 1 + u64::from(active() && STATE.lock().live(pd).is_some())),
            _ => Err(87),
        }
    };
    result.unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    })
}

const _: () = assert!(EVENT_BYTES < PAGE_SIZE as usize);
