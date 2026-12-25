// SPDX-License-Identifier: MIT
//! Bytecode to machine code, one instruction after the other.
//!
//! Operands that a block has pushed stay virtual for as long as possible: a
//! number in a register, a constant, or a note that it is still in its
//! variable. They reach the operand stack in memory where blocks meet, before
//! most calls of helpers and on the way back to the interpreter.
//!
//! Registers: rbx context, r12 end of the operand stack, r13 local variables,
//! r14 remaining steps, r15 captured variables, rbp first operand.

use super::asm::*;
use super::*;
use crate::bytecode::{Constant, Op};
use crate::value::{JsArray, ACCESSORS, PRIMITIVE, PROPERTIES, VALUE};

const CONTEXT_SP: i32 = 0;
const CONTEXT_LOCALS: i32 = 8;
const CONTEXT_LEFT: i32 = 16;
const CONTEXT_CELLS: i32 = 24;
const CONTEXT_BASE: i32 = 32;
const CONTEXT_LIMIT: i32 = 40;
const CONTEXT_THIS: i32 = 48;
const CONTEXT_WINDOW: i32 = 72;
const CONTEXT_OLD: i32 = 80;

const _: () = {
    assert!(core::mem::offset_of!(Context, sp) == CONTEXT_SP as usize);
    assert!(core::mem::offset_of!(Context, locals) == CONTEXT_LOCALS as usize);
    assert!(core::mem::offset_of!(Context, left) == CONTEXT_LEFT as usize);
    assert!(core::mem::offset_of!(Context, cells) == CONTEXT_CELLS as usize);
    assert!(core::mem::offset_of!(Context, base) == CONTEXT_BASE as usize);
    assert!(core::mem::offset_of!(Context, limit) == CONTEXT_LIMIT as usize);
    assert!(core::mem::offset_of!(Context, this) == CONTEXT_THIS as usize);
    assert!(core::mem::offset_of!(Context, window) == CONTEXT_WINDOW as usize);
    assert!(core::mem::offset_of!(Context, old) == CONTEXT_OLD as usize);
};

/// Longer functions are mostly start-up code that runs once.
const LONGEST: usize = 30_000;
/// Shorter blocks are not worth leaving the interpreter for.
const SHORTEST_ENTRY: usize = 4;
/// Registers for numbers. The last two are for intermediate results.
const NUMBER_REGS: u8 = 14;
const SPARE: Reg = 15;

/// An operand that is not on the stack in memory yet.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Operand {
    Number(Reg),
    Constant { tag: i32, payload: u64 },
    /// Unchanged since it was read from the variable.
    Local(u16),
    SharedLocal(u16),
    Captured(u16),
    This,
    /// In memory, at this distance from the end of the stack.
    Memory(i32),
}

#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Known {
    Nothing,
    /// Initialized and stored in the frame itself.
    Present,
    Number,
}

enum Cold {
    /// Back to the interpreter.
    Exit { pc: usize, refund: i32, operands: Vec<Operand> },
    /// To a block that expects its operands in memory.
    Edge { to: Label, refund: i32, operands: Vec<Operand> },
    /// Truth of the value at the address, into ecx.
    Truth { base: Reg, disp: i32, take: bool, back: Label },
    /// Release the value with tag eax and payload rdx.
    Release { back: Label },
    /// A property the code did not find at the place it was last.
    Named { receiver: Operand, site: u64, exit: Label, back: Label },
    /// A global variable that is not where it was.
    Global { site: u64, exit: Label, back: Label },
    /// Whether two values are equal, into eax, if their bits do not tell.
    Same { left: (Reg, i32), right: (Reg, i32), strict: bool, exit: Label, back: Label },
    /// Anything but an existing element of an ordinary array.
    Element { receiver: Operand, key: Operand, exit: Label, back: Label },
}

struct Compiler<'a> {
    asm: Asm,
    chunk: &'a Chunk,
    layout: &'a Layout,
    starts: Vec<bool>,
    loops: Vec<bool>,
    labels: Vec<Label>,
    leave: Label,
    /// Goes on with the frame a call or return left.
    switch: Label,
    resume: Vec<u32>,
    /// See `Native::depth`.
    depth: usize,
    operands: Vec<Operand>,
    /// Operands in memory that certainly belong to this function.
    in_memory: i32,
    known: Vec<Known>,
    busy: Vec<Reg>,
    cold: Vec<(Label, Cold)>,
    sites: Vec<Site>,
    /// Steps paid at the start of the block, which begins at `block`.
    paid: usize,
    block: usize,
    pc: usize,
    exit: Option<Label>,
    /// Without a frame, see `leaf`.
    leaf: bool,
}

enum Flow {
    /// Continue behind this many instructions.
    Next(usize),
    Ends,
}

fn jump_target(pc: usize, offset: i32) -> usize {
    (pc as i64 + 1 + offset as i64) as usize
}

/// Calls and returns end a block, but not the machine code.
fn is_transfer(op: Op) -> bool {
    matches!(op, Op::Call(_) | Op::CallMethod(_) | Op::New(_) | Op::Return)
}

/// Whether the instruction is translated. All others end a block.
pub(super) fn is_supported(chunk: &Chunk, op: Op) -> bool {
    use Op::*;
    let text = |index: u16| match chunk.constants.get(index as usize) {
        Some(Constant::String(text)) => Some(text),
        _ => None,
    };
    let local = |slot: u16| slot < chunk.local_count;
    let writable = |flags: &[bool], slot: u16| flags.get(slot as usize) != Some(&false);
    match op {
        LoadConst(index) => return matches!(chunk.constants.get(index as usize), Some(Constant::Number(_) | Constant::String(_))),
        LoadLocal(slot) | InitLocal(slot) => return local(slot),
        StoreLocal(slot) => return local(slot) && writable(&chunk.local_mutable, slot),
        LoadUpdateLocal { slot, .. } => return local(slot) && writable(&chunk.local_mutable, slot),
        CloneLocal(slot) | ResetLocal(slot) => return local(slot),
        StoreUpvalue(slot) => return writable(&chunk.upvalue_mutable, slot),
        LoadGlobal(name) | GetPropNamed(name) => return text(name).is_some(),
        // The variables it shares already have a place of their own.
        Closure(index) => {
            return matches!(chunk.constants.get(index as usize), Some(Constant::Function(function))
                if function.upvalues.iter().all(|shared| !shared.is_local
                    || chunk.captured_locals.get(shared.index as usize) == Some(&true)))
        }
        NewLiteral(names) => return matches!(chunk.constants.get(names as usize), Some(Constant::Names(_))),
        SetPropNamed(name) => {
            return text(name).is_some_and(|name| name.as_bytes().first() != Some(&b'#') && name.as_str() != "__proto__")
        }
        _ => {}
    }
    matches!(
        op,
        LoadUndefined | LoadNull | LoadTrue | LoadFalse | Pop | Dup | DupPair | LoadUpvalue(_)
            | Add | Sub | Mul | Div | Mod
            | Neg | BitAnd | BitOr | BitXor | BitNot | Shl | Shr | UShr | Eq | Ne | StrictEq | StrictNe | Lt
            | Le | Gt | Ge | Not | Jump(_) | JumpIfTrue(_) | JumpIfFalse(_) | JumpIfNullish(_) | GetProp
            | SetProp | LoadThis | Nop | Void | Typeof | NewObject | NewArray(_) | Pos | ForInNext
            | IterNext | InstanceOf | LoadSelf | RequireObjectCoercible | TryCatch(..) | TryEnd
            | Update { .. }
    )
}

pub(super) fn compile(chunk: &Chunk, layout: &Layout, arena: &mut Arena, leaf: bool) -> Option<Native> {
    let code = &chunk.code;
    if code.len() > LONGEST || chunk.is_generator || chunk.is_async {
        return None;
    }
    let mut starts = alloc::vec![false; code.len() + 1];
    let mut loops = starts.clone();
    starts[0] = true;
    if let Some(start) = starts.get_mut(chunk.call_entry) {
        *start = true;
    }
    let (mut pushes, mut useful) = (0, 0);
    for (pc, &op) in code.iter().enumerate() {
        if !is_supported(chunk, op) {
            starts[pc + 1] = true;
            useful += usize::from(is_transfer(op));
            continue;
        }
        useful += 1;
        pushes += if matches!(op, Op::DupPair | Op::ForInNext | Op::IterNext) { 2 } else { 1 };
        if let Op::Jump(offset) | Op::JumpIfTrue(offset) | Op::JumpIfFalse(offset) | Op::JumpIfNullish(offset) = op {
            let target = jump_target(pc, offset);
            *starts.get_mut(target)? = true;
            loops[target] |= target <= pc;
            if matches!(op, Op::Jump(_)) {
                starts[pc + 1] = true;
            }
        }
        if let Op::TryCatch(catch, _) = op {
            *starts.get_mut(jump_target(pc, catch))? = true;
        }
    }
    if useful < SHORTEST_ENTRY && !leaf {
        return None;
    }
    let mut asm = Asm::default();
    let labels = (0..=code.len()).map(|_| asm.label()).collect();
    let (leave, switch) = (asm.label(), asm.label());
    let names = code.iter().filter(|op| matches!(op, Op::GetPropNamed(_) | Op::SetPropNamed(_) | Op::LoadGlobal(_)));
    let mut compiler = Compiler {
        asm,
        chunk,
        layout,
        starts,
        loops,
        labels,
        leave,
        switch,
        resume: alloc::vec![0; code.len()],
        depth: pushes + 8,
        operands: Vec::new(),
        in_memory: 0,
        known: alloc::vec![Known::Nothing; chunk.local_count as usize],
        busy: Vec::new(),
        cold: Vec::new(),
        // The code contains addresses of the elements.
        sites: Vec::with_capacity(names.count()),
        paid: 0,
        block: 0,
        pc: 0,
        exit: None,
        leaf,
    };
    let entries = compiler.run();
    let Compiler { asm, sites, resume, depth, .. } = compiler;
    let code = arena.add(&asm.finish())?;
    Some(Native { code, entries, resume, depth, _sites: sites })
}

impl Compiler<'_> {
    fn run(&mut self) -> Vec<u32> {
        let mut entries = alloc::vec![0; self.chunk.code.len()];
        self.prologue();
        let mut open = false;
        let mut pc = 0;
        while pc < self.chunk.code.len() {
            self.pc = pc;
            self.exit = None;
            self.busy.clear();
            if self.starts[pc] {
                if open {
                    self.spill();
                }
                self.operands.clear();
                self.in_memory = 0;
                self.known.fill(Known::Nothing);
                self.asm.bind(self.labels[pc]);
                let length = self.block_length(pc);
                (self.block, self.paid) = (pc, 0);
                let transfer = self.chunk.code.get(pc + length).is_some_and(|&op| is_transfer(op));
                if length > 0 || transfer {
                    self.resume[pc] = self.asm.code.len() as u32;
                }
                if length >= SHORTEST_ENTRY || transfer && length > 0 || self.loops[pc] && length > 0 {
                    entries[pc] = self.asm.code.len() as u32;
                }
                if length > 0 {
                    // Calls without a frame are short and may have
                    // stored something already.
                    if !self.leaf {
                        let exit = self.exit();
                        self.asm.cmp32_imm(R14, 0);
                        self.asm.jump_if(Cond::LessEqual, exit);
                    }
                    self.asm.sub32_imm(R14, length as i32);
                    self.paid = length;
                    self.exit = None;
                }
                if self.loops[pc] {
                    let exit = self.exit();
                    self.asm.alu_mem(CMP, R12, RBX, CONTEXT_LIMIT);
                    self.asm.jump_if(Cond::Above, exit);
                    self.exit = None;
                }
                open = true;
            }
            if !open {
                // Unreachable: nothing jumps here.
                pc += 1;
                continue;
            }
            match self.instruction(self.chunk.code[pc]) {
                Flow::Next(count) => {
                    debug_assert!((pc + 1..pc + count).all(|at| !self.starts[at]));
                    pc += count;
                }
                Flow::Ends => {
                    open = false;
                    pc += 1;
                }
            }
        }
        // The function may fall off its end, or jump there.
        self.pc = pc;
        self.exit = None;
        if open {
            self.spill();
        }
        self.operands.clear();
        self.asm.bind(self.labels[pc]);
        (self.block, self.paid) = (pc, 0);
        self.leave_at(pc);
        self.cold_paths();
        entries
    }

    /// Instructions until the next block or the first one left out.
    fn block_length(&self, from: usize) -> usize {
        let mut pc = from;
        while let Some(&op) = self.chunk.code.get(pc) {
            if pc > from && self.starts[pc] || !is_supported(self.chunk, op) {
                break;
            }
            pc += 1;
        }
        pc - from
    }

    fn prologue(&mut self) {
        let asm = &mut self.asm;
        let saved = [RBP, RBX, R12, R13, R14, R15];
        for reg in saved {
            asm.push(reg);
        }
        asm.add_imm(RSP, -8);
        asm.mov(RBX, RDI);
        asm.load(R12, RBX, CONTEXT_SP);
        asm.load(R13, RBX, CONTEXT_LOCALS);
        asm.load(R14, RBX, CONTEXT_LEFT);
        asm.load(R15, RBX, CONTEXT_CELLS);
        asm.load(RBP, RBX, CONTEXT_BASE);
        asm.jump_reg(RSI);
        asm.bind(self.switch);
        asm.load(R12, RBX, CONTEXT_SP);
        asm.load(R13, RBX, CONTEXT_LOCALS);
        asm.load(R15, RBX, CONTEXT_CELLS);
        asm.load(RBP, RBX, CONTEXT_BASE);
        asm.cmp_imm(RAX, STOPPED as i32);
        asm.jump_if(Cond::Equal, self.leave);
        asm.jump_reg(RAX);
        asm.bind(self.leave);
        asm.store(RBX, CONTEXT_SP, R12);
        asm.store(RBX, CONTEXT_LEFT, R14);
        asm.add_imm(RSP, 8);
        for reg in saved.into_iter().rev() {
            asm.pop(reg);
        }
        asm.ret();
    }

    // ── Ways out ──

    fn refund(&self, pc: usize) -> i32 {
        (self.block + self.paid).saturating_sub(pc) as i32
    }

    /// To the interpreter, with the operands as they are now. The operands
    /// may only change after the last use.
    fn exit(&mut self) -> Label {
        if let Some(label) = self.exit {
            return label;
        }
        let label = self.asm.label();
        let exit = Cold::Exit { pc: self.pc, refund: self.refund(self.pc), operands: self.operands.clone() };
        self.cold.push((label, exit));
        self.exit = Some(label);
        label
    }

    fn leave_at(&mut self, pc: usize) {
        if self.leaf {
            self.asm.store(RBX, CONTEXT_SP, R12);
            self.asm.mov(RDI, RBX);
            self.asm.call(leaf::failed as *const () as usize);
            self.asm.jump(self.switch);
            return;
        }
        self.asm.imm(RAX, pc as u64);
        self.asm.jump(self.leave);
    }

    /// Where to jump for the block at `target`. `after` is the instruction
    /// behind the jump.
    fn edge(&mut self, target: usize, after: usize) -> Label {
        let (to, refund) = (self.labels[target], self.refund(after));
        if self.operands.is_empty() && refund == 0 {
            return to;
        }
        let label = self.asm.label();
        self.cold.push((label, Cold::Edge { to, refund, operands: self.operands.clone() }));
        label
    }

    fn cold_paths(&mut self) {
        let refund = |asm: &mut Asm, steps: i32| {
            if steps != 0 {
                asm.sub32_imm(R14, -steps);
            }
        };
        let mut at = 0;
        while at < self.cold.len() {
            let label = self.cold[at].0;
            self.asm.bind(label);
            // Paths are only added by instructions, all of which are done.
            match core::mem::replace(&mut self.cold[at].1, Cold::Release { back: label }) {
                Cold::Exit { pc, refund: steps, operands } => {
                    refund(&mut self.asm, steps);
                    self.store_operands(&operands);
                    self.leave_at(pc);
                }
                Cold::Edge { to, refund: steps, operands } => {
                    refund(&mut self.asm, steps);
                    self.store_operands(&operands);
                    self.asm.jump(to);
                }
                Cold::Named { receiver, site, exit, back } => {
                    let (base, disp) = self.place(receiver, RCX);
                    self.asm.lea(RSI, base, disp);
                    self.asm.mov(RDI, RBX);
                    self.asm.imm(RDX, site);
                    let function = if matches!(receiver, Operand::Memory(_)) {
                        get_named_top as *const ()
                    } else {
                        self.asm.mov(RCX, R12);
                        get_named as *const ()
                    };
                    self.checked_call(function, exit);
                    self.asm.jump(back);
                }
                Cold::Global { site, exit, back } => {
                    self.asm.mov(RDI, RBX);
                    self.asm.imm(RSI, site);
                    self.asm.mov(RDX, R12);
                    self.checked_call(load_global as *const (), exit);
                    self.asm.jump(back);
                }
                Cold::Same { left, right, strict, exit, back } => {
                    self.asm.lea(RDI, left.0, left.1);
                    self.asm.lea(RSI, right.0, right.1);
                    self.asm.imm(RDX, strict as u64);
                    self.asm.call(equal as *const () as usize);
                    if !strict {
                        self.asm.cmp32_imm(RAX, 2);
                        self.asm.jump_if(Cond::Equal, exit);
                    }
                    self.asm.jump(back);
                }
                Cold::Element { receiver, key, exit, back } => {
                    let shown = matches!(receiver, Operand::Memory(_));
                    // Above the place of the result.
                    let spare = if shown { 0 } else { 16 };
                    let number = matches!(key, Operand::Number(_) | Operand::Constant { .. });
                    if number {
                        self.store_operand(key, R12, spare);
                    }
                    let (base, disp) = if number { (R12, spare) } else { self.place(key, RCX) };
                    self.asm.lea(RDX, base, disp);
                    let (base, disp) = self.place(receiver, RCX);
                    self.asm.lea(RSI, base, disp);
                    self.asm.mov(RDI, RBX);
                    let function = if matches!(key, Operand::Memory(_)) {
                        get_index_top as *const ()
                    } else if shown {
                        get_index_of as *const ()
                    } else {
                        self.asm.mov(RCX, R12);
                        get_index as *const ()
                    };
                    self.asm.call(function as usize);
                    if let Operand::Number(reg) = key {
                        // The way out needs it once more.
                        self.asm.load_f64(reg, R12, spare + 8);
                    }
                    self.asm.test32(RAX, RAX);
                    self.asm.jump_if(Cond::Equal, exit);
                    self.asm.jump(back);
                }
                Cold::Truth { base, disp, take, back } => {
                    self.asm.lea(RDI, base, disp);
                    let function = if take { truthy_take as *const () } else { truthy as *const () };
                    self.asm.call(function as usize);
                    self.asm.mov32(RCX, RAX);
                    self.asm.jump(back);
                }
                Cold::Release { back } => {
                    let last = self.asm.label();
                    self.asm.cmp32_imm(RAX, BIGINT);
                    self.asm.jump_if(Cond::Equal, last);
                    self.asm.cmp_mem_imm(RDX, self.layout.owners, 1);
                    self.asm.jump_if(Cond::Equal, last);
                    self.asm.dec_mem(RDX, self.layout.owners);
                    self.asm.jump(back);
                    self.asm.bind(last);
                    self.asm.store(RBX, CONTEXT_OLD, RAX);
                    self.asm.store(RBX, CONTEXT_OLD + 8, RDX);
                    self.asm.lea(RDI, RBX, CONTEXT_OLD);
                    self.asm.call(drop_value as *const () as usize);
                    self.asm.jump(back);
                }
            }
            at += 1;
        }
    }

    // ── Operands ──

    /// Address of an operand that is a complete value in memory.
    fn place(&mut self, operand: Operand, scratch: Reg) -> (Reg, i32) {
        match operand {
            Operand::Local(slot) => (R13, i32::from(slot) * 16),
            Operand::SharedLocal(slot) => {
                self.asm.load(scratch, R13, i32::from(slot) * 16 + 8);
                (scratch, self.layout.cell_value)
            }
            Operand::Captured(slot) => {
                self.asm.load(scratch, R15, i32::from(slot) * 8);
                (scratch, self.layout.cell_value)
            }
            Operand::This => {
                self.asm.load(scratch, RBX, CONTEXT_THIS);
                (scratch, 0)
            }
            Operand::Memory(disp) => (R12, disp),
            Operand::Number(_) | Operand::Constant { .. } => unreachable!(),
        }
    }

    fn is_number(&self, operand: Operand) -> bool {
        match operand {
            Operand::Number(_) => true,
            Operand::Constant { tag, .. } => tag == NUMBER,
            Operand::Local(slot) => self.known[slot as usize] == Known::Number,
            _ => false,
        }
    }

    /// One more owner for the value with tag eax and payload rdx.
    fn retain(&mut self) {
        let done = self.asm.label();
        self.asm.cmp32_imm(RAX, STRING);
        self.asm.jump_if(Cond::Below, done);
        self.asm.inc_mem(RDX, self.layout.owners);
        self.asm.bind(done);
    }

    /// Write a copy of a virtual operand to memory without a valid value.
    fn store_operand(&mut self, operand: Operand, base: Reg, disp: i32) {
        match operand {
            Operand::Number(reg) => {
                self.asm.store_imm(base, disp, NUMBER);
                self.asm.store_f64(base, disp + 8, reg);
            }
            Operand::Constant { tag, payload } => {
                self.asm.store_imm(base, disp, tag);
                match i32::try_from(payload) {
                    Ok(small) if tag != STRING => self.asm.store_imm(base, disp + 8, small),
                    _ => {
                        self.asm.imm(RAX, payload);
                        if tag == STRING {
                            self.asm.inc_mem(RAX, self.layout.owners);
                        }
                        self.asm.store(base, disp + 8, RAX);
                    }
                }
            }
            _ => {
                let (from, at) = self.place(operand, RCX);
                self.asm.load(RAX, from, at);
                self.asm.load(RDX, from, at + 8);
                self.retain();
                self.asm.store(base, disp, RAX);
                self.asm.store(base, disp + 8, RDX);
            }
        }
    }

    fn store_operands(&mut self, operands: &[Operand]) {
        for (at, &operand) in operands.iter().enumerate() {
            self.store_operand(operand, R12, at as i32 * 16);
        }
        if !operands.is_empty() {
            self.asm.add_imm(R12, operands.len() as i32 * 16);
        }
    }

    /// Move virtual operands to memory, except for the last ones.
    fn spill_below(&mut self, keep: usize) {
        debug_assert!(self.exit.is_none());
        let count = self.operands.len().saturating_sub(keep);
        let moved: Vec<_> = self.operands.drain(..count).collect();
        self.store_operands(&moved);
        self.in_memory += count as i32;
    }

    fn spill(&mut self) {
        self.spill_below(0);
    }

    /// Helpers may use all registers for numbers.
    fn free_registers(&mut self) {
        if let Some(last) = self.operands.iter().rposition(|operand| matches!(operand, Operand::Number(_))) {
            self.spill_below(self.operands.len() - last - 1);
        }
    }

    /// The operand this far from the top.
    fn peek(&mut self, depth: usize) -> Operand {
        if let Some(at) = self.operands.len().checked_sub(depth + 1) {
            return self.operands[at];
        }
        let below = (depth + 1 - self.operands.len()) as i32;
        if below > self.in_memory {
            let exit = self.exit();
            self.asm.lea(RAX, R12, -16 * below);
            self.asm.alu(CMP, RAX, RBP);
            self.asm.jump_if(Cond::Below, exit);
            self.in_memory = below;
        }
        Operand::Memory(-16 * below)
    }

    /// Forget operands. Values in memory must have been moved or own nothing.
    fn drop_top(&mut self, count: usize) {
        let hidden = count.min(self.operands.len());
        self.operands.truncate(self.operands.len() - hidden);
        let rest = (count - hidden) as i32;
        if rest > 0 {
            self.asm.add_imm(R12, -16 * rest);
            self.in_memory -= rest;
        }
    }

    /// Pass the context and the end of the topmost values, which a helper
    /// takes from memory. They no longer count as operands.
    fn gather(&mut self, count: usize) {
        self.spill();
        if count > 0 {
            self.peek(count - 1);
        }
        self.asm.mov(RDI, RBX);
        self.asm.mov(RSI, R12);
        self.drop_top(count);
    }

    fn push_memory(&mut self) {
        debug_assert!(self.operands.is_empty());
        self.asm.add_imm(R12, 16);
        self.in_memory += 1;
    }

    fn free_number(&mut self) -> Reg {
        let used = |reg: Reg| self.busy.contains(&reg) || self.operands.contains(&Operand::Number(reg));
        // At most ten operands and three temporary registers are in use.
        let reg = (0..NUMBER_REGS).find(|&reg| !used(reg)).unwrap();
        self.busy.push(reg);
        reg
    }

    /// Bring a number into a register, or leave.
    fn number(&mut self, operand: Operand) -> Reg {
        match operand {
            Operand::Number(reg) => reg,
            Operand::Constant { tag: NUMBER, payload } => {
                let reg = self.free_number();
                if payload == 0 {
                    self.asm.xor_f64(reg, reg);
                } else {
                    self.asm.imm(RAX, payload);
                    self.asm.bits_to_f64(reg, RAX);
                }
                reg
            }
            Operand::Constant { .. } => {
                let exit = self.exit();
                self.asm.jump(exit);
                self.free_number()
            }
            _ => {
                let (base, disp) = self.place(operand, RCX);
                if !self.is_number(operand) {
                    let exit = self.exit();
                    self.asm.cmp32_mem_imm(base, disp, NUMBER as i8);
                    self.asm.jump_if(Cond::NotEqual, exit);
                }
                if let Operand::Local(slot) = operand {
                    self.known[slot as usize] = Known::Number;
                }
                let reg = self.free_number();
                self.asm.load_f64(reg, base, disp + 8);
                reg
            }
        }
    }

    /// ToInt32 of a number, or leave.
    fn bits(&mut self, operand: Operand, reg: Reg) {
        if let Operand::Constant { tag: NUMBER, payload } = operand {
            let value = f64::from_bits(payload);
            if value as i32 as f64 == value {
                return self.asm.imm(reg, value as i32 as u32 as u64);
            }
        }
        let number = self.number(operand);
        let exit = self.exit();
        self.asm.f64_to_i64(reg, number);
        // Only the mark for values out of range overflows here.
        self.asm.cmp_imm(reg, 1);
        self.asm.jump_if(Cond::Overflow, exit);
    }

    /// The exact 32-bit integer, or leave.
    fn integer(&mut self, operand: Operand, reg: Reg) {
        let number = self.number(operand);
        let exit = self.exit();
        self.asm.f64_to_i32(reg, number);
        self.asm.i32_to_f64(SPARE, reg);
        self.asm.compare_f64(SPARE, number);
        self.asm.jump_if(Cond::NotEqual, exit);
        self.asm.jump_if(Cond::Parity, exit);
    }

    /// Release the value at the address, which counts as empty afterwards.
    fn release(&mut self, base: Reg, disp: i32) {
        self.asm.load32(RAX, base, disp);
        self.asm.load(RDX, base, disp + 8);
        self.release_loaded();
    }

    fn release_loaded(&mut self) {
        let (cold, back) = (self.asm.label(), self.asm.label());
        self.asm.cmp32_imm(RAX, STRING);
        self.asm.jump_if(Cond::AboveEqual, cold);
        self.asm.bind(back);
        self.cold.push((cold, Cold::Release { back }));
    }

    // ── Conditions ──

    /// The jump that uses up a result, if it follows directly.
    fn following_jump(&self, pc: usize) -> Option<(bool, usize)> {
        if self.starts[pc] {
            return None;
        }
        match *self.chunk.code.get(pc)? {
            Op::JumpIfTrue(offset) => Some((true, jump_target(pc, offset))),
            Op::JumpIfFalse(offset) => Some((false, jump_target(pc, offset))),
            _ => None,
        }
    }

    /// Use up the flags. `cond` tells that the result is true. A comparison
    /// for equality is false for unordered numbers.
    fn decide(&mut self, cond: Cond, unordered: bool, used: usize) -> Flow {
        if let Some((when, target)) = self.following_jump(self.pc + used) {
            let after = self.pc + used + 1;
            let edge = self.edge(target, after);
            if !unordered {
                self.asm.jump_if(if when { cond } else { cond.not() }, edge);
            } else if when == (cond == Cond::Equal) {
                let skip = self.asm.label();
                self.asm.jump_if(Cond::Parity, skip);
                self.asm.jump_if(Cond::Equal, edge);
                self.asm.bind(skip);
            } else {
                self.asm.jump_if(Cond::Parity, edge);
                self.asm.jump_if(Cond::NotEqual, edge);
            }
            return Flow::Next(used + 1);
        }
        // Moving operands changes the flags, so take the result first.
        self.asm.set(cond, RCX);
        if unordered {
            // set() leaves the flags alone.
            self.asm.set(Cond::Parity, RDX);
            if cond == Cond::Equal {
                self.asm.xor32_imm(RDX, 1);
                self.asm.alu32(AND, RCX, RDX);
            } else {
                self.asm.alu32(OR, RCX, RDX);
            }
        }
        self.asm.store_imm(R12, self.operands.len() as i32 * 16, BOOL);
        self.asm.store(R12, self.operands.len() as i32 * 16 + 8, RCX);
        self.exit = None;
        self.spill();
        self.push_memory();
        Flow::Next(used)
    }

    /// Compare numbers in registers and consume two operands.
    fn compare(&mut self, op: Op) -> Flow {
        let (a, b) = (self.peek(1), self.peek(0));
        let (a, b) = (self.number(a), self.number(b));
        self.drop_top(2);
        let (left, right, cond, unordered) = match op {
            Op::Lt => (b, a, Cond::Above, false),
            Op::Le => (b, a, Cond::AboveEqual, false),
            Op::Gt => (a, b, Cond::Above, false),
            Op::Ge => (a, b, Cond::AboveEqual, false),
            Op::Eq | Op::StrictEq => (a, b, Cond::Equal, true),
            _ => (a, b, Cond::NotEqual, true),
        };
        self.asm.compare_f64(left, right);
        self.decide(cond, unordered, 1)
    }

    fn equality(&mut self, op: Op) -> Flow {
        let strict = matches!(op, Op::StrictEq | Op::StrictNe);
        let same = matches!(op, Op::StrictEq | Op::Eq);
        let cond = if same { Cond::Equal } else { Cond::NotEqual };
        let (a, b) = (self.peek(1), self.peek(0));
        if self.is_number(a) && self.is_number(b) {
            return self.compare(op);
        }
        // Comparing a variable with undefined or null needs only its tag.
        let tag_of = |operand| match operand {
            Operand::Constant { tag: tag @ (UNDEFINED | NULL), .. } => Some(tag),
            _ => None,
        };
        let variable = |operand| !matches!(operand, Operand::Number(_) | Operand::Constant { .. } | Operand::Memory(_));
        let pair = tag_of(b).map(|tag| (tag, a)).or_else(|| tag_of(a).map(|tag| (tag, b)));
        // An object that equals null also counts as false, so a jump can look
        // at that first.
        let jumps = self.following_jump(self.pc + 1).is_some();
        if let Some((tag, other)) = pair.filter(|&(_, other)| variable(other) && (strict || jumps)) {
            let (base, disp) = self.place(other, RCX);
            if strict {
                self.drop_top(2);
                self.asm.cmp32_mem_imm(base, disp, tag as i8);
                return self.decide(cond, false, 1);
            }
            // One kind of object equals null.
            let exit = self.exit();
            self.asm.load32(RAX, base, disp);
            self.asm.cmp32_imm(RAX, OBJECT);
            let plain = self.asm.label();
            self.asm.jump_if(Cond::NotEqual, plain);
            self.free_object(base, disp, exit);
            self.asm.bind(plain);
            self.drop_top(2);
            self.asm.sub32_imm(RAX, 1);
            self.asm.cmp32_imm(RAX, 1);
            return self.decide(if same { Cond::BelowEqual } else { Cond::Above }, false, 1);
        }
        self.exit = None;
        // The helper may use the registers of numbers.
        let numbers = [a, b].iter().any(|operand| matches!(operand, Operand::Number(_)));
        self.spill_below(if numbers { 0 } else { 2 });
        let (a, b) = (self.peek(1), self.peek(0));
        let exit = self.exit();
        let left = self.shown(a, RDI, 0);
        let right = self.shown(b, RSI, 16);
        let (slow, other, unequal, back) = (self.asm.label(), self.asm.label(), self.asm.label(), self.asm.label());
        self.cold.push((slow, Cold::Same { left, right, strict, exit, back }));
        self.asm.load32(RAX, left.0, left.1);
        self.asm.load32(RDX, right.0, right.1);
        self.asm.alu(CMP, RAX, RDX);
        self.asm.jump_if(Cond::NotEqual, if strict { other } else { slow });
        self.asm.load(RDX, left.0, left.1 + 8);
        self.asm.alu_mem(CMP, RDX, right.0, right.1 + 8);
        self.asm.jump_if(Cond::NotEqual, unequal);
        // Not a number is not equal to itself.
        self.asm.cmp32_imm(RAX, NUMBER);
        self.asm.jump_if(Cond::Equal, slow);
        self.asm.imm(RAX, 1);
        self.asm.jump(back);
        self.asm.bind(unequal);
        // Objects, arrays and functions are their address.
        self.asm.sub32_imm(RAX, OBJECT);
        self.asm.cmp32_imm(RAX, FUNCTION - OBJECT);
        self.asm.jump_if(Cond::Above, slow);
        self.asm.bind(other);
        self.asm.imm(RAX, 0);
        self.asm.bind(back);
        let mut owned = 0;
        for operand in [a, b] {
            if let Operand::Memory(disp) = operand {
                if owned == 0 {
                    self.asm.store(R12, 32, RAX);
                }
                owned += 16;
                self.release(R12, disp);
            }
        }
        self.drop_top(2);
        if owned > 0 {
            self.asm.cmp32_mem_imm(R12, 32 + owned, 1);
        } else {
            self.asm.cmp32_imm(RAX, 1);
        }
        self.decide(cond, false, 1)
    }

    /// Address of an operand for reading only. Constants are written above
    /// the operand stack without becoming an owner.
    fn shown(&mut self, operand: Operand, scratch: Reg, spare: i32) -> (Reg, i32) {
        let Operand::Constant { tag, payload } = operand else { return self.place(operand, scratch) };
        self.asm.imm(RAX, payload);
        self.asm.store_imm(R12, spare, tag);
        self.asm.store(R12, spare + 8, RAX);
        (R12, spare)
    }

    /// Leave if the object at the address counts as false. Keeps eax.
    fn free_object(&mut self, base: Reg, disp: i32, exit: Label) {
        if self.operands.iter().any(|operand| matches!(operand, Operand::Number(_))) {
            // Rare enough to leave numbers in registers to the interpreter.
            self.asm.jump(exit);
            return;
        }
        self.asm.lea(RDI, base, disp);
        self.asm.call(truthy as *const () as usize);
        self.asm.test32(RAX, RAX);
        self.asm.jump_if(Cond::Equal, exit);
        self.asm.imm(RAX, OBJECT as u64);
    }

    /// Set the flags so that "not equal" means true. Returns the answer if
    /// it is already known.
    fn truth(&mut self, operand: Operand, take: bool) -> Option<bool> {
        match operand {
            Operand::Number(reg) => {
                self.asm.xor_f64(SPARE, SPARE);
                self.asm.compare_f64(reg, SPARE);
                None
            }
            Operand::Constant { tag: NUMBER, payload } => {
                let value = f64::from_bits(payload);
                Some(value != 0.0 && !value.is_nan())
            }
            // SAFETY: the function keeps its constant strings.
            Operand::Constant { tag: STRING, payload } => Some(unsafe {
                let text = &*(&payload as *const u64 as *const JsStr);
                !text.is_empty()
            }),
            Operand::Constant { payload, .. } => Some(payload != 0),
            _ => {
                let (base, disp) = self.place(operand, RSI);
                let (cold, test, back) = (self.asm.label(), self.asm.label(), self.asm.label());
                self.asm.load32(RAX, base, disp);
                self.asm.load_byte(RCX, base, disp + 8);
                self.asm.cmp32_imm(RAX, BOOL);
                self.asm.jump_if(Cond::Equal, test);
                self.asm.jump_if(Cond::Above, cold);
                self.asm.alu32(XOR, RCX, RCX);
                self.asm.bind(test);
                self.asm.bind(back);
                self.asm.test32(RCX, RCX);
                self.cold.push((cold, Cold::Truth { base, disp, take, back }));
                None
            }
        }
    }

    /// Branch on the top operand. `used` counts the instructions including
    /// the jump. With `keep` the operand stays.
    fn branch(&mut self, when: bool, target: usize, used: usize, keep: bool) -> Flow {
        self.free_unless_number();
        let mut operand = self.peek(0);
        let in_memory = matches!(operand, Operand::Memory(_));
        if !keep {
            self.drop_top(1);
            if in_memory {
                operand = Operand::Memory(0);
            }
        }
        let after = self.pc + used;
        match self.truth(operand, in_memory && !keep) {
            Some(answer) if answer == when => {
                self.exit = None;
                self.spill();
                // What follows is dead until the next block, but harmless.
                let edge = self.edge(target, after);
                self.asm.jump(edge);
                Flow::Next(used)
            }
            Some(_) => Flow::Next(used),
            None => {
                let edge = self.edge(target, after);
                self.asm.jump_if(if when { Cond::NotEqual } else { Cond::Equal }, edge);
                Flow::Next(used)
            }
        }
    }

    /// Helpers on rare paths need registers, unless a number is tested.
    fn free_unless_number(&mut self) {
        if !matches!(self.operands.last(), Some(Operand::Number(_) | Operand::Constant { .. })) {
            self.free_registers();
        }
    }

    // ── Variables ──

    /// Push a variable. It must be initialized and no large integer.
    fn load(&mut self, operand: Operand) -> Flow {
        if let Operand::Local(slot) = operand {
            let known = self.known[slot as usize];
            if known == Known::Number || known == Known::Present {
                self.operands.push(operand);
                return Flow::Next(1);
            }
        }
        let exit = self.exit();
        let (base, disp) = self.place(operand, RCX);
        if operand == Operand::This {
            self.asm.test(base, base);
            self.asm.jump_if(Cond::Equal, exit);
        }
        self.asm.load32(RAX, base, disp);
        self.asm.sub32_imm(RAX, 1);
        self.asm.cmp32_imm(RAX, FUNCTION);
        self.asm.jump_if(Cond::AboveEqual, exit);
        if let Operand::Local(slot) = operand {
            self.known[slot as usize] = Known::Present;
        }
        self.operands.push(operand);
        Flow::Next(1)
    }

    fn local(&self, slot: u16) -> Option<Operand> {
        let shared = self.chunk.captured_locals.get(slot as usize) == Some(&true);
        (slot < self.chunk.local_count).then_some(if shared { Operand::SharedLocal(slot) } else { Operand::Local(slot) })
    }

    fn pops_next(&self) -> bool {
        matches!(self.chunk.code.get(self.pc + 1), Some(Op::Pop)) && !self.starts[self.pc + 1]
    }

    fn store_shared(&mut self, target: Operand, initialize: bool) -> Flow {
        let discard = self.pops_next();
        self.spill();
        self.peek(0);
        let exit = self.exit();
        match target {
            Operand::SharedLocal(slot) => self.asm.lea(RDI, R13, i32::from(slot) * 16 + 8),
            Operand::Captured(slot) => self.asm.lea(RDI, R15, i32::from(slot) * 8),
            _ => unreachable!(),
        }
        self.asm.lea(RSI, R12, -16);
        self.asm.imm(RDX, u64::from(!discard) | u64::from(initialize) << 1);
        self.asm.call(store_cell as *const () as usize);
        self.asm.test32(RAX, RAX);
        self.asm.jump_if(Cond::Equal, exit);
        if discard {
            self.drop_top(1);
        }
        Flow::Next(1 + usize::from(discard))
    }

    fn store_local(&mut self, slot: u16, initialize: bool) -> Flow {
        let discard = self.pops_next();
        let used = 1 + usize::from(discard);
        let mut known = self.known[slot as usize];
        let target = Operand::Local(slot);
        if self.operands.last() == Some(&target) && known != Known::Nothing {
            if discard {
                self.operands.pop();
            }
            return Flow::Next(used);
        }
        let others = self.operands.len().saturating_sub(1);
        if self.operands[..others].contains(&target) {
            self.spill();
        } else if known != Known::Number {
            // Releasing the old value may call a helper.
            if discard {
                let top = usize::from(!self.operands.is_empty());
                if self.operands[..others].iter().any(|operand| matches!(operand, Operand::Number(_))) {
                    self.spill_below(top);
                }
            } else {
                self.free_registers();
            }
        }
        let value = self.peek(0);
        let (base, disp) = (R13, i32::from(slot) * 16);
        if known == Known::Nothing {
            let exit = self.exit();
            if initialize {
                self.asm.cmp32_mem_imm(base, disp, self.layout.cell_tag);
                self.asm.jump_if(Cond::Equal, exit);
            } else {
                self.asm.load32(RAX, base, disp);
                self.asm.sub32_imm(RAX, 1);
                self.asm.cmp32_imm(RAX, BIGINT);
                self.asm.jump_if(Cond::AboveEqual, exit);
            }
            known = Known::Present;
        }
        let release = known != Known::Number;
        if release {
            self.asm.load32(R8, base, disp);
            self.asm.load(R9, base, disp + 8);
        }
        let number = self.is_number(value);
        match value {
            Operand::Memory(at) => {
                self.asm.load(RAX, R12, at);
                self.asm.load(RDX, R12, at + 8);
                if !discard {
                    // A large integer has a single owner.
                    self.asm.cmp32_imm(RAX, BIGINT);
                    let exit = self.exit();
                    self.asm.jump_if(Cond::Equal, exit);
                    self.retain();
                }
                self.asm.store(base, disp, RAX);
                self.asm.store(base, disp + 8, RDX);
            }
            Operand::Number(reg) if !release => self.asm.store_f64(base, disp + 8, reg),
            _ => self.store_operand(value, base, disp),
        }
        if discard {
            self.drop_top(1);
        }
        if release {
            self.asm.mov32(RAX, R8);
            self.asm.mov(RDX, R9);
            self.release_loaded();
        }
        // A large integer in memory is present, but may not be loaded.
        self.known[slot as usize] = match value {
            _ if number => Known::Number,
            Operand::Memory(_) => Known::Nothing,
            _ => Known::Present,
        };
        Flow::Next(used)
    }

    fn update_local(&mut self, slot: u16, increment: bool, postfix: bool) -> Option<Flow> {
        let tail = 3 + usize::from(postfix);
        if (1..tail).any(|at| self.starts[self.pc + at]) {
            return None;
        }
        let after = self.pc + tail;
        let discard = matches!(self.chunk.code.get(after), Some(Op::Pop)) && !self.starts[after];
        let target = self.local(slot)?;
        if let Operand::SharedLocal(_) = target {
            self.spill();
            let exit = self.exit();
            self.asm.lea(RDI, R13, i32::from(slot) * 16 + 8);
            self.asm.mov(RSI, R12);
            self.asm.imm(RDX, increment as u64);
            self.asm.imm(RCX, postfix as u64);
            self.checked_call(update_cell as *const (), exit);
            if !discard {
                self.push_memory();
            }
            return Some(Flow::Next(tail + usize::from(discard)));
        }
        if self.operands.contains(&target) {
            self.spill();
        }
        let old = self.number(target);
        let new = self.free_number();
        self.asm.imm(RAX, 1f64.to_bits());
        self.asm.bits_to_f64(SPARE, RAX);
        self.asm.mov_f64(new, old);
        self.asm.math(if increment { ADDSD } else { SUBSD }, new, SPARE);
        self.asm.store_f64(R13, i32::from(slot) * 16 + 8, new);
        if discard {
            return Some(Flow::Next(tail + 1));
        }
        self.operands.push(Operand::Number(if postfix { old } else { new }));
        Some(Flow::Next(tail))
    }

    /// Add to the number on top, and leave the old one below the operands
    /// that say where it came from.
    fn update(&mut self, increment: bool, postfix: Option<u8>) -> Flow {
        let below = usize::from(postfix.unwrap_or(0));
        let hidden = below == 0 || self.operands.len() > below;
        if !hidden {
            self.spill();
        }
        self.peek(below);
        let operand = self.peek(0);
        let old = self.number(operand);
        let new = self.free_number();
        self.asm.imm(RAX, 1f64.to_bits());
        self.asm.bits_to_f64(SPARE, RAX);
        self.asm.mov_f64(new, old);
        self.asm.math(if increment { ADDSD } else { SUBSD }, new, SPARE);
        self.drop_top(1);
        if postfix.is_some() && hidden {
            self.operands.insert(self.operands.len() - below, Operand::Number(old));
        } else if postfix.is_some() {
            for at in 1..=below as i32 {
                self.asm.load(RAX, R12, -16 * at);
                self.asm.load(RDX, R12, -16 * at + 8);
                self.asm.store(R12, -16 * at + 16, RAX);
                self.asm.store(R12, -16 * at + 24, RDX);
            }
            let place = -16 * below as i32;
            self.asm.store_imm(R12, place, NUMBER);
            self.asm.store_f64(R12, place + 8, old);
            self.push_memory();
        }
        self.operands.push(Operand::Number(new));
        Flow::Next(1)
    }

    /// Take the value out of a variable whose block starts again.
    fn reset_local(&mut self, slot: u16) {
        let (base, disp) = (R13, i32::from(slot) * 16);
        if self.operands.contains(&Operand::Local(slot)) {
            self.spill();
        }
        if self.known[slot as usize] != Known::Number {
            self.free_registers();
            let exit = self.exit();
            self.asm.load(RAX, base, disp);
            self.asm.cmp32_imm(RAX, BIGINT);
            self.asm.jump_if(Cond::Equal, exit);
            self.asm.load(RDX, base, disp + 8);
            self.asm.store_imm(base, disp, EMPTY);
            self.release_loaded();
        } else {
            self.asm.store_imm(base, disp, EMPTY);
        }
        self.known[slot as usize] = Known::Nothing;
    }

    // ── Properties ──

    fn site(&mut self, constant: u16) -> Option<u64> {
        let Constant::String(key) = self.chunk.constants.get(constant as usize)? else { return None };
        debug_assert!(self.sites.len() < self.sites.capacity());
        self.sites.push(Site::new(key.clone()));
        Some(self.sites.last().unwrap() as *const Site as u64)
    }

    /// Leave unless the helper was successful.
    fn checked_call(&mut self, function: *const (), exit: Label) {
        self.asm.call(function as usize);
        self.asm.test32(RAX, RAX);
        self.asm.jump_if(Cond::Equal, exit);
    }

    fn get_named(&mut self, key: u16) -> Option<Flow> {
        let site = self.site(key)?;
        let variable = match self.operands.last() {
            Some(&(Operand::Local(_) | Operand::SharedLocal(_) | Operand::Captured(_) | Operand::This)) => true,
            _ => false,
        };
        self.spill_below(usize::from(variable));
        let receiver = self.peek(0);
        let exit = self.exit();
        let (slow, back) = (self.asm.label(), self.asm.label());
        self.cold.push((slow, Cold::Named { receiver, site, exit, back }));
        // Read the property directly if the receiver has it where the last
        // one had it. Names are compared by their address.
        let table = self.layout.table;
        let fields = self.layout.object;
        let (base, disp) = self.place(receiver, RCX);
        let to = if variable { 0 } else { -16 };
        let is_length =
            matches!(self.chunk.constants.get(key as usize), Some(Constant::String(name)) if name == "length");
        if is_length {
            let other = self.asm.label();
            self.asm.cmp32_mem_imm(base, disp, ARRAY as i8);
            self.asm.jump_if(Cond::NotEqual, other);
            self.asm.load(RDX, base, disp + 8);
            self.ordinary_array(slow);
            if !variable {
                self.asm.cmp_mem_imm(RDX, self.layout.owners, 1);
                self.asm.jump_if(Cond::Equal, slow);
                self.asm.dec_mem(RDX, self.layout.owners);
            }
            self.asm.load(RAX, RDX, self.layout.array + core::mem::offset_of!(JsArray, length) as i32);
            self.asm.i64_to_f64(SPARE, RAX);
            self.asm.store_imm(R12, to, NUMBER);
            self.asm.store_f64(R12, to + 8, SPARE);
            self.asm.jump(back);
            self.asm.bind(other);
        }
        self.asm.cmp32_mem_imm(base, disp, OBJECT as i8);
        self.asm.jump_if(Cond::NotEqual, slow);
        self.asm.load(RDX, base, disp + 8);
        if !variable {
            // Its last owner has to release the object.
            self.asm.cmp_mem_imm(RDX, self.layout.owners, 1);
            self.asm.jump_if(Cond::Equal, slow);
        }
        if is_length {
            self.asm.cmp_mem_imm(RDX, fields + PRIMITIVE as i32, 0);
            self.asm.jump_if(Cond::NotEqual, slow);
        }
        self.own_property(site, slow);
        if !variable {
            self.asm.dec_mem(RDX, self.layout.owners);
        }
        self.asm.load(RDX, RCX, table.value + VALUE as i32 + 8);
        self.retain();
        self.asm.store(R12, to, RAX);
        self.asm.store(R12, to + 8, RDX);
        self.asm.bind(back);
        if variable {
            self.operands.clear();
            self.push_memory();
        }
        Some(Flow::Next(1))
    }

    /// Find the property of the object at rdx where the site last had it.
    /// Leaves its entry in rcx and the first half of the value in rax.
    fn own_property(&mut self, site: u64, slow: Label) {
        let table = self.layout.table;
        let properties = self.layout.object + PROPERTIES as i32;
        self.asm.imm(RSI, site);
        self.asm.load(RAX, RSI, SITE_SLOT);
        self.asm.alu_mem(CMP, RAX, RDX, properties + table.count);
        self.asm.jump_if(Cond::AboveEqual, slow);
        self.asm.load(RCX, RDX, properties + table.entries);
        self.asm.alu_mem(ADD, RCX, RSI, SITE_DISTANCE);
        self.asm.load(RAX, RSI, SITE_SEEN);
        self.asm.alu_mem(CMP, RAX, RCX, table.key);
        self.asm.jump_if(Cond::NotEqual, slow);
        self.asm.cmp_mem_imm(RCX, table.value + ACCESSORS as i32, 0);
        self.asm.jump_if(Cond::NotEqual, slow);
        self.asm.load(RAX, RCX, table.value + VALUE as i32);
        // These are copied and not shared.
        self.asm.cmp32_imm(RAX, BIGINT);
        self.asm.jump_if(Cond::Equal, slow);
    }

    /// Go on if the array at rdx has only elements and a length. Other
    /// properties may be accessors for an index.
    fn ordinary_array(&mut self, slow: Label) {
        let array = self.layout.array;
        let properties = array + core::mem::offset_of!(JsArray, properties) as i32;
        self.asm.cmp_mem_imm(RDX, properties + self.layout.table.count, 0);
        self.asm.jump_if(Cond::NotEqual, slow);
        self.asm.cmp_mem_imm(RDX, array + core::mem::offset_of!(JsArray, prototype) as i32, 0);
        self.asm.jump_if(Cond::NotEqual, slow);
    }

    fn get_computed(&mut self) -> Flow {
        let variable = |operand: &Operand| {
            matches!(operand, Operand::Local(_) | Operand::SharedLocal(_) | Operand::Captured(_) | Operand::This)
        };
        let fixed = |operand: &Operand| match *operand {
            Operand::Constant { tag: NUMBER, payload } => {
                let value = f64::from_bits(payload);
                (value >= 0.0 && value as i32 as f64 == value).then_some(value as i32)
            }
            _ => None,
        };
        let hidden = match &self.operands[..] {
            [.., key] if !variable(key) && fixed(key).is_none() && !matches!(key, Operand::Number(_)) => 0,
            [.., receiver, _] if variable(receiver) => 2,
            [_, ..] => 1,
            [] => 0,
        };
        self.spill_below(hidden);
        let (receiver, key) = (self.peek(1), self.peek(0));
        let exit = self.exit();
        let (slow, back) = (self.asm.label(), self.asm.label());
        self.cold.push((slow, Cold::Element { receiver, key, exit, back }));
        let (base, disp) = self.place(receiver, RCX);
        self.asm.cmp32_mem_imm(base, disp, ARRAY as i8);
        self.asm.jump_if(Cond::NotEqual, slow);
        self.asm.load(RDX, base, disp + 8);
        self.ordinary_array(slow);
        if hidden != 2 {
            // Its last owner has to release the array.
            self.asm.cmp_mem_imm(RDX, self.layout.owners, 1);
            self.asm.jump_if(Cond::Equal, slow);
        }
        if let Some(index) = fixed(&key) {
            self.asm.imm(RAX, index as u64);
        } else {
            let number = match key {
                Operand::Number(reg) => reg,
                _ => {
                    let (base, disp) = self.place(key, RCX);
                    if !self.is_number(key) {
                        self.asm.cmp32_mem_imm(base, disp, NUMBER as i8);
                        self.asm.jump_if(Cond::NotEqual, slow);
                    }
                    self.asm.load_f64(NUMBER_REGS, base, disp + 8);
                    NUMBER_REGS
                }
            };
            self.asm.f64_to_i64(RAX, number);
            self.asm.i64_to_f64(SPARE, RAX);
            self.asm.compare_f64(SPARE, number);
            self.asm.jump_if(Cond::NotEqual, slow);
            self.asm.jump_if(Cond::Parity, slow);
        }
        // The entry at this place belongs to the index if the first one
        // belongs to index zero, which the entry itself tells.
        let elements = self.layout.elements;
        let fields = self.layout.array + core::mem::offset_of!(JsArray, elements) as i32;
        self.asm.load(RCX, RDX, fields + elements.capacity);
        self.asm.test(RCX, RCX);
        self.asm.jump_if(Cond::Sign, slow);
        self.asm.alu_mem(CMP, RAX, RDX, fields + elements.count);
        self.asm.jump_if(Cond::AboveEqual, slow);
        self.asm.load(RSI, RDX, fields + elements.head);
        self.asm.alu(ADD, RSI, RAX);
        let straight = self.asm.label();
        self.asm.alu(CMP, RSI, RCX);
        self.asm.jump_if(Cond::Below, straight);
        self.asm.alu(SUB, RSI, RCX);
        self.asm.bind(straight);
        // Entries have 24 bytes.
        self.asm.mov(RCX, RSI);
        self.asm.alu(ADD, RCX, RSI);
        self.asm.alu(ADD, RCX, RSI);
        self.asm.shift_left(RCX, 3);
        self.asm.alu_mem(ADD, RCX, RDX, fields + elements.entries);
        self.asm.alu_mem(CMP, RAX, RCX, elements.index);
        self.asm.jump_if(Cond::NotEqual, slow);
        self.asm.load(RAX, RCX, elements.value);
        self.asm.cmp32_imm(RAX, BIGINT);
        self.asm.jump_if(Cond::Equal, slow);
        if hidden != 2 {
            self.asm.dec_mem(RDX, self.layout.owners);
        }
        self.asm.load(RDX, RCX, elements.value + 8);
        self.retain();
        let to = 16 * (hidden as i32 - 2);
        self.asm.store(R12, to, RAX);
        self.asm.store(R12, to + 8, RDX);
        self.asm.bind(back);
        match hidden {
            2 => {
                self.operands.clear();
                self.push_memory();
            }
            1 => self.operands.clear(),
            _ => self.drop_top(1),
        }
        Flow::Next(1)
    }

    fn set_named(&mut self, key: u16) -> Option<Flow> {
        let site = self.site(key)?;
        let discard = self.pops_next();
        self.spill();
        self.peek(1);
        let exit = self.exit();
        self.asm.lea(RDI, R12, -32);
        self.asm.imm(RSI, site);
        self.asm.imm(RDX, u64::from(!discard));
        self.checked_call(set_named as *const (), exit);
        self.drop_top(1 + usize::from(discard));
        Some(Flow::Next(1 + usize::from(discard)))
    }

    fn set_computed(&mut self) -> Flow {
        let discard = self.pops_next();
        self.spill();
        self.peek(2);
        let exit = self.exit();
        self.asm.mov(RDI, RBX);
        self.asm.lea(RSI, R12, -48);
        self.asm.imm(RDX, u64::from(!discard));
        self.checked_call(set_index as *const (), exit);
        self.drop_top(2 + usize::from(discard));
        Flow::Next(1 + usize::from(discard))
    }

    // ── Instructions ──

    fn constant(&mut self, tag: i32, payload: u64) -> Flow {
        self.operands.push(Operand::Constant { tag, payload });
        Flow::Next(1)
    }

    fn arithmetic(&mut self, op: u8) -> Flow {
        let (a, b) = (self.peek(1), self.peek(0));
        let (a, b) = (self.number(a), self.number(b));
        let result = self.free_number();
        self.drop_top(2);
        self.asm.mov_f64(result, a);
        self.asm.math(op, result, b);
        self.operands.push(Operand::Number(result));
        Flow::Next(1)
    }

    fn bitwise(&mut self, op: Op) -> Flow {
        let (a, b) = (self.peek(1), self.peek(0));
        self.bits(a, RSI);
        self.bits(b, RDX);
        let result = self.free_number();
        self.drop_top(2);
        match op {
            Op::BitAnd => self.asm.alu32(AND, RSI, RDX),
            Op::BitOr => self.asm.alu32(OR, RSI, RDX),
            Op::BitXor => self.asm.alu32(XOR, RSI, RDX),
            _ => {
                self.asm.mov32(RCX, RDX);
                self.asm.shift32(match op { Op::Shl => 4, Op::UShr => 5, _ => 7 }, RSI);
            }
        }
        // Clear the target first, the conversion keeps its upper half.
        self.asm.xor_f64(result, result);
        if matches!(op, Op::UShr) {
            self.asm.mov32(RSI, RSI);
            self.asm.i64_to_f64(result, RSI);
        } else {
            self.asm.i32_to_f64(result, RSI);
        }
        self.operands.push(Operand::Number(result));
        Flow::Next(1)
    }

    /// Remainder of integers without a negative dividend.
    fn remainder(&mut self) -> Flow {
        let (a, b) = (self.peek(1), self.peek(0));
        let a = self.number(a);
        self.integer(Operand::Number(a), RSI);
        self.integer(b, RCX);
        let exit = self.exit();
        // The sign of the number also tells minus zero apart.
        self.asm.f64_to_bits(RAX, a);
        self.asm.test(RAX, RAX);
        self.asm.jump_if(Cond::Sign, exit);
        self.asm.test32(RCX, RCX);
        self.asm.jump_if(Cond::Equal, exit);
        self.asm.jump_if(Cond::Sign, exit);
        self.asm.mov32(RAX, RSI);
        self.asm.idiv32(RCX);
        let result = self.free_number();
        self.drop_top(2);
        self.asm.xor_f64(result, result);
        self.asm.i32_to_f64(result, RDX);
        self.operands.push(Operand::Number(result));
        Flow::Next(1)
    }

    /// End the block and let the interpreter continue here.
    fn interpret(&mut self) -> Flow {
        self.exit = None;
        self.spill();
        let refund = self.refund(self.pc);
        if refund != 0 {
            self.asm.sub32_imm(R14, -refund);
        }
        self.leave_at(self.pc);
        // Instructions that follow in the same block are not reached.
        Flow::Ends
    }

    /// Exchange the frame. All operands have to be in memory for it.
    fn transfer(&mut self, op: Op) -> Flow {
        self.exit = None;
        self.spill();
        debug_assert_eq!(self.refund(self.pc), 0);
        self.asm.store(RBX, CONTEXT_SP, R12);
        self.asm.mov(RDI, RBX);
        let call = match op {
            Op::Call(count) => Some((count, 0)),
            Op::CallMethod(count) => Some((count, 1)),
            Op::New(count) => Some((count, 0)),
            _ => None,
        };
        if let Some((count, method)) = call {
            self.asm.sub32_imm(R14, 1);
            self.asm.imm(RSI, count as u64);
            self.asm.imm(RDX, method);
            let next = self.pc + 1;
            self.asm.imm(RCX, next as u64);
            // Not if the interpreter has to go on anyway.
            if self.block_length(next) > 0 || self.chunk.code.get(next).is_some_and(|&op| is_transfer(op)) {
                self.asm.address_r8(self.labels[next]);
            } else {
                self.asm.imm(R8, 0);
            }
            self.asm.imm(R9, self.depth as u64);
            let function = if matches!(op, Op::New(_)) { new_script } else { call_script };
            self.asm.call(function as *const () as usize);
        } else if self.leaf {
            self.asm.call(leaf::done as *const () as usize);
        } else {
            self.asm.call(return_script as *const () as usize);
            let exit = self.exit();
            self.asm.test(RAX, RAX);
            self.asm.jump_if(Cond::Equal, exit);
        }
        self.asm.jump(self.switch);
        Flow::Ends
    }

    fn instruction(&mut self, op: Op) -> Flow {
        if is_transfer(op) {
            return self.transfer(op);
        }
        if !is_supported(self.chunk, op) {
            return self.interpret();
        }
        if self.operands.len() >= 10 {
            self.spill_below(3);
        }
        match self.supported(op) {
            Some(flow) => flow,
            None => self.interpret(),
        }
    }

    fn supported(&mut self, op: Op) -> Option<Flow> {
        Some(match op {
            Op::Nop => Flow::Next(1),
            Op::LoadConst(index) => match self.chunk.constants.get(index as usize)? {
                Constant::Number(number) => self.constant(NUMBER, number.to_bits()),
                Constant::String(text) => {
                    // SAFETY: a string is one pointer, see `Layout::probe`.
                    let at = unsafe { core::ptr::read(text as *const JsStr as *const u64) };
                    self.constant(STRING, at)
                }
                _ => return None,
            },
            Op::LoadUndefined => self.constant(UNDEFINED, 0),
            Op::LoadNull => self.constant(NULL, 0),
            Op::LoadTrue => self.constant(BOOL, 1),
            Op::LoadFalse => self.constant(BOOL, 0),
            Op::LoadThis => self.load(Operand::This),
            Op::LoadLocal(slot) => {
                let local = self.local(slot)?;
                self.load(local)
            }
            Op::LoadUpvalue(slot) => self.load(Operand::Captured(slot)),
            Op::InitLocal(slot) | Op::StoreLocal(slot) => {
                let initialize = matches!(op, Op::InitLocal(_));
                match self.local(slot)? {
                    shared @ Operand::SharedLocal(_) => self.store_shared(shared, initialize),
                    _ => self.store_local(slot, initialize),
                }
            }
            Op::StoreUpvalue(slot) => {
                self.store_shared(Operand::Captured(slot), false)
            }
            Op::LoadUpdateLocal { slot, increment, postfix } => {
                self.update_local(slot, increment, postfix)?
            }
            Op::LoadGlobal(name) => {
                let site = self.site(name)?;
                self.spill();
                let exit = self.exit();
                let (slow, back) = (self.asm.label(), self.asm.label());
                self.cold.push((slow, Cold::Global { site, exit, back }));
                if self.sites.last().unwrap().of_window {
                    self.asm.load(RDX, RBX, CONTEXT_WINDOW);
                    self.asm.test(RDX, RDX);
                    self.asm.jump_if(Cond::Equal, slow);
                    self.own_property(site, slow);
                    self.asm.load(RDX, RCX, self.layout.table.value + VALUE as i32 + 8);
                    self.retain();
                    self.asm.store(R12, 0, RAX);
                    self.asm.store(R12, 8, RDX);
                } else {
                    self.asm.jump(slow);
                }
                self.asm.bind(back);
                self.push_memory();
                Flow::Next(1)
            }
            Op::Pop => {
                if self.operands.pop().is_none() {
                    self.peek(0);
                    self.drop_top(1);
                    self.release(R12, 0);
                }
                Flow::Next(1)
            }
            Op::Dup => {
                if let Some((when, target)) = self.following_jump(self.pc + 1) {
                    return Some(self.branch(when, target, 2, true));
                }
                match self.peek(0) {
                    Operand::Memory(at) => {
                        let exit = self.exit();
                        self.asm.load(RAX, R12, at);
                        self.asm.load(RDX, R12, at + 8);
                        self.asm.cmp32_imm(RAX, BIGINT);
                        self.asm.jump_if(Cond::Equal, exit);
                        self.retain();
                        self.asm.store(R12, 0, RAX);
                        self.asm.store(R12, 8, RDX);
                        self.push_memory();
                    }
                    operand => self.operands.push(operand),
                }
                Flow::Next(1)
            }
            Op::DupPair => {
                if self.operands.len() < 2 {
                    self.spill();
                    self.peek(1);
                    let exit = self.exit();
                    for at in [-32, -16] {
                        self.asm.cmp32_mem_imm(R12, at, BIGINT as i8);
                        self.asm.jump_if(Cond::Equal, exit);
                    }
                    for at in [0, 16] {
                        self.asm.load(RAX, R12, at - 32);
                        self.asm.load(RDX, R12, at - 24);
                        self.retain();
                        self.asm.store(R12, at, RAX);
                        self.asm.store(R12, at + 8, RDX);
                    }
                    self.push_memory();
                    self.push_memory();
                } else {
                    let len = self.operands.len();
                    self.operands.extend_from_within(len - 2..);
                }
                Flow::Next(1)
            }
            Op::Add => {
                let text = |operand| matches!(operand, Operand::Constant { tag: STRING, .. });
                if text(self.peek(0)) || text(self.peek(1)) || self.chunk.native.met_text(self.pc) {
                    self.exit = None;
                    self.spill();
                    self.peek(1);
                    let exit = self.exit();
                    self.asm.lea(RDI, R12, -32);
                    self.checked_call(join as *const (), exit);
                    self.drop_top(1);
                    return Some(Flow::Next(1));
                }
                self.arithmetic(ADDSD)
            }
            Op::Update { increment, postfix } => self.update(increment, postfix),
            Op::CloneLocal(slot) | Op::ResetLocal(slot) => {
                if let Operand::SharedLocal(_) = self.local(slot)? {
                    self.spill();
                    self.asm.lea(RDI, R13, i32::from(slot) * 16 + 8);
                    self.asm.imm(RSI, u64::from(matches!(op, Op::ResetLocal(_))));
                    self.asm.call(renew_cell as *const () as usize);
                } else if matches!(op, Op::ResetLocal(_)) {
                    self.reset_local(slot);
                }
                Flow::Next(1)
            }
            Op::Pos if self.chunk.native.met_text(self.pc) => {
                self.spill();
                self.peek(0);
                let exit = self.exit();
                self.asm.lea(RDI, R12, -16);
                self.checked_call(to_number as *const (), exit);
                Flow::Next(1)
            }
            Op::InstanceOf => {
                self.exit = None;
                self.spill();
                self.peek(1);
                let exit = self.exit();
                self.asm.mov(RDI, RBX);
                self.asm.lea(RSI, R12, -32);
                self.checked_call(instance_of as *const (), exit);
                self.drop_top(1);
                Flow::Next(1)
            }
            Op::RequireObjectCoercible => {
                self.exit = None;
                self.spill();
                self.peek(0);
                let exit = self.exit();
                for tag in [NULL, UNDEFINED] {
                    self.asm.cmp32_mem_imm(R12, -16, tag as i8);
                    self.asm.jump_if(Cond::Equal, exit);
                }
                Flow::Next(1)
            }
            Op::IterNext => {
                self.exit = None;
                self.spill();
                self.peek(0);
                let exit = self.exit();
                self.asm.mov(RDI, R12);
                self.checked_call(next_value as *const (), exit);
                self.push_memory();
                self.push_memory();
                Flow::Next(1)
            }
            Op::TryCatch(catch, _) => {
                self.spill();
                self.asm.mov(RDI, RBX);
                self.asm.mov(RSI, R12);
                self.asm.imm(RDX, jump_target(self.pc, catch) as u64);
                self.asm.call(enter_try as *const () as usize);
                Flow::Next(1)
            }
            Op::TryEnd => {
                self.free_registers();
                self.asm.mov(RDI, RBX);
                self.asm.call(leave_try as *const () as usize);
                Flow::Next(1)
            }
            Op::Pos => {
                let operand = self.peek(0);
                let number = self.number(operand);
                self.drop_top(1);
                self.operands.push(Operand::Number(number));
                Flow::Next(1)
            }
            Op::ForInNext => {
                self.spill();
                self.peek(0);
                self.asm.mov(RDI, R12);
                self.asm.call(next_key as *const () as usize);
                self.push_memory();
                self.push_memory();
                Flow::Next(1)
            }
            Op::Void => {
                if self.operands.pop().is_none() {
                    self.peek(0);
                    self.drop_top(1);
                    self.release(R12, 0);
                }
                self.constant(UNDEFINED, 0)
            }
            Op::Typeof => {
                self.spill();
                self.peek(0);
                self.asm.mov(RDI, RBX);
                self.asm.lea(RSI, R12, -16);
                self.asm.call(type_name as *const () as usize);
                Flow::Next(1)
            }
            Op::NewObject => {
                self.spill();
                self.asm.mov(RDI, RBX);
                self.asm.mov(RSI, R12);
                self.asm.call(new_object as *const () as usize);
                self.push_memory();
                Flow::Next(1)
            }
            Op::Closure(index) => {
                self.spill();
                self.asm.mov(RDI, RBX);
                self.asm.mov(RSI, R12);
                self.asm.imm(RDX, index as u64);
                self.asm.call(new_closure as *const () as usize);
                self.push_memory();
                Flow::Next(1)
            }
            Op::LoadSelf => {
                self.spill();
                self.asm.mov(RDI, RBX);
                self.asm.mov(RSI, R12);
                self.asm.call(own_function as *const () as usize);
                self.push_memory();
                Flow::Next(1)
            }
            Op::NewLiteral(names) => {
                let Constant::Names(names) = &self.chunk.constants[names as usize] else { return None };
                self.gather(names.len());
                self.asm.imm(RDX, names.as_ptr() as u64);
                self.asm.imm(RCX, names.len() as u64);
                self.asm.call(new_literal as *const () as usize);
                self.push_memory();
                Flow::Next(1)
            }
            Op::NewArray(count) => {
                self.gather(count as usize);
                self.asm.imm(RDX, count as u64);
                self.asm.call(new_array as *const () as usize);
                self.push_memory();
                Flow::Next(1)
            }
            Op::Sub => self.arithmetic(SUBSD),
            Op::Mul => self.arithmetic(MULSD),
            Op::Div => self.arithmetic(DIVSD),
            Op::Mod => self.remainder(),
            Op::BitAnd | Op::BitOr | Op::BitXor | Op::Shl | Op::Shr | Op::UShr => self.bitwise(op),
            Op::BitNot => {
                let operand = self.peek(0);
                self.bits(operand, RSI);
                let result = self.free_number();
                self.drop_top(1);
                self.asm.not32(RSI);
                self.asm.xor_f64(result, result);
                self.asm.i32_to_f64(result, RSI);
                self.operands.push(Operand::Number(result));
                Flow::Next(1)
            }
            Op::Neg => {
                let operand = self.peek(0);
                let number = self.number(operand);
                let result = self.free_number();
                self.drop_top(1);
                self.asm.imm(RAX, (-0f64).to_bits());
                self.asm.bits_to_f64(result, RAX);
                self.asm.xor_f64(result, number);
                self.operands.push(Operand::Number(result));
                Flow::Next(1)
            }
            Op::Lt | Op::Le | Op::Gt | Op::Ge => self.compare(op),
            Op::Eq | Op::Ne | Op::StrictEq | Op::StrictNe => self.equality(op),
            Op::Not => {
                if let Some((when, target)) = self.following_jump(self.pc + 1) {
                    return Some(self.branch(!when, target, 2, false));
                }
                self.free_unless_number();
                let mut operand = self.peek(0);
                let in_memory = matches!(operand, Operand::Memory(_));
                self.drop_top(1);
                if in_memory {
                    operand = Operand::Memory(0);
                }
                match self.truth(operand, in_memory) {
                    Some(answer) => self.constant(BOOL, u64::from(!answer)),
                    None => self.decide(Cond::Equal, false, 1),
                }
            }
            Op::JumpIfTrue(offset) => self.branch(true, jump_target(self.pc, offset), 1, false),
            Op::JumpIfFalse(offset) => self.branch(false, jump_target(self.pc, offset), 1, false),
            Op::JumpIfNullish(offset) => {
                let operand = self.peek(0);
                let target = jump_target(self.pc, offset);
                let nullish = match operand {
                    Operand::Number(_) => Some(false),
                    Operand::Constant { tag, .. } => Some(tag == UNDEFINED || tag == NULL),
                    _ => None,
                };
                match nullish {
                    Some(false) => {}
                    Some(true) => {
                        let edge = self.edge(target, self.pc + 1);
                        self.asm.jump(edge);
                    }
                    None => {
                        let (base, disp) = self.place(operand, RCX);
                        self.asm.load32(RAX, base, disp);
                        let edge = self.edge(target, self.pc + 1);
                        self.asm.sub32_imm(RAX, 1);
                        self.asm.cmp32_imm(RAX, 1);
                        self.asm.jump_if(Cond::BelowEqual, edge);
                    }
                }
                Flow::Next(1)
            }
            Op::Jump(offset) => {
                self.spill();
                self.asm.jump(self.labels[jump_target(self.pc, offset)]);
                Flow::Ends
            }
            Op::GetPropNamed(key) => self.get_named(key)?,
            Op::SetPropNamed(key) => self.set_named(key)?,
            Op::GetProp => self.get_computed(),
            Op::SetProp => self.set_computed(),
            _ => return None,
        })
    }
}
