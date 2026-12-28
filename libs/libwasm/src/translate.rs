// SPDX-License-Identifier: MIT
//! Checks the code of a function and translates it.
//!
//! The checks follow the algorithm in the appendix of the standard. Next to
//! its type each operand has the place where its value is: its own slot, a
//! local, or the instruction that will use it as a constant. Where code
//! paths meet, every operand is in its own slot.

use crate::code::*;
use crate::reader::{value_type, Reader, Result};
use crate::{numeric, FuncType, Module, ValType, NULL};
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;
use ValType::{F32, F64, FuncRef, I32, I64};

const MOST_LOCALS: usize = 50_000;
const MOST_SLOTS: usize = 65_000;

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Slot,
    Local(u16),
    Const(u64),
}

/// `kind` is missing in code that is never reached.
#[derive(Clone, Copy)]
struct Operand {
    kind: Option<ValType>,
    place: Place,
    /// Its own slot.
    slot: u16,
}

#[derive(Clone)]
enum BlockType {
    Empty,
    Value(ValType),
    Full(Rc<FuncType>),
}

impl BlockType {
    fn params(&self) -> &[ValType] {
        match self {
            Self::Full(kind) => &kind.params,
            _ => &[],
        }
    }

    fn results(&self) -> &[ValType] {
        match self {
            Self::Full(kind) => &kind.results,
            Self::Value(kind) => core::slice::from_ref(kind),
            Self::Empty => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Function,
    Block,
    Loop,
    If,
    Else,
}

/// Something that still needs its destination.
enum Fix {
    Jump(usize),
    Target(usize),
}

struct Label {
    kind: Kind,
    of: BlockType,
    height: usize,
    /// The rest of the block is never reached.
    dead: bool,
    /// Whether code was written before the block.
    live: bool,
    start: usize,
    fixes: Vec<Fix>,
    /// Where an `if` goes when its condition is false.
    otherwise: Option<usize>,
}

impl Label {
    /// What a jump to the label takes along.
    fn takes(&self) -> &[ValType] {
        if self.kind == Kind::Loop { self.of.params() } else { self.of.results() }
    }
}

struct Translator<'a> {
    module: &'a Module,
    reader: Reader<'a>,
    locals: Vec<ValType>,
    stack: Vec<Operand>,
    most: usize,
    labels: Vec<Label>,
    code: Code,
    /// Whether instructions are written at all.
    live: bool,
    /// The last instruction only wrote the operand on top.
    fresh: bool,
}

/// Checks the function `index` of the module, without the imported ones. The
/// code is empty without `write`.
pub(crate) fn translate(module: &Module, index: usize, write: bool) -> Result<Code> {
    let body = &module.bodies[index];
    let mut reader = Reader::new(&module.bytes[body.start..body.start + body.length], body.start);
    let kind = module.types[module.functions[module.imported_functions + index] as usize].clone();
    let mut locals = kind.params.clone();
    for _ in 0..reader.u32()? {
        let count = reader.u32()? as usize;
        let own = reader.value_type()?;
        if count > MOST_LOCALS || locals.len() + count > MOST_LOCALS {
            return reader.fail("too many locals");
        }
        locals.resize(locals.len() + count, own);
    }
    let code = Code { params: kind.params.len(), results: kind.results.len(), locals: locals.len(), ..Code::default() };
    let mut own = Translator {
        module, reader, locals, stack: Vec::new(), most: 0, labels: Vec::new(), code, live: write, fresh: false,
    };
    own.open(Kind::Function, BlockType::Full(Rc::new(FuncType { params: Vec::new(), results: kind.results.clone() })));
    while !own.labels.is_empty() {
        own.step()?;
    }
    if !own.reader.is_empty() {
        return own.reader.fail("operators remaining after end of function");
    }
    own.code.frame = (own.locals.len() + own.most).max(own.code.results).max(1);
    if own.code.frame > MOST_SLOTS {
        return own.reader.fail("function is too large");
    }
    Ok(own.code)
}

impl Translator<'_> {
    fn fail<T>(&self, message: &str) -> Result<T> {
        self.reader.fail(message)
    }

    // Operands

    fn push_at(&mut self, kind: Option<ValType>, place: Place) {
        let slot = (self.locals.len() + self.stack.len()) as u16;
        self.stack.push(Operand { kind, place, slot });
        self.most = self.most.max(self.stack.len());
    }

    fn push(&mut self, kind: ValType) {
        self.push_at(Some(kind), Place::Slot);
    }

    fn push_all(&mut self, kinds: &[ValType]) {
        for kind in kinds {
            self.push(*kind);
        }
    }

    fn pop_any(&mut self) -> Result<Operand> {
        let label = &self.labels[self.labels.len() - 1];
        if self.stack.len() == label.height {
            if !label.dead {
                return self.fail("type mismatch");
            }
            let slot = (self.locals.len() + self.stack.len()) as u16;
            return Ok(Operand { kind: None, place: Place::Slot, slot });
        }
        Ok(self.stack.pop().unwrap())
    }

    fn pop(&mut self, wanted: ValType) -> Result<Operand> {
        let operand = self.pop_any()?;
        if operand.kind.is_some_and(|kind| kind != wanted) {
            return self.fail("type mismatch");
        }
        Ok(operand)
    }

    fn pop_all(&mut self, kinds: &[ValType]) -> Result<()> {
        for kind in kinds.iter().rev() {
            self.pop(*kind)?;
        }
        Ok(())
    }

    /// The slot to read an operand from.
    fn read(&mut self, operand: Operand) -> u16 {
        match operand.place {
            Place::Slot => operand.slot,
            Place::Local(local) => local,
            Place::Const(_) => {
                self.move_to(operand, operand.slot);
                operand.slot
            }
        }
    }

    // Instructions

    fn emit(&mut self, op: u16, a: u16, b: u16, c: u16, imm: u64) {
        self.fresh = false;
        if self.live {
            self.code.ins.push(Ins { op, a, b, c, imm });
        }
    }

    /// An instruction whose result becomes the operand on top.
    fn emit_result(&mut self, kind: ValType, op: u16, b: u16, c: u16, imm: u64) {
        let slot = (self.locals.len() + self.stack.len()) as u16;
        self.emit(op, slot, b, c, imm);
        self.fresh = self.live;
        self.push(kind);
    }

    fn move_to(&mut self, operand: Operand, slot: u16) {
        match operand.place {
            Place::Slot if operand.slot == slot => {}
            Place::Slot => self.emit(COPY, slot, operand.slot, 0, 0),
            Place::Local(local) => self.emit(COPY, slot, local, 0, 0),
            Place::Const(value) => self.emit(CONST, slot, 0, 0, value),
        }
    }

    /// Puts the operands from `first` on into their own slots.
    fn settle(&mut self, first: usize) {
        for index in first..self.stack.len() {
            let operand = self.stack[index];
            if operand.place != Place::Slot {
                self.move_to(operand, operand.slot);
                self.stack[index].place = Place::Slot;
            }
        }
    }

    /// Saves the operands that are still in a local before it changes.
    fn settle_local(&mut self, local: u16) {
        for index in 0..self.stack.len() {
            let operand = self.stack[index];
            if operand.place == Place::Local(local) {
                self.move_to(operand, operand.slot);
                self.stack[index].place = Place::Slot;
            }
        }
    }

    // Blocks and jumps

    fn open(&mut self, kind: Kind, of: BlockType) {
        self.fresh = false;
        self.labels.push(Label {
            kind, of, height: self.stack.len(), dead: false, live: self.live, start: self.code.ins.len(),
            fixes: Vec::new(), otherwise: None,
        });
    }

    fn kill(&mut self) {
        let label = self.labels.last_mut().unwrap();
        label.dead = true;
        self.stack.truncate(label.height);
        self.live = false;
        self.fresh = false;
    }

    fn fix(&mut self, fix: Fix, to: usize) {
        match fix {
            Fix::Jump(at) => self.code.ins[at].imm = self.code.ins[at].imm & !0xffff_ffff | to as u64,
            Fix::Target(at) => self.code.targets[at] = to as u32,
        }
    }

    /// Gives something its destination, now or when it is known.
    fn aim(&mut self, fix: Fix, label: usize) {
        if self.labels[label].kind == Kind::Loop {
            self.fix(fix, self.labels[label].start);
        } else {
            self.labels[label].fixes.push(fix);
        }
    }

    fn label(&mut self) -> Result<usize> {
        let depth = self.reader.u32()? as usize;
        if depth >= self.labels.len() {
            return self.fail("unknown label");
        }
        Ok(self.labels.len() - 1 - depth)
    }

    /// Whether a jump to the label needs nothing but the jump.
    fn is_plain(&self, label: usize) -> bool {
        let label = &self.labels[label];
        let count = label.takes().len();
        label.kind != Kind::Function
            && (count == 0 || label.height + count == self.stack.len()
                && self.stack[label.height..].iter().all(|operand| operand.place == Place::Slot))
    }

    /// Jumps with the operands on top, which stay as they are here.
    fn jump(&mut self, to: usize) {
        if !self.live {
            return;
        }
        let label = &self.labels[to];
        let (count, height) = (label.takes().len(), label.height);
        let first = self.stack.len() - count;
        if label.kind == Kind::Function {
            return self.give_back(first);
        }
        for index in 0..count {
            self.move_to(self.stack[first + index], (self.locals.len() + height + index) as u16);
        }
        self.emit(JUMP, 0, 0, 0, 0);
        self.aim(Fix::Jump(self.code.ins.len() - 1), to);
    }

    /// Leaves the function with the operands from `first` on.
    fn give_back(&mut self, first: usize) {
        if !self.live {
            return;
        }
        match self.stack[first..] {
            [] => self.emit(RETURN, 0, 0, 0, 0),
            [Operand { place: Place::Const(value), .. }] => {
                self.emit(CONST, 0, 0, 0, value);
                self.emit(RETURN, 0, 0, 0, 0);
            }
            [operand] => {
                let slot = self.read(operand);
                self.emit(RETURN_ONE, 0, slot, 0, 0);
            }
            _ => {
                // The results can be locals that others go to.
                for index in first..self.stack.len() {
                    self.move_to(self.stack[index], self.stack[index].slot);
                }
                for index in first..self.stack.len() {
                    self.emit(COPY, (index - first) as u16, self.stack[index].slot, 0, 0);
                }
                self.emit(RETURN, 0, 0, 0, 0);
            }
        }
    }

    /// The jump that is taken if the condition holds. A comparison right
    /// before becomes part of it.
    fn condition(&mut self, operand: Operand) -> Ins {
        if self.fresh && operand.place == Place::Slot {
            if let Some(&last) = self.code.ins.last() {
                let joined = match last.op {
                    0x45 => Some(Ins { op: JUMP_UNLESS, ..last }),
                    0x46..=0x4f => Some(Ins { op: last.op + AND_JUMP, imm: 0, ..last }),
                    0x246..=0x24f => Some(Ins { op: last.op - WITH_CONST + CONST_AND_JUMP, imm: last.imm << 32, ..last }),
                    _ => None,
                };
                if let Some(joined) = joined {
                    self.code.ins.pop();
                    self.fresh = false;
                    return joined;
                }
            }
        }
        Ins { op: JUMP_IF, a: 0, b: self.read(operand), c: 0, imm: 0 }
    }

    /// Writes a conditional jump and returns its place.
    fn emit_jump(&mut self, jump: Ins) -> Option<usize> {
        self.emit(jump.op, 0, jump.b, jump.c, jump.imm);
        self.live.then(|| self.code.ins.len() - 1)
    }

    fn block_type(&mut self) -> Result<BlockType> {
        let index = match self.reader.peek() {
            Some(0x40) => {
                self.reader.byte()?;
                return Ok(BlockType::Empty);
            }
            Some(byte) if value_type(byte).is_some() => {
                return Ok(BlockType::Value(self.reader.value_type()?));
            }
            _ => self.reader.i33()?,
        };
        match usize::try_from(index).ok().and_then(|index| self.module.types.get(index)) {
            Some(kind) => Ok(BlockType::Full(kind.clone())),
            None => self.fail("unknown type"),
        }
    }

    fn enter(&mut self, kind: Kind) -> Result<()> {
        let of = self.block_type()?;
        let condition = if kind == Kind::If {
            let operand = self.pop(I32)?;
            Some(self.condition(operand))
        } else {
            None
        };
        self.settle(0);
        self.pop_all(of.params())?;
        let otherwise = condition.and_then(|condition| self.emit_jump(opposite(condition)));
        self.open(kind, of.clone());
        self.labels.last_mut().unwrap().otherwise = otherwise;
        self.push_all(of.params());
        Ok(())
    }

    /// Checks the end of a block and leaves its results in their slots.
    fn close(&mut self) -> Result<()> {
        let of = self.labels[self.labels.len() - 1].of.clone();
        let height = self.labels[self.labels.len() - 1].height;
        if self.live {
            if self.labels.len() == 1 {
                // `settle` is not needed, the results are read in place.
                if self.stack.len() == of.results().len() {
                    self.give_back(0);
                }
            } else {
                self.settle(height);
            }
        }
        self.pop_all(of.results())?;
        if self.stack.len() != height {
            return self.fail("type mismatch");
        }
        Ok(())
    }

    fn end(&mut self) -> Result<()> {
        self.close()?;
        let label = self.labels.pop().unwrap();
        if label.kind == Kind::If && label.of.params() != label.of.results() {
            return self.fail("type mismatch");
        }
        let here = self.code.ins.len();
        for fix in label.fixes.into_iter().chain(label.otherwise.map(Fix::Jump)) {
            self.fix(fix, here);
        }
        self.live = label.live;
        self.fresh = false;
        self.push_all(label.of.results());
        Ok(())
    }

    fn otherwise(&mut self) -> Result<()> {
        let at = self.labels.len() - 1;
        if self.labels[at].kind != Kind::If {
            return self.fail("else without if");
        }
        self.close()?;
        if self.live {
            self.emit(JUMP, 0, 0, 0, 0);
            self.labels[at].fixes.push(Fix::Jump(self.code.ins.len() - 1));
        }
        let here = self.code.ins.len();
        let label = &mut self.labels[at];
        (label.kind, label.dead) = (Kind::Else, false);
        self.live = label.live;
        self.fresh = false;
        let of = label.of.clone();
        if let Some(jump) = label.otherwise.take() {
            self.fix(Fix::Jump(jump), here);
        }
        self.push_all(of.params());
        Ok(())
    }

    fn jump_if(&mut self) -> Result<()> {
        let to = self.label()?;
        let operand = self.pop(I32)?;
        let condition = self.condition(operand);
        // The operands stay, with the types that the label wants.
        let kinds: Vec<ValType> = self.labels[to].takes().to_vec();
        let mut kept = Vec::with_capacity(kinds.len());
        for kind in kinds.iter().rev() {
            kept.push((*kind, self.pop(*kind)?.place));
        }
        for (kind, place) in kept.into_iter().rev() {
            self.push_at(Some(kind), place);
        }
        if self.is_plain(to) {
            if let Some(jump) = self.emit_jump(condition) {
                self.aim(Fix::Jump(jump), to);
            }
        } else if let Some(skip) = self.emit_jump(opposite(condition)) {
            self.jump(to);
            self.fresh = false;
            self.fix(Fix::Jump(skip), self.code.ins.len());
        }
        Ok(())
    }

    fn jump_table(&mut self) -> Result<()> {
        let operand = self.pop(I32)?;
        let slot = self.read(operand);
        let count = self.reader.u32()? as usize;
        if count >= self.reader.left() {
            return self.fail("unexpected end");
        }
        let mut labels = Vec::with_capacity(count + 1);
        for _ in 0..=count {
            labels.push(self.label()?);
        }
        let arity = self.labels[labels[count]].takes().len();
        for &label in &labels {
            if self.labels[label].takes().len() != arity {
                return self.fail("type mismatch");
            }
            let block = &self.labels[self.labels.len() - 1];
            for (back, kind) in self.labels[label].takes().iter().rev().enumerate() {
                let own = if self.stack.len() - block.height > back {
                    self.stack[self.stack.len() - 1 - back].kind
                } else if block.dead {
                    None
                } else {
                    return self.fail("type mismatch");
                };
                if own.is_some_and(|own| own != *kind) {
                    return self.fail("type mismatch");
                }
            }
        }
        if self.live {
            let first = self.code.targets.len();
            self.emit(TABLE, 0, slot, 0, (first as u64) << 32 | labels.len() as u64);
            self.code.targets.resize(first + labels.len(), 0);
            // Labels that need more than a jump get it once.
            let mut detours = BTreeMap::new();
            for (index, label) in labels.into_iter().enumerate() {
                if self.is_plain(label) {
                    self.aim(Fix::Target(first + index), label);
                    continue;
                }
                let detour = *detours.entry(label).or_insert(self.code.ins.len());
                if detour == self.code.ins.len() {
                    self.jump(label);
                }
                self.code.targets[first + index] = detour as u32;
            }
        }
        self.kill();
        Ok(())
    }

    fn call(&mut self, kind: &FuncType, op: u16, b: u16, c: u16, imm: u64) -> Result<()> {
        if self.live {
            self.settle(self.stack.len().saturating_sub(kind.params.len()));
        }
        self.pop_all(&kind.params)?;
        self.emit(op, (self.locals.len() + self.stack.len()) as u16, b, c, imm);
        self.push_all(&kind.results);
        Ok(())
    }

    // Single operations

    fn number(&mut self, op: u16) -> Result<()> {
        let Some((params, result)) = numeric::signature(op) else { return self.fail("illegal opcode") };
        if let [kind] = *params {
            let operand = self.pop(kind)?;
            let from = self.read(operand);
            self.emit_result(result, op, from, 0, 0);
            return Ok(());
        }
        let second = self.pop(params[1])?;
        let first = self.pop(params[0])?;
        if let (Place::Const(value), true) = (second.place, numeric::takes_const(op)) {
            let from = self.read(first);
            self.emit_result(result, op | WITH_CONST, from, 0, value);
        } else {
            let (from, with) = (self.read(first), self.read(second));
            self.emit_result(result, op, from, with, 0);
        }
        Ok(())
    }

    fn local(&mut self) -> Result<(u16, ValType)> {
        let index = self.reader.u32()? as usize;
        match self.locals.get(index) {
            Some(kind) => Ok((index as u16, *kind)),
            None => self.fail("unknown local"),
        }
    }

    fn set_local(&mut self, stays: bool) -> Result<()> {
        let (local, kind) = self.local()?;
        let operand = self.pop(kind)?;
        let used = self.stack.iter().any(|other| other.place == Place::Local(local));
        if used && operand.place != Place::Local(local) {
            // The value may still be needed in its slot, so nothing is joined.
            self.settle_local(local);
        }
        let last = self.code.ins.len().wrapping_sub(1);
        if self.fresh && operand.place == Place::Slot {
            self.code.ins[last].a = local;
            self.fresh = false;
        } else if operand.place != Place::Local(local) {
            self.move_to(operand, local);
        }
        if stays {
            self.push_at(Some(kind), Place::Local(local));
        }
        Ok(())
    }

    /// The alignment and the offset of an access to memory.
    fn address(&mut self, size: u32) -> Result<u64> {
        let align = self.reader.u32()?;
        let offset = self.reader.u32()?;
        self.need_memory()?;
        if align > size {
            return self.fail("alignment must not be larger than natural");
        }
        Ok(offset as u64)
    }

    fn need_memory(&self) -> Result<()> {
        if self.module.memories.is_empty() { self.fail("unknown memory") } else { Ok(()) }
    }

    fn zero(&mut self) -> Result<()> {
        if self.reader.byte()? != 0 { self.fail("zero byte expected") } else { Ok(()) }
    }

    fn table(&mut self) -> Result<(u32, ValType)> {
        let index = self.reader.u32()?;
        match self.module.tables.get(index as usize) {
            Some(table) => Ok((index, table.element)),
            None => self.fail("unknown table"),
        }
    }

    fn data(&mut self) -> Result<u32> {
        let index = self.reader.u32()?;
        match self.module.data_count {
            None => self.fail("data count section required"),
            Some(count) if index >= count => self.fail("unknown data segment"),
            Some(_) => Ok(index),
        }
    }

    fn elements(&mut self) -> Result<(u32, ValType)> {
        let index = self.reader.u32()?;
        match self.module.elements.get(index as usize) {
            Some(part) => Ok((index, part.kind)),
            None => self.fail("unknown elem segment"),
        }
    }

    /// An instruction that takes three operands and has no result.
    fn three(&mut self, op: u16, kinds: [ValType; 3], imm: u64) -> Result<()> {
        let third = self.pop(kinds[2])?;
        let second = self.pop(kinds[1])?;
        let first = self.pop(kinds[0])?;
        let slots = [self.read(first), self.read(second), self.read(third)];
        self.emit(op, slots[0], slots[1], slots[2], imm);
        Ok(())
    }

    fn step(&mut self) -> Result<()> {
        let op = self.reader.byte()?;
        match op {
            0x00 => {
                self.emit(UNREACHABLE, 0, 0, 0, 0);
                self.kill();
            }
            0x01 => {}
            0x02 => self.enter(Kind::Block)?,
            0x03 => self.enter(Kind::Loop)?,
            0x04 => self.enter(Kind::If)?,
            0x05 => self.otherwise()?,
            0x0b => self.end()?,
            0x0c => {
                let to = self.label()?;
                self.jump_checked(to)?;
            }
            0x0d => self.jump_if()?,
            0x0e => self.jump_table()?,
            0x0f => self.jump_checked(0)?,
            0x10 => {
                let index = self.reader.u32()?;
                let Some(kind) = self.module.type_of(index).cloned() else { return self.fail("unknown function") };
                self.call(&kind, CALL, 0, 0, index as u64)?;
            }
            0x11 => {
                let index = self.reader.u32()?;
                let Some(kind) = self.module.types.get(index as usize).cloned() else { return self.fail("unknown type") };
                let (table, element) = self.table()?;
                if element != FuncRef || table > u16::MAX as u32 {
                    return self.fail("type mismatch");
                }
                let operand = self.pop(I32)?;
                let slot = self.read(operand);
                self.call(&kind, CALL_INDIRECT, slot, table as u16, index as u64)?;
            }
            0x1a => {
                self.pop_any()?;
                self.fresh = false;
            }
            0x1b | 0x1c => self.select(op == 0x1c)?,
            0x20 => {
                let (local, kind) = self.local()?;
                self.push_at(Some(kind), Place::Local(local));
                self.fresh = false;
            }
            0x21 => self.set_local(false)?,
            0x22 => self.set_local(true)?,
            0x23 | 0x24 => {
                let index = self.reader.u32()?;
                let Some(global) = self.module.globals.get(index as usize).copied() else { return self.fail("unknown global") };
                if op == 0x23 {
                    self.emit_result(global.value, GLOBAL_GET, 0, 0, index as u64);
                } else if !global.mutable {
                    return self.fail("global is immutable");
                } else {
                    let operand = self.pop(global.value)?;
                    let slot = self.read(operand);
                    self.emit(GLOBAL_SET, 0, slot, 0, index as u64);
                }
            }
            0x25 => {
                let (table, kind) = self.table()?;
                let operand = self.pop(I32)?;
                let slot = self.read(operand);
                self.emit_result(kind, TABLE_GET, slot, 0, table as u64);
            }
            0x26 => {
                let (table, kind) = self.table()?;
                let value = self.pop(kind)?;
                let at = self.pop(I32)?;
                let (at, value) = (self.read(at), self.read(value));
                self.emit(TABLE_SET, 0, at, value, table as u64);
            }
            0x28..=0x3e => self.access(op)?,
            0x3f => {
                self.zero()?;
                self.need_memory()?;
                self.emit_result(I32, MEMORY_SIZE, 0, 0, 0);
            }
            0x40 => {
                self.zero()?;
                self.need_memory()?;
                let by = self.pop(I32)?;
                let by = self.read(by);
                self.emit_result(I32, MEMORY_GROW, by, 0, 0);
            }
            0x41 => self.constant(I32, |reader| Ok(reader.i32()? as u32 as u64))?,
            0x42 => self.constant(I64, |reader| Ok(reader.i64()? as u64))?,
            0x43 => self.constant(F32, |reader| Ok(reader.f32()? as u64))?,
            0x44 => self.constant(F64, |reader| reader.f64())?,
            0x45..=0xc4 => self.number(op as u16)?,
            0xd0 => {
                let kind = self.reader.reference_type()?;
                self.push_at(Some(kind), Place::Const(NULL));
                self.fresh = false;
            }
            0xd1 => {
                let operand = self.pop_any()?;
                if operand.kind.is_some_and(|kind| !kind.is_ref()) {
                    return self.fail("type mismatch");
                }
                let slot = self.read(operand);
                self.emit_result(I32, REF_IS_NULL, slot, 0, 0);
            }
            0xd2 => {
                let index = self.reader.u32()?;
                if index as usize >= self.module.functions.len() {
                    return self.fail("unknown function");
                }
                if !self.module.declared.contains(&index) {
                    return self.fail("undeclared function reference");
                }
                self.emit_result(FuncRef, REF_FUNC, 0, 0, index as u64);
            }
            0xfc => self.long()?,
            0xfd => return self.fail("vector instructions are not supported"),
            _ => return self.fail("illegal opcode"),
        }
        Ok(())
    }

    fn constant(&mut self, kind: ValType, read: impl FnOnce(&mut Reader) -> Result<u64>) -> Result<()> {
        let value = read(&mut self.reader)?;
        self.push_at(Some(kind), Place::Const(value));
        self.fresh = false;
        Ok(())
    }

    fn jump_checked(&mut self, to: usize) -> Result<()> {
        let count = self.labels[to].takes().len();
        let kept = self.stack.len();
        if self.live && kept >= self.labels[self.labels.len() - 1].height + count {
            self.jump(to);
        }
        let kinds = self.labels[to].takes().to_vec();
        self.pop_all(&kinds)?;
        self.kill();
        Ok(())
    }

    fn select(&mut self, typed: bool) -> Result<()> {
        let wanted = if typed {
            if self.reader.u32()? != 1 {
                return self.fail("invalid result arity");
            }
            Some(self.reader.value_type()?)
        } else {
            None
        };
        let condition = self.pop(I32)?;
        let (second, first) = match wanted {
            Some(kind) => (self.pop(kind)?, self.pop(kind)?),
            None => (self.pop_any()?, self.pop_any()?),
        };
        let kind = wanted.or(first.kind).or(second.kind);
        if wanted.is_none() {
            let differ = first.kind.is_some() && second.kind.is_some() && first.kind != second.kind;
            if differ || kind.is_some_and(ValType::is_ref) {
                return self.fail("type mismatch");
            }
        }
        let slots = [self.read(first), self.read(second), self.read(condition)];
        self.emit_result(I32, SELECT, slots[0], slots[1], slots[2] as u64);
        self.stack.last_mut().unwrap().kind = kind;
        Ok(())
    }

    fn access(&mut self, op: u8) -> Result<()> {
        let (kind, size) = match op {
            0x28 | 0x36 => (I32, 2),
            0x29 | 0x37 => (I64, 3),
            0x2a | 0x38 => (F32, 2),
            0x2b | 0x39 => (F64, 3),
            0x2c | 0x2d | 0x3a => (I32, 0),
            0x2e | 0x2f | 0x3b => (I32, 1),
            0x30 | 0x31 | 0x3c => (I64, 0),
            0x32 | 0x33 | 0x3d => (I64, 1),
            _ => (I64, 2),
        };
        let offset = self.address(size)?;
        if op < 0x36 {
            let at = self.pop(I32)?;
            let at = self.read(at);
            self.emit_result(kind, op as u16, at, 0, offset);
        } else {
            let value = self.pop(kind)?;
            let at = self.pop(I32)?;
            let (at, value) = (self.read(at), self.read(value));
            self.emit(op as u16, 0, at, value, offset);
        }
        Ok(())
    }

    /// The operations with a second number.
    fn long(&mut self) -> Result<()> {
        let op = self.reader.u32()?;
        match op {
            0..=7 => self.number(SATURATING + op as u16)?,
            8 => {
                let index = self.data()?;
                self.zero()?;
                self.need_memory()?;
                self.three(MEMORY_INIT, [I32; 3], index as u64)?;
            }
            9 => {
                let index = self.data()?;
                self.emit(DATA_DROP, 0, 0, 0, index as u64);
            }
            10 => {
                self.zero()?;
                self.zero()?;
                self.need_memory()?;
                self.three(MEMORY_COPY, [I32; 3], 0)?;
            }
            11 => {
                self.zero()?;
                self.need_memory()?;
                self.three(MEMORY_FILL, [I32; 3], 0)?;
            }
            12 => {
                let (part, own) = self.elements()?;
                let (table, kind) = self.table()?;
                if own != kind {
                    return self.fail("type mismatch");
                }
                self.three(TABLE_INIT, [I32; 3], (table as u64) << 32 | part as u64)?;
            }
            13 => {
                let (part, _) = self.elements()?;
                self.emit(ELEMENTS_DROP, 0, 0, 0, part as u64);
            }
            14 => {
                let (to, kind) = self.table()?;
                let (from, own) = self.table()?;
                if own != kind {
                    return self.fail("type mismatch");
                }
                self.three(TABLE_COPY, [I32; 3], (to as u64) << 32 | from as u64)?;
            }
            15 => {
                let (table, kind) = self.table()?;
                let by = self.pop(I32)?;
                let value = self.pop(kind)?;
                let (value, by) = (self.read(value), self.read(by));
                self.emit_result(I32, TABLE_GROW, value, by, table as u64);
            }
            16 => {
                let (table, _) = self.table()?;
                self.emit_result(I32, TABLE_SIZE, 0, 0, table as u64);
            }
            17 => {
                let (table, kind) = self.table()?;
                self.three(TABLE_FILL, [I32, kind, I32], table as u64)?;
            }
            _ => return self.fail("illegal opcode"),
        }
        Ok(())
    }
}

/// The jump that is taken when the other is not.
fn opposite(jump: Ins) -> Ins {
    let op = match jump.op {
        JUMP_IF => JUMP_UNLESS,
        JUMP_UNLESS => JUMP_IF,
        op => {
            let base = op & !0x7f;
            // The pairs: eq ne, lt ge, gt le, each signed and unsigned.
            base | match op & 0x7f {
                0x46 => 0x47,
                0x47 => 0x46,
                0x48 => 0x4e,
                0x49 => 0x4f,
                0x4a => 0x4c,
                0x4b => 0x4d,
                0x4c => 0x4a,
                0x4d => 0x4b,
                0x4e => 0x48,
                _ => 0x49,
            }
        }
    };
    Ins { op, ..jump }
}
