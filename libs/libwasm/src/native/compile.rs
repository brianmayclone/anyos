// SPDX-License-Identifier: MIT
//! Writes the machine code of a function, instruction by instruction.

use super::analysis::{self, arity, plan, targets, uses, Place, Plan};
use super::*;
use crate::code::*;
use crate::numeric::signature;
use crate::{ValType, PAGE};

/// Larger functions stay with the interpreter.
const MOST: usize = 60_000;

const EAX: Reg = RAX;

struct Compiler<'a> {
    a: Asm,
    code: &'a Code,
    plan: Plan,
    store: &'a Store,
    instance: &'a Instance,
    number: u32,
    labels: Vec<Label>,
    /// Code for later that leaves with a trap.
    traps: Vec<(Label, u32)>,
    /// Ticks: where to come in, what to save, where to go on.
    ticks: Vec<(Label, u32, Label)>,
    leave: Label,
    /// Offsets of jumps: where, from where, and to which instruction.
    tables: Vec<(usize, usize, usize)>,
}

/// The code, and the places to come in at loops.
pub(super) fn compile(store: &Store, code: &Rc<Code>, instance: &Rc<Instance>) -> Option<(Vec<u8>, Vec<(u32, u32)>)> {
    if code.ins.is_empty() || code.ins.len() > MOST {
        return None;
    }
    let mut a = Asm::default();
    let labels = (0..=code.ins.len()).map(|_| a.label()).collect();
    let leave = a.label();
    let mut own = Compiler {
        a, code, plan: plan(store, instance, code), store, instance, number: instance.number, labels,
        traps: Vec::new(), ticks: Vec::new(), leave, tables: Vec::new(),
    };
    own.begin();
    for at in 0..code.ins.len() {
        own.a.bind(own.labels[at]);
        own.step(at);
    }
    own.a.bind(own.labels[code.ins.len()]);
    let loops = own.finish();
    let tables = core::mem::take(&mut own.tables);
    let places: Vec<usize> = tables.iter().map(|(_, _, to)| own.a.place(own.labels[*to])).collect();
    let mut bytes = own.a.finish();
    for ((at, from, _), to) in tables.into_iter().zip(places) {
        bytes[at..at + 4].copy_from_slice(&((to as i64 - from as i64) as i32).to_le_bytes());
    }
    Some((bytes, loops))
}

/// Where the jumps of comparisons go: the condition, and whether the
/// operands change places.
fn integer_condition(op: u16) -> Cond {
    match op {
        0 => Cond::Equal,
        1 => Cond::NotEqual,
        2 => Cond::Less,
        3 => Cond::Below,
        4 => Cond::Greater,
        5 => Cond::Above,
        6 => Cond::LessEqual,
        7 => Cond::BelowEqual,
        8 => Cond::GreaterEqual,
        _ => Cond::AboveEqual,
    }
}

impl Compiler<'_> {
    // Values

    fn place(&self, slot: u16) -> Place {
        self.plan.places[slot as usize]
    }

    fn at(slot: u16) -> i32 {
        slot as i32 * 8
    }

    /// The register that has a value, which may be `spare`.
    fn get(&mut self, slot: u16, spare: Reg) -> Reg {
        match self.place(slot) {
            Place::General(reg) => return reg,
            Place::Float(reg) => self.a.f64_to_bits(spare, reg),
            Place::Memory => self.a.load(spare, R12, Self::at(slot)),
        }
        spare
    }

    fn get_to(&mut self, slot: u16, reg: Reg) {
        let from = self.get(slot, reg);
        if from != reg {
            self.a.mov(reg, from);
        }
    }

    fn put(&mut self, slot: u16, reg: Reg) {
        match self.place(slot) {
            Place::General(own) if own == reg => {}
            Place::General(own) => self.a.mov(own, reg),
            Place::Float(own) => self.a.bits_to_f64(own, reg),
            Place::Memory => self.a.store(R12, Self::at(slot), reg),
        }
    }

    fn get_float(&mut self, slot: u16, spare: Reg) -> Reg {
        match self.place(slot) {
            Place::Float(reg) => return reg,
            Place::General(reg) => self.a.bits_to_f64(spare, reg),
            Place::Memory => self.a.load_f64(spare, R12, Self::at(slot)),
        }
        spare
    }

    fn put_float(&mut self, slot: u16, reg: Reg) {
        match self.place(slot) {
            Place::Float(own) if own == reg => {}
            Place::Float(own) => self.a.mov_f64(own, reg),
            Place::General(own) => self.a.f64_to_bits(own, reg),
            Place::Memory => self.a.store_f64(R12, Self::at(slot), reg),
        }
    }

    /// Where to calculate the value of a slot.
    fn result(&self, slot: u16) -> Reg {
        if let Place::General(reg) = self.place(slot) { reg } else { RAX }
    }

    fn save(&mut self, set: u32) {
        self.each(set, |own, slot, place| match place {
            Place::General(reg) => own.a.store(R12, Self::at(slot), reg),
            Place::Float(reg) => own.a.store_f64(R12, Self::at(slot), reg),
            Place::Memory => {}
        });
    }

    fn restore(&mut self, set: u32) {
        self.each(set, |own, slot, place| match place {
            Place::General(reg) => own.a.load(reg, R12, Self::at(slot)),
            Place::Float(reg) => own.a.load_f64(reg, R12, Self::at(slot)),
            Place::Memory => {}
        });
    }

    fn each(&mut self, mut set: u32, mut work: impl FnMut(&mut Self, u16, Place)) {
        while set != 0 {
            let slot = self.plan.slots[set.trailing_zeros() as usize];
            set &= set - 1;
            let place = self.place(slot);
            work(self, slot, place);
        }
    }

    // Leaving

    fn trap(&mut self, trap: Trap) -> Label {
        let number = number(trap);
        if let Some((label, _)) = self.traps.iter().find(|(_, own)| *own == number) {
            return *label;
        }
        let label = self.a.label();
        self.traps.push((label, number));
        label
    }

    /// Goes on only if a helper did not fail.
    fn check(&mut self) {
        self.a.test32(RAX, RAX);
        let leave = self.leave;
        self.a.jump_if(Cond::NotEqual, leave);
    }

    fn memory_again(&mut self) {
        self.a.load(R13, RBX, MEMORY);
        self.a.load(R14, RBX, MEMORY_LEN);
    }

    fn begin(&mut self) {
        self.a.add_imm(RSP, -8);
        self.a.alu_mem(CMP, RSP, RBX, STACK_LIMIT);
        let exhausted = self.trap(Trap::StackExhausted);
        self.a.jump_if(Cond::Below, exhausted);
        self.a.lea(RAX, R12, self.code.frame as i32 * 8);
        self.a.alu_mem(CMP, RAX, RBX, SLOTS_END);
        self.a.jump_if(Cond::Above, exhausted);
        let (late, on) = (self.a.label(), self.a.label());
        self.a.memory(0, false, &[0x83], 5, RBX, FUEL);
        self.a.bytes(&[1]);
        self.a.jump_if(Cond::Equal, late);
        self.a.bind(on);
        self.ticks.push((late, 0, on));
        let (params, locals) = (self.code.params as u16, self.code.locals as u16);
        self.restore(self.plan.live[0] & self.plan.bits(0, params));
        if locals <= params {
            return;
        }
        self.a.alu32(XOR, RAX, RAX);
        let in_memory = (params..locals).filter(|slot| self.place(*slot) == Place::Memory).count();
        if in_memory > 24 {
            // Places that nobody reads are cleared as well.
            let again = self.a.label();
            self.a.lea(RCX, R12, Self::at(params));
            self.a.lea(RDX, R12, Self::at(locals));
            self.a.bind(again);
            self.a.store(RCX, 0, RAX);
            self.a.add_imm(RCX, 8);
            self.a.alu(CMP, RCX, RDX);
            self.a.jump_if(Cond::Below, again);
        }
        for slot in params..locals {
            match self.place(slot) {
                Place::Memory if in_memory > 24 => {}
                Place::Memory => self.a.store(R12, Self::at(slot), RAX),
                Place::General(reg) => self.a.alu32(XOR, reg, reg),
                Place::Float(reg) => self.a.xor_f64(reg, reg),
            }
        }
    }

    fn finish(&mut self) -> Vec<(u32, u32)> {
        for (label, save, back) in core::mem::take(&mut self.ticks) {
            self.a.bind(label);
            self.save(save);
            self.a.mov(RDI, RBX);
            self.a.call(tick as *const () as usize);
            self.check();
            self.restore(save);
            self.a.jump(back);
        }
        for (label, number) in core::mem::take(&mut self.traps) {
            self.a.bind(label);
            self.a.imm(EAX, number as u64);
            let leave = self.leave;
            self.a.jump(leave);
        }
        let leave = self.leave;
        self.a.bind(leave);
        self.a.imm(RCX, self.store.machine.shared.as_ref().unwrap().leave as u64);
        self.a.jump_reg(RCX);
        let mut loops = Vec::new();
        for at in 0..self.code.ins.len() {
            if self.plan.marks[at] & 2 != 0 {
                loops.push((at as u32, self.a.code.len() as u32));
                self.a.add_imm(RSP, -8);
                self.restore(self.plan.live[at]);
                let label = self.labels[at];
                self.a.jump(label);
            }
        }
        loops
    }

    // Jumps

    /// The label to jump to from instruction `at`. Backward jumps count.
    fn way(&mut self, at: usize, to: usize) -> Label {
        if to > at {
            return self.labels[to];
        }
        self.a.memory(0, false, &[0x83], 5, RBX, FUEL);
        self.a.bytes(&[1]);
        let (late, back) = (self.a.label(), self.labels[to]);
        self.a.jump_if(Cond::Equal, late);
        self.ticks.push((late, self.plan.live[to], back));
        back
    }

    fn jump_if(&mut self, cond: Cond, at: usize, to: usize) {
        if to > at {
            let label = self.labels[to];
            return self.a.jump_if(cond, label);
        }
        let on = self.a.label();
        self.a.jump_if(cond.not(), on);
        let back = self.way(at, to);
        self.a.jump(back);
        self.a.bind(on);
    }

    fn step(&mut self, at: usize) {
        let ins = self.code.ins[at];
        let to = ins.imm as u32 as usize;
        match ins.op {
            UNREACHABLE => {
                let label = self.trap(Trap::Unreachable);
                self.a.jump(label);
            }
            JUMP => {
                let label = self.way(at, to);
                if to != at + 1 {
                    self.a.jump(label);
                }
            }
            JUMP_IF | JUMP_UNLESS => {
                let reg = self.get(ins.b, RAX);
                self.a.test(reg, reg);
                self.jump_if(if ins.op == JUMP_IF { Cond::NotEqual } else { Cond::Equal }, at, to);
            }
            TABLE => self.table(at, ins),
            RETURN => {
                self.save(self.plan.bits(0, self.code.results as u16));
                self.a.add_imm(RSP, 8);
                self.a.ret();
            }
            RETURN_ONE => {
                match self.place(ins.b) {
                    Place::Float(reg) => self.a.store_f64(R12, 0, reg),
                    _ => {
                        let reg = self.get(ins.b, RAX);
                        self.a.store(R12, 0, reg);
                    }
                }
                self.a.add_imm(RSP, 8);
                self.a.ret();
            }
            CALL | CALL_INDIRECT => self.call(at, ins),
            COPY => match self.place(ins.b) {
                Place::Float(reg) => self.put_float(ins.a, reg),
                _ => {
                    if let (Place::Float(to), Place::Memory) = (self.place(ins.a), self.place(ins.b)) {
                        return self.a.load_f64(to, R12, Self::at(ins.b));
                    }
                    let spare = self.result(ins.a);
                    let reg = self.get(ins.b, spare);
                    self.put(ins.a, reg);
                }
            },
            CONST => self.constant(ins.a, ins.imm),
            REF_FUNC => self.constant(ins.a, self.instance.functions[ins.imm as usize] as u64 + 1),
            SELECT => {
                let condition = self.get(ins.imm as u16, RCX);
                self.a.test32(condition, condition);
                // Moves leave the flags alone.
                self.get_to(ins.c, RAX);
                let other = self.get(ins.b, RDX);
                self.a.registers(0, true, &[0x0f, 0x45], RAX, other);
                self.put(ins.a, RAX);
            }
            GLOBAL_GET => {
                let disp = self.global(ins.imm);
                if let Place::Float(reg) = self.place(ins.a) {
                    self.a.load_f64(reg, RAX, disp);
                } else {
                    let reg = self.result(ins.a);
                    self.a.load(reg, RAX, disp);
                    self.put(ins.a, reg);
                }
            }
            GLOBAL_SET => {
                let disp = self.global(ins.imm);
                let reg = self.get(ins.b, RCX);
                self.a.store(RAX, disp, reg);
            }
            MEMORY_SIZE => {
                self.a.mov(RAX, R14);
                self.a.registers(0, true, &[0xc1], 5, RAX);
                self.a.bytes(&[PAGE.trailing_zeros() as u8]);
                self.put(ins.a, RAX);
            }
            REF_IS_NULL => {
                let reg = self.get(ins.b, RAX);
                self.a.test(reg, reg);
                self.a.set(Cond::Equal, RAX);
                self.put(ins.a, RAX);
            }
            0x28..=0x35 => self.load(ins),
            0x36..=0x3e => self.store(ins),
            0x346..=0x34f => {
                let (x, y) = (self.get(ins.b, RAX), self.get(ins.c, RCX));
                self.a.alu32(CMP, x, y);
                self.jump_if(integer_condition(ins.op - 0x346), at, to);
            }
            0x3c6..=0x3cf => {
                let x = self.get(ins.b, RAX);
                let value = (ins.imm >> 32) as i32;
                if value == 0 { self.a.test32(x, x) } else { self.a.cmp32_imm(x, value) }
                self.jump_if(integer_condition(ins.op - 0x3c6), at, to);
            }
            op if op & !WITH_CONST >= 0x45 && signature(op & !WITH_CONST).is_some() && analysis::is_native(op & !WITH_CONST) =>
                self.number(at, ins),
            _ => self.outside(at, ins),
        }
    }

    fn constant(&mut self, slot: u16, value: u64) {
        match self.place(slot) {
            Place::Float(reg) if value == 0 => self.a.xor_f64(reg, reg),
            Place::Memory if value <= i32::MAX as u64 => self.a.store_imm(R12, Self::at(slot), value as i32),
            _ => {
                let reg = self.result(slot);
                if value == 0 { self.a.alu32(XOR, reg, reg) } else { self.a.imm(reg, value) }
                self.put(slot, reg);
            }
        }
    }

    /// Loads where the variables are and returns the place of one.
    fn global(&mut self, index: u64) -> i32 {
        self.a.load(RAX, RBX, GLOBALS);
        self.instance.globals[index as usize] as i32 * size_of::<Global>() as i32 + offset_of!(Global, value) as i32
    }

    fn table(&mut self, at: usize, ins: Ins) {
        let code = self.code;
        let all = targets(code, ins);
        self.get_to(ins.b, RDX);
        self.a.mov32(RDX, RDX);
        self.a.imm(RAX, all.len() as u64 - 1);
        self.a.alu(CMP, RDX, RAX);
        self.a.registers(0, true, &[0x0f, 0x47], RDX, RAX);
        if all.iter().any(|to| *to as usize <= at) {
            // Ticks need the choice afterwards, so they come first.
            let (late, on) = (self.a.label(), self.a.label());
            self.a.memory(0, false, &[0x83], 5, RBX, FUEL);
            self.a.bytes(&[1]);
            let go = self.a.label();
            self.a.jump_if(Cond::NotEqual, go);
            // The slot still has it.
            let live = self.plan.live[at];
            self.a.jump(late);
            self.a.bind(on);
            self.get_to(ins.b, RDX);
            self.a.mov32(RDX, RDX);
            self.a.imm(RAX, all.len() as u64 - 1);
            self.a.alu(CMP, RDX, RAX);
            self.a.registers(0, true, &[0x0f, 0x47], RDX, RAX);
            self.a.bind(go);
            self.ticks.push((late, live, on));
        }
        let table = self.a.label();
        // lea rcx, [table]; movsxd rax, [rcx + rdx * 4]; add rax, rcx; jmp rax
        self.a.bytes(&[0x48, 0x8d, 0x0d]);
        self.a.reference(table);
        self.a.bytes(&[0x48, 0x63, 0x04, 0x91]);
        self.a.alu(ADD, RAX, RCX);
        self.a.jump_reg(RAX);
        self.a.bind(table);
        let from = self.a.code.len();
        for to in all {
            self.tables.push((self.a.code.len(), from, *to as usize));
            self.a.bytes(&[0; 4]);
        }
    }

    // Calls

    fn call(&mut self, at: usize, ins: Ins) {
        let (params, results) = arity(self.store, self.instance, ins);
        let given = self.plan.bits(ins.a, params);
        let back = self.plan.bits(ins.a, results);
        let after = self.plan.live[at + 1];
        // The arguments are never needed again.
        self.save(given | after & !back);
        let shift = Self::at(ins.a);
        if ins.op == CALL {
            let function = self.instance.functions[ins.imm as usize];
            self.a.imm(RAX, function as u64);
            self.a.add_imm(R12, shift);
            if self.store.functions[function as usize].instance() == self.number {
                self.a.load(RCX, RBX, ENTRIES);
                // call [rcx + disp]
                self.a.memory(0, false, &[0xff], 2, RCX, function as i32 * ENTRY);
            } else {
                self.a.imm(RCX, self.store.machine.shared.as_ref().unwrap().slow as u64);
                self.a.registers(0, false, &[0xff], 2, RCX);
            }
        } else {
            self.get_to(ins.b, RDX);
            self.a.mov32(RDX, RDX);
            let (hard, chosen, done) = (self.a.label(), self.a.label(), self.a.label());
            if ins.c == 0 {
                self.a.alu_mem(CMP, RDX, RBX, TABLE_LEN);
                self.a.jump_if(Cond::AboveEqual, hard);
                self.a.load(RAX, RBX, TABLE_AT);
                // mov rax, [rax + rdx * 8]
                self.a.bytes(&[0x48, 0x8b, 0x04, 0xd0]);
                self.a.test(RAX, RAX);
                self.a.jump_if(Cond::Equal, hard);
                self.a.add_imm(RAX, -1);
                self.a.mov(RCX, RAX);
                self.a.shift_left(RCX, ENTRY.trailing_zeros() as u8);
                self.a.alu_mem(ADD, RCX, RBX, ENTRIES);
                self.a.memory(0, false, &[0x81], 7, RCX, offset_of!(Entry, type_id) as i32);
                self.a.bytes(&self.instance.types[ins.imm as usize].to_le_bytes());
                self.a.jump_if(Cond::NotEqual, hard);
                self.a.memory(0, false, &[0x81], 7, RCX, offset_of!(Entry, instance) as i32);
                self.a.bytes(&self.number.to_le_bytes());
                self.a.jump_if(Cond::NotEqual, hard);
                self.a.add_imm(R12, shift);
                self.a.memory(0, false, &[0xff], 2, RCX, 0);
                self.a.jump(done);
            }
            self.a.bind(hard);
            // The number of the function comes back on the stack.
            self.a.add_imm(RSP, -16);
            self.a.mov(RDI, RBX);
            self.a.imm(RSI, &self.code.ins[at] as *const Ins as u64);
            self.a.mov(RCX, RSP);
            self.a.call(choose as *const () as usize);
            self.check();
            self.a.load32(RAX, RSP, 0);
            self.a.add_imm(RSP, 16);
            self.a.bind(chosen);
            self.a.add_imm(R12, shift);
            self.a.imm(RCX, self.store.machine.shared.as_ref().unwrap().slow as u64);
            self.a.registers(0, false, &[0xff], 2, RCX);
            self.a.bind(done);
        }
        self.a.add_imm(R12, -shift);
        self.memory_again();
        self.restore(after);
    }

    /// Lets the interpreter do a single instruction.
    fn outside(&mut self, at: usize, ins: Ins) {
        let own = uses(self.store, self.instance, self.code, ins);
        let mut needed = self.plan.live[at + 1] & self.plan.live[at];
        for (slot, _) in own.reads.into_iter().flatten() {
            needed |= self.plan.bit(slot);
        }
        self.save(needed);
        self.a.mov(RDI, RBX);
        self.a.imm(RSI, &self.code.ins[at] as *const Ins as u64);
        self.a.mov(RDX, R12);
        self.a.call(single as *const () as usize);
        self.check();
        self.memory_again();
        self.restore(self.plan.live[at + 1]);
    }

    // The memory

    /// Leaves an address in rcx, from which `[r13 + rcx + disp]` is allowed.
    fn address(&mut self, ins: Ins, size: u64) -> i32 {
        let from = self.get(ins.b, RCX);
        self.a.mov32(RCX, from);
        let end = ins.imm + size;
        let disp = if end <= i32::MAX as u64 {
            self.a.lea(RDX, RCX, end as i32);
            ins.imm as i32
        } else {
            self.a.imm(RDX, ins.imm);
            self.a.alu(ADD, RCX, RDX);
            self.a.lea(RDX, RCX, size as i32);
            0
        };
        self.a.alu(CMP, RDX, R14);
        let label = self.trap(Trap::MemoryOutOfBounds);
        self.a.jump_if(Cond::Above, label);
        disp
    }

    fn load(&mut self, ins: Ins) {
        let (wide, op, size): (bool, &[u8], u64) = match ins.op {
            0x28 | 0x2a | 0x35 => (false, &[0x8b], 4),
            0x29 | 0x2b => (true, &[0x8b], 8),
            0x2c => (false, &[0x0f, 0xbe], 1),
            0x2d | 0x31 => (false, &[0x0f, 0xb6], 1),
            0x2e => (false, &[0x0f, 0xbf], 2),
            0x2f | 0x33 => (false, &[0x0f, 0xb7], 2),
            0x30 => (true, &[0x0f, 0xbe], 1),
            0x32 => (true, &[0x0f, 0xbf], 2),
            _ => (true, &[0x63], 4),
        };
        let disp = self.address(ins, size);
        match self.place(ins.a) {
            Place::Float(reg) if ins.op == 0x2a => self.a.indexed(0xf3, false, &[0x0f, 0x10], reg, R13, RCX, disp),
            Place::Float(reg) if ins.op == 0x2b => self.a.indexed(0xf2, false, &[0x0f, 0x10], reg, R13, RCX, disp),
            _ => {
                let reg = self.result(ins.a);
                self.a.indexed(0, wide, op, reg, R13, RCX, disp);
                self.put(ins.a, reg);
            }
        }
    }

    fn store(&mut self, ins: Ins) {
        let (prefix, wide, op, size) = match ins.op {
            0x36 | 0x38 | 0x3e => (0, false, 0x89, 4),
            0x37 | 0x39 => (0, true, 0x89, 8),
            0x3a | 0x3c => (0, false, 0x88, 1),
            _ => (0x66, false, 0x89, 2),
        };
        let disp = self.address(ins, size);
        match (self.place(ins.c), ins.op) {
            (Place::Float(reg), 0x38) => self.a.indexed(0xf3, false, &[0x0f, 0x11], reg, R13, RCX, disp),
            (Place::Float(reg), 0x39) => self.a.indexed(0xf2, false, &[0x0f, 0x11], reg, R13, RCX, disp),
            _ => {
                let mut reg = self.get(ins.c, RAX);
                if size == 1 && (4..8).contains(&reg) {
                    // Without a prefix these mean other bytes.
                    self.a.mov32(RAX, reg);
                    reg = RAX;
                }
                self.a.indexed(prefix, wide, &[op], reg, R13, RCX, disp);
            }
        }
    }

    // Numbers

    fn number(&mut self, at: usize, ins: Ins) {
        let op = ins.op & !WITH_CONST;
        let constant = (ins.op & WITH_CONST != 0).then_some(ins.imm);
        let wide = signature(op).is_some_and(|(operands, _)| operands[0] == ValType::I64);
        match op {
            0x45 | 0x50 => {
                let reg = self.get(ins.b, RAX);
                if wide { self.a.test(reg, reg) } else { self.a.test32(reg, reg) }
                self.truth(ins.a, Cond::Equal);
            }
            0x46..=0x4f | 0x51..=0x5a => {
                let x = self.get(ins.b, RAX);
                self.arithmetic(CMP, wide, x, ins.c, constant);
                self.truth(ins.a, integer_condition(op - if wide { 0x51 } else { 0x46 }));
            }
            0x5b..=0x66 => self.compare(ins, op),
            0x6a | 0x7c => self.binary(ADD, wide, true, ins, constant),
            0x6b | 0x7d => self.binary(SUB, wide, false, ins, constant),
            0x71 | 0x83 => self.binary(AND, wide, true, ins, constant),
            0x72 | 0x84 => self.binary(OR, wide, true, ins, constant),
            0x73 | 0x85 => self.binary(XOR, wide, true, ins, constant),
            0x6c | 0x7e => {
                self.get_to(ins.b, RAX);
                match constant.map(|value| (value, if wide { i32::try_from(value as i64).ok() } else { Some(value as u32 as i32) })) {
                    Some((_, Some(value))) => {
                        self.a.registers(0, wide, &[0x69], RAX, RAX);
                        self.a.bytes(&value.to_le_bytes());
                    }
                    other => {
                        let y = match other {
                            Some((value, _)) => {
                                self.a.imm(RCX, value);
                                RCX
                            }
                            None => self.get(ins.c, RCX),
                        };
                        self.a.registers(0, wide, &[0x0f, 0xaf], RAX, y);
                    }
                }
                self.put(ins.a, RAX);
            }
            0x6d..=0x70 | 0x7f..=0x82 => self.divide(ins, op, wide, constant),
            0x74..=0x78 | 0x86..=0x8a => {
                // The extension of the opcode: left, right with sign, right, rotations.
                let kind = [4, 7, 5, 0, 1][(op - if wide { 0x86 } else { 0x74 }) as usize];
                let bits = if wide { 63 } else { 31 };
                if constant.is_none() {
                    self.get_to(ins.c, RCX);
                }
                let to = if constant.is_some() || self.place(ins.a) != self.place(ins.c) { self.result(ins.a) } else { RAX };
                self.get_to(ins.b, to);
                match constant {
                    Some(value) => {
                        self.a.registers(0, wide, &[0xc1], kind, to);
                        self.a.bytes(&[(value & bits) as u8]);
                    }
                    None => self.a.registers(0, wide, &[0xd3], kind, to),
                }
                self.put(ins.a, to);
            }
            0x8b | 0x99 => self.sign(ins, op == 0x99, false),
            0x8c | 0x9a => self.sign(ins, op == 0x9a, true),
            0x91 | 0x9f => {
                let x = self.get_float(ins.b, 1);
                self.a.xor_f64(0, 0);
                self.a.registers(if op == 0x91 { 0xf3 } else { 0xf2 }, false, &[0x0f, 0x51], 0, x);
                self.put_float(ins.a, 0);
            }
            0x92..=0x95 | 0xa0..=0xa3 => {
                let (prefix, first) = if op < 0xa0 { (0xf3, 0x92) } else { (0xf2, 0xa0) };
                let math = [ADDSD, SUBSD, MULSD, DIVSD][(op - first) as usize];
                let x = self.get_float(ins.b, 0);
                let y = self.get_float(ins.c, 1);
                let to = match self.place(ins.a) {
                    Place::Float(reg) if reg == x || reg != y => reg,
                    _ => 0,
                };
                if to != x {
                    self.a.mov_f64(to, x);
                }
                self.a.registers(prefix, false, &[0x0f, math], to, y);
                self.put_float(ins.a, to);
            }
            0xa7 | 0xad => {
                let (from, to) = (self.get(ins.b, RAX), self.result(ins.a));
                self.a.mov32(to, from);
                self.put(ins.a, to);
            }
            0xaa => {
                let x = self.get_float(ins.b, 0);
                self.a.f64_to_i32(RAX, x);
                let (rare, on) = (self.a.label(), self.a.label());
                self.a.cmp32_imm(RAX, i32::MIN);
                self.a.jump_if(Cond::NotEqual, on);
                // The smallest number, or one that does not fit.
                self.a.bind(rare);
                self.outside(at, ins);
                let done = self.a.label();
                self.a.jump(done);
                self.a.bind(on);
                self.put(ins.a, RAX);
                self.a.bind(done);
            }
            0xac | 0xc4 => self.extend(ins, true, &[0x63]),
            0xc0 => self.extend(ins, false, &[0x0f, 0xbe]),
            0xc1 => self.extend(ins, false, &[0x0f, 0xbf]),
            0xc2 => self.extend(ins, true, &[0x0f, 0xbe]),
            0xc3 => self.extend(ins, true, &[0x0f, 0xbf]),
            0xb2..=0xb4 | 0xb7..=0xb9 => {
                let mut from = self.get(ins.b, RAX);
                if matches!(op, 0xb3 | 0xb8) {
                    self.a.mov32(RAX, from);
                    from = RAX;
                }
                self.a.xor_f64(0, 0);
                let prefix = if op < 0xb7 { 0xf3 } else { 0xf2 };
                self.a.registers(prefix, !matches!(op, 0xb2 | 0xb7), &[0x0f, 0x2a], 0, from);
                self.put_float(ins.a, 0);
            }
            0xb6 | 0xbb => {
                let x = self.get_float(ins.b, 1);
                self.a.xor_f64(0, 0);
                self.a.registers(if op == 0xb6 { 0xf2 } else { 0xf3 }, false, &[0x0f, 0x5a], 0, x);
                self.put_float(ins.a, 0);
            }
            // The same bits as another type.
            _ => {
                let reg = self.get(ins.b, RAX);
                self.put(ins.a, reg);
            }
        }
    }

    fn truth(&mut self, slot: u16, cond: Cond) {
        self.a.set(cond, RAX);
        self.put(slot, RAX);
    }

    /// `op x, y` with a slot or a constant.
    fn arithmetic(&mut self, op: u8, wide: bool, x: Reg, slot: u16, constant: Option<u64>) {
        let y = match constant {
            None => self.get(slot, RCX),
            Some(value) => {
                let small = if wide { i32::try_from(value as i64).ok() } else { Some(value as u32 as i32) };
                if let Some(small) = small {
                    return self.a.immediate(wide, op >> 3, x, small);
                }
                self.a.imm(RCX, value);
                RCX
            }
        };
        if wide { self.a.alu(op, x, y) } else { self.a.alu32(op, x, y) }
    }

    fn binary(&mut self, op: u8, wide: bool, commutes: bool, ins: Ins, constant: Option<u64>) {
        let (mut x, mut y) = (ins.b, ins.c);
        let to = self.result(ins.a);
        let same = |own: &Self, slot: u16| own.place(slot) == Place::General(to);
        let mut target = to;
        if constant.is_none() && same(self, y) && !same(self, x) {
            if commutes {
                (x, y) = (y, x);
            } else {
                target = RAX;
            }
        }
        self.get_to(x, target);
        self.arithmetic(op, wide, target, y, constant);
        self.put(ins.a, target);
    }

    fn extend(&mut self, ins: Ins, wide: bool, op: &[u8]) {
        let mut from = self.get(ins.b, RAX);
        if (4..8).contains(&from) {
            self.a.mov(RAX, from);
            from = RAX;
        }
        let to = self.result(ins.a);
        self.a.registers(0, wide, op, to, from);
        self.put(ins.a, to);
    }

    /// Removes or changes the sign of a number with a fraction.
    fn sign(&mut self, ins: Ins, double: bool, flip: bool) {
        let bit = if double { 63 } else { 31 };
        self.get_to(ins.b, RAX);
        // btc or btr
        self.a.registers(0, double, &[0x0f, 0xba], if flip { 7 } else { 6 }, RAX);
        self.a.bytes(&[bit]);
        self.put(ins.a, RAX);
    }

    fn compare(&mut self, ins: Ins, op: u16) {
        let (single, kind) = if op < 0x61 { (true, op - 0x5b) } else { (false, op - 0x61) };
        let (mut x, mut y) = (self.get_float(ins.b, 0), self.get_float(ins.c, 1));
        // Less is asked the other way round, so that NaN gives false.
        if matches!(kind, 2 | 4) {
            (x, y) = (y, x);
        }
        self.a.registers(if single { 0 } else { 0x66 }, false, &[0x0f, 0x2e], x, y);
        match kind {
            0 | 1 => {
                // Equal without NaN, or different or NaN.
                self.a.set_keeping(if kind == 0 { Cond::NoParity } else { Cond::Parity }, RCX);
                self.a.set(if kind == 0 { Cond::Equal } else { Cond::NotEqual }, RAX);
                self.a.alu32(if kind == 0 { AND } else { OR }, RAX, RCX);
                self.a.registers(0, false, &[0x0f, 0xb6], RAX, RAX);
                self.put(ins.a, RAX);
            }
            2 | 3 => self.truth(ins.a, Cond::Above),
            _ => self.truth(ins.a, Cond::AboveEqual),
        }
    }

    fn divide(&mut self, ins: Ins, op: u16, wide: bool, constant: Option<u64>) {
        let kind = op - if wide { 0x7f } else { 0x6d };
        let (signed, rest) = (kind & 1 == 0, kind >= 2);
        match constant {
            Some(value) => self.a.imm(RCX, value),
            None => self.get_to(ins.c, RCX),
        }
        self.get_to(ins.b, RAX);
        if constant.is_none_or(|value| value == 0) {
            if wide { self.a.test(RCX, RCX) } else { self.a.test32(RCX, RCX) }
            let label = self.trap(Trap::DivideByZero);
            self.a.jump_if(Cond::Equal, label);
        }
        let (special, done) = (self.a.label(), self.a.label());
        if signed {
            self.a.immediate(wide, 7, RCX, -1);
            self.a.jump_if(Cond::Equal, special);
            // cdq or cqo, then idiv
            self.a.bytes(if wide { &[0x48, 0x99] } else { &[0x99] });
            self.a.registers(0, wide, &[0xf7], 7, RCX);
        } else {
            self.a.alu32(XOR, RDX, RDX);
            self.a.registers(0, wide, &[0xf7], 6, RCX);
        }
        if signed {
            self.a.jump(done);
            self.a.bind(special);
            if rest {
                self.a.alu32(XOR, RDX, RDX);
            } else {
                // neg, which overflows for the smallest number
                self.a.registers(0, wide, &[0xf7], 3, RAX);
                let label = self.trap(Trap::IntegerOverflow);
                self.a.jump_if(Cond::Overflow, label);
            }
            self.a.bind(done);
        }
        self.put(ins.a, if rest { RDX } else { RAX });
    }
}
