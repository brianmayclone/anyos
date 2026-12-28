// SPDX-License-Identifier: MIT
//! Machine code for functions that run often (x86-64).
//!
//! The code works on the same frames as the interpreter, so a function can
//! change over at the start of a loop. Functions of one instance call each
//! other directly. Everything else, like functions of the embedder or code
//! that is not compiled yet, goes through `call`.
//!
//! What the code relies on: `Context` has the current places of the memory,
//! the table and the variables, and every helper that could change them
//! brings them up to date. Slots do not move while machine code runs.
#![allow(unsafe_code)]

mod analysis;
mod compile;

use crate::code::{Code, Ins};
use crate::run::Run;
use crate::store::{Global, Instance, Store};
use crate::Trap;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::mem::{offset_of, transmute};
use libmachine::asm::*;
use libmachine::memory::{self, Arena};

/// How often a function is called before it is compiled.
pub(crate) const WARM: u32 = 60;
/// Functions that wait until several can be made executable at once.
const PATIENCE: u32 = 12;
/// How far machine code may go down on the stack of the thread.
const STACK: usize = 640 * 1024;

/// What running machine code needs at hand.
#[repr(C)]
pub(crate) struct Context {
    /// The stack to go back to when something fails.
    stack: usize,
    memory: *mut u8,
    memory_len: usize,
    slots_end: *const u64,
    stack_limit: usize,
    entries: *const Entry,
    globals: *mut Global,
    table: *const u64,
    table_len: usize,
    /// Backward jumps and calls until the next tick.
    fuel: u32,
    run: *mut (),
}

const MEMORY: i32 = offset_of!(Context, memory) as i32;
const MEMORY_LEN: i32 = offset_of!(Context, memory_len) as i32;
const SLOTS_END: i32 = offset_of!(Context, slots_end) as i32;
const STACK_LIMIT: i32 = offset_of!(Context, stack_limit) as i32;
const ENTRIES: i32 = offset_of!(Context, entries) as i32;
const GLOBALS: i32 = offset_of!(Context, globals) as i32;
const TABLE_AT: i32 = offset_of!(Context, table) as i32;
const TABLE_LEN: i32 = offset_of!(Context, table_len) as i32;
const FUEL: i32 = offset_of!(Context, fuel) as i32;

/// One for each function of the store, in the same order.
#[repr(C)]
pub(crate) struct Entry {
    /// The machine code, or the way through `call`.
    code: *const u8,
    type_id: u32,
    instance: u32,
}

const ENTRY: i32 = size_of::<Entry>() as i32;
/// No instance has this number.
pub(crate) const NOBODY: u32 = u32::MAX;

#[derive(Default)]
enum State {
    #[default]
    Cold,
    Waiting(Rc<Native>),
    Ready(Rc<Native>),
    /// Too large, or the system does not allow it.
    Never,
}

struct Native {
    code: memory::Code,
    /// Where to come in at the start of loops: instruction and place.
    loops: Vec<(u32, u32)>,
}

/// The machine code of a store.
#[derive(Default)]
pub(crate) struct Machine {
    arena: Arena,
    pub(crate) entries: Vec<Entry>,
    states: Vec<State>,
    calls: Vec<u32>,
    shared: Option<Shared>,
    off: bool,
    /// Another number of calls than `WARM`, and no waiting.
    warm: Option<u32>,
}

/// Code that all functions use.
struct Shared {
    code: memory::Code,
    /// Leaves machine code with the trap in eax.
    leave: usize,
    /// Calls the function in eax the slow way.
    slow: usize,
}

type Enter = unsafe extern "sysv64" fn(*mut Context, *const u8, *mut u64) -> u32;

/// The number of a trap for machine code. Zero is none.
fn number(trap: Trap) -> u32 {
    trap as u32 + 1
}

fn trap(number: u32) -> Trap {
    use Trap::*;
    const ALL: [Trap; 11] = [
        Unreachable, DivideByZero, IntegerOverflow, InvalidConversion, MemoryOutOfBounds, TableOutOfBounds,
        UndefinedElement, UninitializedElement, SignatureMismatch, StackExhausted, Host,
    ];
    ALL.get(number as usize - 1).copied().unwrap_or(Trap::Unreachable)
}

fn answer(result: Result<(), Trap>) -> u32 {
    result.map_or_else(number, |()| 0)
}

impl Machine {
    /// Without machine code everything is interpreted.
    pub fn turn_off(&mut self) {
        self.off = true;
    }

    pub fn compile_after(&mut self, calls: u32) {
        self.warm = Some(calls);
    }

    pub fn compiled(&self) -> usize {
        self.states.iter().filter(|state| matches!(state, State::Ready(_))).count()
    }

    /// Prepares what is needed for the functions the store has by now.
    fn prepare(&mut self, store: &[crate::store::Function]) -> bool {
        if self.off {
            return false;
        }
        if self.shared.is_none() {
            let shared = shared(&mut self.arena);
            self.off = shared.is_none();
            self.shared = shared;
        }
        let Some(shared) = &self.shared else { return false };
        for function in &store[self.entries.len()..] {
            let instance = function.instance();
            self.entries.push(Entry { code: shared.slow as *const u8, type_id: function.type_id, instance });
            self.states.push(State::Cold);
            self.calls.push(0);
        }
        true
    }

    /// The code of a function that is called or runs a loop, if it is worth
    /// it. In a loop it is wanted at once.
    fn ready(&mut self, at: usize, urgent: bool) -> Option<Rc<Native>> {
        if let State::Waiting(native) = &self.states[at] {
            let native = native.clone();
            match self.arena.request(&native.code, if urgent { 0 } else { PATIENCE }) {
                Some(true) => {
                    self.entries[at].code = native.code.start;
                    self.states[at] = State::Ready(native);
                }
                Some(false) => {}
                None => self.states[at] = State::Never,
            }
        }
        match &self.states[at] {
            State::Ready(native) => Some(native.clone()),
            _ => None,
        }
    }
}

/// The machine code of a function and where to start: at instruction `at`,
/// which has to be the start of a loop, or at the beginning.
pub(crate) fn code_for(store: &mut Store, function: u32, code: &Rc<Code>, instance: &Rc<Instance>, at: Option<usize>) -> Option<*const u8> {
    let index = function as usize;
    if store.machine.entries.len() < store.functions.len() && !store.machine.prepare(&store.functions) {
        return None;
    }
    if matches!(store.machine.states[index], State::Cold) {
        let calls = &mut store.machine.calls[index];
        *calls += 1;
        if at.is_none() && *calls < store.machine.warm.unwrap_or(WARM) {
            return None;
        }
        store.machine.states[index] = compile::compile(store, code, instance)
            .and_then(|(bytes, loops)| Some(State::Waiting(Rc::new(Native { code: store.machine.arena.add(&bytes)?, loops }))))
            .unwrap_or(State::Never);
    }
    let native = store.machine.ready(index, at.is_some() || store.machine.warm.is_some())?;
    let Some(at) = at else { return Some(native.code.start) };
    let place = native.loops.binary_search_by_key(&(at as u32), |entry| entry.0).ok()?;
    // SAFETY: the place lies within the code.
    Some(unsafe { native.code.start.add(native.loops[place].1 as usize) })
}

/// Enters and leaves machine code, and calls what has none.
fn shared(arena: &mut Arena) -> Option<Shared> {
    let mut a = Asm::default();
    let saved = [RBP, RBX, R12, R13, R14, R15];
    for reg in saved {
        a.push(reg);
    }
    a.add_imm(RSP, -8);
    a.store(RDI, 0, RSP);
    a.mov(RBX, RDI);
    a.mov(R12, RDX);
    a.load(R13, RBX, MEMORY);
    a.load(R14, RBX, MEMORY_LEN);
    a.registers(0, false, &[0xff], 2, RSI);
    a.alu32(XOR, RAX, RAX);
    let leave = a.code.len();
    a.load(RSP, RBX, 0);
    a.add_imm(RSP, 8);
    for reg in saved.into_iter().rev() {
        a.pop(reg);
    }
    a.ret();
    let slow = a.code.len();
    let good = a.label();
    a.add_imm(RSP, -8);
    a.mov(RDI, RBX);
    a.mov32(RSI, RAX);
    a.mov(RDX, R12);
    a.call(call as *const () as usize);
    a.test32(RAX, RAX);
    a.jump_if(Cond::Equal, good);
    a.load(RSP, RBX, 0);
    a.add_imm(RSP, 8);
    for reg in saved.into_iter().rev() {
        a.pop(reg);
    }
    a.ret();
    a.bind(good);
    a.add_imm(RSP, 8);
    a.ret();
    let code = arena.add(&a.finish())?;
    (arena.request(&code, 0) == Some(true)).then(|| Shared {
        leave: code.start as usize + leave, slow: code.start as usize + slow, code,
    })
}

/// Runs machine code on the frame that starts at slot `base`. The store has
/// to be in `run`.
pub(crate) fn enter(run: &mut Run, code: *const u8, instance: &Rc<Instance>, base: usize) -> Result<(), Trap> {
    let own = &run as *const _ as usize;
    let limit = *run.stack_limit.get_or_insert(own.saturating_sub(STACK));
    if own < limit {
        return Err(Trap::StackExhausted);
    }
    let start = {
        let store = run.guard.as_mut().unwrap();
        store.stack_limit = limit;
        store.machine.shared.as_ref().unwrap().code.start
    };
    let mut context = Context {
        stack: 0, memory: core::ptr::null_mut(), memory_len: 0, slots_end: core::ptr::null(), stack_limit: limit,
        entries: core::ptr::null(), globals: core::ptr::null_mut(), table: core::ptr::null(), table_len: 0,
        fuel: run.fuel, run: run as *mut Run as *mut (),
    };
    let outer = run.instance.replace(instance.clone());
    refresh(&mut context, run);
    let slots = run.slots.as_mut_ptr();
    run.entered += 1;
    // SAFETY: `start` is the code that `shared` made. It gets a frame inside
    // the slots, and `run` is not used here until it returns.
    let result = unsafe {
        let enter: Enter = transmute(start);
        enter(&mut context, code, slots.add(base))
    };
    run.entered -= 1;
    run.fuel = context.fuel;
    run.instance = outer;
    if result == 0 { Ok(()) } else { Err(trap(result)) }
}

/// Everything that can have moved.
fn refresh(context: &mut Context, run: &mut Run) {
    let instance = run.instance.as_ref().unwrap();
    let store = run.guard.as_mut().unwrap();
    context.memory = run.memory.as_mut_ptr();
    context.memory_len = run.memory.len();
    // SAFETY: the end of the slots.
    context.slots_end = unsafe { run.slots.as_ptr().add(run.slots.len()) };
    if store.machine.entries.len() < store.functions.len() {
        let Store { machine, functions, .. } = &mut **store;
        machine.prepare(functions);
    }
    context.entries = store.machine.entries.as_ptr();
    context.globals = store.globals.as_mut_ptr();
    if let Some(table) = instance.tables.first() {
        let items = &store.tables[*table as usize].items;
        (context.table, context.table_len) = (items.as_ptr(), items.len());
    }
}

/// The run of a context. `frame` is the current frame.
///
/// # Safety
/// Only for helpers that machine code calls with its own context: `enter`
/// waits for the machine code and uses nothing of the run meanwhile.
unsafe fn open<'a>(context: *mut Context, frame: *mut u64) -> (&'a mut Context, &'a mut Run<'a>, usize) {
    let context = &mut *context;
    let run = &mut *(context.run as *mut Run<'a>);
    run.fuel = context.fuel;
    let base = frame.offset_from(run.slots.as_ptr()) as usize;
    (context, run, base)
}

/// Calls any function. Its arguments are at the start of the frame.
unsafe extern "sysv64" fn call(context: *mut Context, function: u32, frame: *mut u64) -> u32 {
    let (context, run, base) = open(context, frame);
    let result = run.nested(function, base);
    context.fuel = run.fuel;
    // After an error nothing is left to go on with.
    if result.is_ok() {
        refresh(context, run);
    }
    answer(result)
}

/// Runs one instruction the way the interpreter does.
unsafe extern "sysv64" fn single(context: *mut Context, ins: *const Ins, frame: *mut u64) -> u32 {
    let (context, run, base) = open(context, frame);
    let instance = run.instance.clone().unwrap();
    let result = run.single(*ins, &instance, base);
    refresh(context, run);
    answer(result)
}

/// Finds the function an indirect call means. The number goes to the slot
/// that the first argument or result has, behind the arguments.
unsafe extern "sysv64" fn choose(context: *mut Context, ins: *const Ins, place: u32, function: *mut u32) -> u32 {
    let context = &mut *context;
    let run = &mut *(context.run as *mut Run);
    let instance = run.instance.clone().unwrap();
    match run.guard.as_ref().unwrap().choose(&instance, *ins, place) {
        Ok(found) => {
            *function = found;
            0
        }
        Err(trap) => number(trap),
    }
}

unsafe extern "sysv64" fn tick(context: *mut Context) -> u32 {
    let context = &mut *context;
    let run = &mut *(context.run as *mut Run);
    context.fuel = crate::run::TICK;
    answer(run.host.tick())
}
