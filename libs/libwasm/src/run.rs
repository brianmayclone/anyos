// SPDX-License-Identifier: MIT
//! Runs translated functions.

use crate::code::*;
use crate::store::{grow, inside, Instance, Store, Target};
use crate::{numeric, translate, Trap, PAGE};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{RefCell, RefMut};
use core::mem::take;

/// The most slots of all frames of a run.
const MOST_SLOTS: usize = 1 << 20;
const MOST_FRAMES: usize = 40_000;
/// Calls to the embedder that call back use the stack of the embedder.
const MOST_RUNS: usize = 100;
/// Backward jumps and calls between two ticks.
const TICK: u32 = 1 << 16;

/// What the embedder does for running code.
pub trait Host {
    /// Calls the function that was added with this number. The store can be
    /// used meanwhile. `results` is empty and needs one value per result.
    fn call(&mut self, id: u32, args: &[u64], results: &mut Vec<u64>) -> Result<(), Trap>;

    /// Now and then during long runs, for example to end them. The store
    /// must not be used here.
    fn tick(&mut self) -> Result<(), Trap> {
        Ok(())
    }
}

/// Calls a function of the store.
pub fn invoke(
    store: &RefCell<Store>, function: u32, args: &[u64], host: &mut dyn Host,
) -> Result<Vec<u64>, Trap> {
    let mut guard = store.borrow_mut();
    let (code, instance) = match &guard.functions[function as usize].target {
        Target::Code { instance, body } => (code_of(instance, *body), instance.clone()),
        Target::Host(id) => {
            let (id, mut results) = (*id, Vec::new());
            drop(guard);
            host.call(id, args, &mut results)?;
            return Ok(results);
        }
    };
    if guard.depth >= MOST_RUNS {
        return Err(Trap::StackExhausted);
    }
    guard.depth += 1;
    let mut run = Run {
        store, host, slots: take(&mut guard.spare), frames: Vec::new(), memory: Vec::new(), memory_at: None,
    };
    let count = code.results;
    let done = run.start(guard, code, instance, args);
    let mut guard = store.borrow_mut();
    run.give_memory_back(&mut guard);
    guard.depth -= 1;
    let results = done.map(|()| run.slots[..count].to_vec());
    guard.spare = run.slots;
    results
}

/// The code of a function, which is translated now if it never ran.
fn code_of(instance: &Instance, body: usize) -> Rc<Code> {
    let module = &instance.module;
    // The module was checked when it was read, so nothing fails here.
    module.bodies[body].code
        .get_or_init(|| Rc::new(translate::translate(module, body, true).unwrap_or_default()))
        .clone()
}

/// A function that waits for another one.
struct Frame {
    code: Rc<Code>,
    instance: Rc<Instance>,
    base: usize,
    at: usize,
}

/// Why the loop over the instructions stopped.
enum Next {
    /// Call the function with this number, the arguments are at a slot.
    Call(u32, usize),
    Return,
}

struct Run<'a> {
    store: &'a RefCell<Store>,
    host: &'a mut dyn Host,
    slots: Vec<u64>,
    frames: Vec<Frame>,
    /// The bytes of the memory in use. They are only here while code runs.
    memory: Vec<u8>,
    memory_at: Option<u32>,
}

macro_rules! load {
    ($run:ident, $regs:ident, $ins:ident, $size:literal, $read:ty, $as:ty) => {{
        let at = $regs[$ins.b as usize] as u32 as usize + $ins.imm as usize;
        let Some(bytes) = $run.memory.get(at..at + $size) else { return Err(Trap::MemoryOutOfBounds) };
        let mut own = [0; $size];
        own.copy_from_slice(bytes);
        $regs[$ins.a as usize] = <$read>::from_le_bytes(own) as $as as u64;
    }};
}

macro_rules! store {
    ($run:ident, $regs:ident, $ins:ident, $size:literal, $write:ty) => {{
        let at = $regs[$ins.b as usize] as u32 as usize + $ins.imm as usize;
        let value = $regs[$ins.c as usize] as $write;
        let Some(bytes) = $run.memory.get_mut(at..at + $size) else { return Err(Trap::MemoryOutOfBounds) };
        bytes.copy_from_slice(&value.to_le_bytes());
    }};
}

impl<'a> Run<'a> {
    fn take_memory(&mut self, store: &mut Store, instance: &Instance) {
        let wanted = instance.memories.first().copied();
        if wanted != self.memory_at {
            self.give_memory_back(store);
            if let Some(at) = wanted {
                self.memory = take(&mut *store.memories[at as usize].bytes.borrow_mut());
                self.memory_at = wanted;
            }
        }
    }

    fn give_memory_back(&mut self, store: &mut Store) {
        if let Some(at) = self.memory_at.take() {
            *store.memories[at as usize].bytes.borrow_mut() = take(&mut self.memory);
        }
    }

    /// Makes room for a frame whose parameters are there already.
    fn open_frame(&mut self, code: &Code, base: usize) -> Result<(), Trap> {
        let end = base + code.frame;
        if end > MOST_SLOTS || self.frames.len() >= MOST_FRAMES {
            return Err(Trap::StackExhausted);
        }
        if end > self.slots.len() {
            self.slots.resize((end * 2).min(MOST_SLOTS), 0);
        }
        self.slots[base + code.params..base + code.locals].fill(0);
        Ok(())
    }

    fn start(
        &mut self, mut store: RefMut<'a, Store>, mut code: Rc<Code>, mut instance: Rc<Instance>, args: &[u64],
    ) -> Result<(), Trap> {
        if self.slots.len() < args.len() {
            self.slots.resize(args.len(), 0);
        }
        self.slots[..args.len()].copy_from_slice(args);
        self.open_frame(&code, 0)?;
        self.take_memory(&mut store, &instance);
        let (mut base, mut at, mut fuel) = (0, 0, TICK);
        loop {
            match self.steps(&mut store, &code, &instance, base, &mut at, &mut fuel)? {
                Next::Return => {
                    let Some(frame) = self.frames.pop() else { return Ok(()) };
                    if !Rc::ptr_eq(&instance, &frame.instance) {
                        self.take_memory(&mut store, &frame.instance);
                    }
                    Frame { code, instance, base, at } = frame;
                }
                Next::Call(function, first) => {
                    let function = &store.functions[function as usize];
                    let (next, own) = match &function.target {
                        Target::Code { instance, body } => (code_of(instance, *body), instance.clone()),
                        Target::Host(id) => {
                            let (id, params, count) = (*id, function.kind.params.len(), function.kind.results.len());
                            self.give_memory_back(&mut store);
                            drop(store);
                            let mut results = Vec::new();
                            let first = base + first;
                            self.host.call(id, &self.slots[first..first + params], &mut results)?;
                            store = self.store.borrow_mut();
                            results.resize(count, 0);
                            self.slots[first..first + count].copy_from_slice(&results);
                            self.take_memory(&mut store, &instance);
                            continue;
                        }
                    };
                    let first = base + first;
                    self.open_frame(&next, first)?;
                    if !Rc::ptr_eq(&instance, &own) {
                        self.take_memory(&mut store, &own);
                    }
                    self.frames.push(Frame { code, instance, base, at });
                    (code, instance, base, at) = (next, own, first, 0);
                }
            }
        }
    }

    /// Runs the instructions of a function until it calls or ends.
    fn steps(
        &mut self, store: &mut Store, code: &Code, instance: &Instance, base: usize, at: &mut usize, fuel: &mut u32,
    ) -> Result<Next, Trap> {
        let regs = &mut self.slots[base..base + code.frame];
        let list = &code.ins[..];
        let mut next = *at;
        /// Goes to the destination of an instruction.
        macro_rules! jump {
            ($to:expr) => {{
                let to = $to as u32 as usize;
                if to <= next {
                    *fuel -= 1;
                    if *fuel == 0 {
                        *fuel = TICK;
                        self.host.tick()?;
                    }
                }
                next = to;
            }};
        }
        loop {
            let ins = list[next];
            next += 1;
            /// The operations that code uses all the time get a branch of
            /// their own: with a slot, with a constant.
            macro_rules! step {
                (
                    numbers: $($number:literal)*;
                    constants: $($plain:literal $constant:literal)*;
                    jumps: $($test:literal $jump:literal $jump_constant:literal)*;
                    $($others:tt)*
                ) => {
                    match ins.op {
                        $($number => {
                            regs[ins.a as usize] = numeric::apply($number, regs[ins.b as usize], regs[ins.c as usize])?;
                        })*
                        $($constant => {
                            regs[ins.a as usize] = numeric::apply($plain, regs[ins.b as usize], ins.imm)?;
                        })*
                        $($jump => {
                            if numeric::apply($test, regs[ins.b as usize], regs[ins.c as usize])? != 0 {
                                jump!(ins.imm);
                            }
                        }
                        $jump_constant => {
                            if numeric::apply($test, regs[ins.b as usize], ins.imm >> 32)? != 0 {
                                jump!(ins.imm);
                            }
                        })*
                        $($others)*
                    }
                };
            }
            step! {
                numbers:
                    0x45 0x46 0x47 0x48 0x49 0x4a 0x4b 0x4c 0x4d 0x4e 0x4f 0x50 0x51 0x52 0x53 0x54 0x55 0x56 0x57 0x58
                    0x59 0x5a 0x5b 0x5c 0x5d 0x5e 0x5f 0x60 0x61 0x62 0x63 0x64 0x65 0x66 0x6a 0x6b 0x6c 0x71 0x72 0x73
                    0x74 0x75 0x76 0x77 0x78 0x7c 0x7d 0x7e 0x83 0x84 0x85 0x86 0x87 0x88 0x89 0x8a 0x92 0x93 0x94 0x95
                    0x99 0x9a 0x9f 0xa0 0xa1 0xa2 0xa3 0xa7 0xac 0xad 0xb7 0xb8 0xb6 0xbb 0xc0 0xc1;
                constants:
                    0x46 0x246 0x47 0x247 0x48 0x248 0x49 0x249 0x4a 0x24a 0x4b 0x24b 0x4c 0x24c 0x4d 0x24d 0x4e 0x24e
                    0x4f 0x24f 0x51 0x251 0x52 0x252 0x6a 0x26a 0x6b 0x26b 0x6c 0x26c 0x71 0x271 0x72 0x272 0x73 0x273
                    0x74 0x274 0x75 0x275 0x76 0x276 0x77 0x277 0x7c 0x27c 0x7d 0x27d 0x7e 0x27e 0x83 0x283 0x84 0x284
                    0x85 0x285 0x86 0x286 0x87 0x287 0x88 0x288;
                jumps:
                    0x46 0x346 0x3c6 0x47 0x347 0x3c7 0x48 0x348 0x3c8 0x49 0x349 0x3c9 0x4a 0x34a 0x3ca
                    0x4b 0x34b 0x3cb 0x4c 0x34c 0x3cc 0x4d 0x34d 0x3cd 0x4e 0x34e 0x3ce 0x4f 0x34f 0x3cf;
                COPY => regs[ins.a as usize] = regs[ins.b as usize],
                CONST => regs[ins.a as usize] = ins.imm,
                JUMP => jump!(ins.imm),
                JUMP_IF => if regs[ins.b as usize] != 0 { jump!(ins.imm) },
                JUMP_UNLESS => if regs[ins.b as usize] == 0 { jump!(ins.imm) },
                TABLE => {
                    let last = ins.imm as u32 as usize - 1;
                    let chosen = (regs[ins.b as usize] as u32 as usize).min(last);
                    jump!(code.targets[(ins.imm >> 32) as usize + chosen]);
                }
                RETURN => return Ok(Next::Return),
                RETURN_ONE => {
                    regs[0] = regs[ins.b as usize];
                    return Ok(Next::Return);
                }
                CALL | CALL_INDIRECT => {
                    let function = if ins.op == CALL {
                        instance.functions[ins.imm as usize]
                    } else {
                        let table = &store.tables[instance.tables[ins.c as usize] as usize].items;
                        match table.get(regs[ins.b as usize] as u32 as usize) {
                            None => return Err(Trap::UndefinedElement),
                            Some(0) => return Err(Trap::UninitializedElement),
                            Some(function) => {
                                let function = *function as u32 - 1;
                                if store.functions[function as usize].type_id != instance.types[ins.imm as usize] {
                                    return Err(Trap::SignatureMismatch);
                                }
                                function
                            }
                        }
                    };
                    *fuel -= 1;
                    if *fuel == 0 {
                        *fuel = TICK;
                        self.host.tick()?;
                    }
                    *at = next;
                    return Ok(Next::Call(function, ins.a as usize));
                }
                SELECT => {
                    let from = if regs[ins.imm as usize] as u32 != 0 { ins.b } else { ins.c };
                    regs[ins.a as usize] = regs[from as usize];
                }
                GLOBAL_GET => regs[ins.a as usize] = store.globals[instance.globals[ins.imm as usize] as usize].value,
                GLOBAL_SET => store.globals[instance.globals[ins.imm as usize] as usize].value = regs[ins.b as usize],
                0x28 | 0x2a | 0x35 => load!(self, regs, ins, 4, u32, u32),
                0x29 | 0x2b => load!(self, regs, ins, 8, u64, u64),
                0x2c => load!(self, regs, ins, 1, i8, u32),
                0x2d | 0x31 => load!(self, regs, ins, 1, u8, u8),
                0x2e => load!(self, regs, ins, 2, i16, u32),
                0x2f | 0x33 => load!(self, regs, ins, 2, u16, u16),
                0x30 => load!(self, regs, ins, 1, i8, i64),
                0x32 => load!(self, regs, ins, 2, i16, i64),
                0x34 => load!(self, regs, ins, 4, i32, i64),
                0x36 | 0x38 | 0x3e => store!(self, regs, ins, 4, u32),
                0x37 | 0x39 => store!(self, regs, ins, 8, u64),
                0x3a | 0x3c => store!(self, regs, ins, 1, u8),
                0x3b | 0x3d => store!(self, regs, ins, 2, u16),
                MEMORY_SIZE => regs[ins.a as usize] = (self.memory.len() / PAGE) as u64,
                MEMORY_GROW => {
                    let at = instance.memories[0] as usize;
                    let old = grow(&mut self.memory, regs[ins.b as usize] as u32, store.memories[at].max);
                    if old.is_some() {
                        // Whoever still has the old bytes sees none.
                        store.memories[at].bytes = Rc::default();
                    }
                    regs[ins.a as usize] = old.unwrap_or(u32::MAX) as u64;
                }
                UNREACHABLE => return Err(Trap::Unreachable),
                REF_FUNC => regs[ins.a as usize] = instance.functions[ins.imm as usize] as u64 + 1,
                REF_IS_NULL => regs[ins.a as usize] = (regs[ins.b as usize] == 0) as u64,
                TABLE_GET..=TABLE_INIT | ELEMENTS_DROP | MEMORY_FILL..=DATA_DROP =>
                    bulk(ins, regs, store, instance, &mut self.memory)?,
                op => {
                    let second = if op & WITH_CONST != 0 { ins.imm } else { regs[ins.c as usize] };
                    regs[ins.a as usize] = number(op & !WITH_CONST, regs[ins.b as usize], second)?;
                }
            }
        }
    }
}

/// The operations on numbers that are rare.
#[inline(never)]
fn number(op: u16, x: u64, y: u64) -> Result<u64, Trap> {
    numeric::apply(op, x, y)
}

/// The operations on tables, and on many bytes at once.
#[inline(never)]
fn bulk(ins: Ins, regs: &mut [u64], store: &mut Store, instance: &Instance, memory: &mut [u8]) -> Result<(), Trap> {
    let table = |index: u64| instance.tables[index as u32 as usize] as usize;
    let get = |slot: u16| regs[slot as usize] as u32 as u64;
    let (to, from, count) = (get(ins.a), get(ins.b), get(ins.c));
    let end = |at: u64| at as usize + count as usize;
    match ins.op {
        TABLE_GET => {
            let items = &store.tables[table(ins.imm)].items;
            regs[ins.a as usize] = *items.get(from as usize).ok_or(Trap::TableOutOfBounds)?;
        }
        TABLE_SET => {
            let items = &mut store.tables[table(ins.imm)].items;
            *items.get_mut(from as usize).ok_or(Trap::TableOutOfBounds)? = regs[ins.c as usize];
        }
        TABLE_SIZE => regs[ins.a as usize] = store.tables[table(ins.imm)].items.len() as u64,
        TABLE_GROW => {
            let old = store.grow_table(table(ins.imm) as u32, count as u32, regs[ins.b as usize]);
            regs[ins.a as usize] = old.unwrap_or(u32::MAX) as u64;
        }
        TABLE_FILL => {
            let items = &mut store.tables[table(ins.imm)].items;
            if !inside(to, count, items.len()) {
                return Err(Trap::TableOutOfBounds);
            }
            items[to as usize..end(to)].fill(regs[ins.b as usize]);
        }
        TABLE_COPY => {
            let (target, source) = (table(ins.imm >> 32), table(ins.imm));
            if !inside(to, count, store.tables[target].items.len())
                || !inside(from, count, store.tables[source].items.len())
            {
                return Err(Trap::TableOutOfBounds);
            }
            if target == source {
                store.tables[target].items.copy_within(from as usize..end(from), to as usize);
            } else {
                let part = store.tables[source].items[from as usize..end(from)].to_vec();
                store.tables[target].items[to as usize..end(to)].copy_from_slice(&part);
            }
        }
        TABLE_INIT => {
            let elements = instance.elements.borrow();
            let part = &elements[ins.imm as u32 as usize];
            let items = &mut store.tables[table(ins.imm >> 32)].items;
            if !inside(from, count, part.len()) || !inside(to, count, items.len()) {
                return Err(Trap::TableOutOfBounds);
            }
            items[to as usize..end(to)].copy_from_slice(&part[from as usize..end(from)]);
        }
        ELEMENTS_DROP => instance.elements.borrow_mut()[ins.imm as usize] = Vec::new(),
        MEMORY_FILL => {
            if !inside(to, count, memory.len()) {
                return Err(Trap::MemoryOutOfBounds);
            }
            memory[to as usize..end(to)].fill(from as u8);
        }
        MEMORY_COPY => {
            if !inside(to, count, memory.len()) || !inside(from, count, memory.len()) {
                return Err(Trap::MemoryOutOfBounds);
            }
            memory.copy_within(from as usize..end(from), to as usize);
        }
        MEMORY_INIT => {
            let part = instance.data(ins.imm as usize);
            if !inside(from, count, part.len()) || !inside(to, count, memory.len()) {
                return Err(Trap::MemoryOutOfBounds);
            }
            memory[to as usize..end(to)].copy_from_slice(&part[from as usize..end(from)]);
        }
        _ => instance.dropped.borrow_mut()[ins.imm as usize] = true,
    }
    Ok(())
}
