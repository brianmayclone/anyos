// SPDX-License-Identifier: MIT
//! Which slots stay in registers, and where their values are needed.

use crate::code::*;
use crate::numeric::signature;
use crate::store::{Instance, Store};
use crate::ValType;
use alloc::vec;
use alloc::vec::Vec;
use libmachine::asm::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Place {
    Memory,
    General(Reg),
    Float(Reg),
}

/// Not among them: rax, rcx and rdx for calculations, rbx for the context,
/// r12 for the frame, r13 and r14 for the memory.
const GENERAL: [Reg; 8] = [RSI, RDI, R8, R9, 10, 11, RBP, R15];
/// The first two are for calculations.
const FLOATS: core::ops::Range<Reg> = 2..16;

/// What an instruction does with slots.
#[derive(Default)]
pub(super) struct Use {
    /// Whether each one is read as a number with a fraction, if known.
    pub reads: [Option<(u16, Option<bool>)>; 3],
    pub write: Option<(u16, Option<bool>)>,
    /// First slot, count of the ones read and of the ones written.
    pub range: Option<(u16, u16, u16)>,
    /// A helper does it, or another function.
    pub outside: bool,
}

fn is_float(kind: ValType) -> Option<bool> {
    Some(matches!(kind, ValType::F32 | ValType::F64))
}

/// Whether the compiler has code for an operation on numbers.
pub(super) fn is_native(op: u16) -> bool {
    matches!(op, 0x45..=0x66 | 0x6a..=0x78 | 0x7c..=0x8c | 0x91..=0x95 | 0x99 | 0x9a | 0x9f..=0xa3 | 0xa7
        | 0xaa | 0xac | 0xad | 0xb2..=0xb4 | 0xb6..=0xb9 | 0xbb..=0xc4)
}

pub(super) fn arity(store: &Store, instance: &Instance, ins: Ins) -> (u16, u16) {
    let kind = if ins.op == CALL {
        store.function_type(instance.functions[ins.imm as usize])
    } else {
        &instance.module.types[ins.imm as usize]
    };
    (kind.params.len() as u16, kind.results.len() as u16)
}

pub(super) fn uses(store: &Store, instance: &Instance, code: &Code, ins: Ins) -> Use {
    let int = Some(false);
    let any = |slot: u16| Some((slot, None));
    let whole = |slot: u16| Some((slot, int));
    let mut own = Use::default();
    match ins.op {
        UNREACHABLE | JUMP => {}
        JUMP_IF | JUMP_UNLESS | TABLE | REF_IS_NULL => own.reads[0] = whole(ins.b),
        RETURN => own.range = Some((0, code.results as u16, 0)),
        RETURN_ONE | GLOBAL_SET => own.reads[0] = any(ins.b),
        CALL | CALL_INDIRECT => {
            let (params, results) = arity(store, instance, ins);
            own.range = Some((ins.a, params, results));
            own.outside = true;
            if ins.op == CALL_INDIRECT {
                own.reads[0] = whole(ins.b);
            }
        }
        COPY => own.reads[0] = any(ins.b),
        SELECT => own.reads = [any(ins.b), any(ins.c), whole(ins.imm as u16)],
        CONST | GLOBAL_GET | MEMORY_SIZE | REF_FUNC => {}
        0x28..=0x35 => own.reads[0] = whole(ins.b),
        0x36..=0x3e => own.reads = [whole(ins.b), Some((ins.c, Some(matches!(ins.op, 0x38 | 0x39)))), None],
        0x346..=0x34f => own.reads = [whole(ins.b), whole(ins.c), None],
        0x3c6..=0x3cf => own.reads[0] = whole(ins.b),
        op => match signature(op & !WITH_CONST).filter(|_| op & !WITH_CONST >= 0x45) {
            Some((operands, result)) => {
                own.reads[0] = Some((ins.b, is_float(operands[0])));
                if operands.len() == 2 && op & WITH_CONST == 0 {
                    own.reads[1] = Some((ins.c, is_float(operands[1])));
                }
                own.write = Some((ins.a, is_float(result)));
                own.outside = !is_native(op & !WITH_CONST);
            }
            // Operations on tables and on many bytes.
            None => {
                own.reads = [any(ins.a), any(ins.b), any(ins.c)];
                own.write = any(ins.a);
                own.outside = true;
            }
        },
    }
    match ins.op {
        COPY | SELECT | CONST | GLOBAL_GET => own.write = any(ins.a),
        MEMORY_SIZE | REF_FUNC | REF_IS_NULL => own.write = whole(ins.a),
        0x2a | 0x2b => own.write = Some((ins.a, Some(true))),
        0x28..=0x35 => own.write = whole(ins.a),
        _ => {}
    }
    own
}

/// The destination of a jump, except for `TABLE`.
pub(super) fn target(ins: Ins) -> Option<usize> {
    matches!(ins.op, JUMP | JUMP_IF | JUMP_UNLESS | 0x346..=0x34f | 0x3c6..=0x3cf).then_some(ins.imm as u32 as usize)
}

pub(super) fn targets(code: &Code, ins: Ins) -> &[u32] {
    if ins.op != TABLE {
        return &[];
    }
    let first = (ins.imm >> 32) as usize;
    &code.targets[first..first + ins.imm as u32 as usize]
}

fn goes_on(ins: Ins) -> bool {
    !matches!(ins.op, JUMP | TABLE | RETURN | RETURN_ONE | UNREACHABLE)
}

pub(super) struct Plan {
    pub places: Vec<Place>,
    /// The slots that have a register. Sets of them have a bit for each.
    pub slots: Vec<u16>,
    /// The slots whose value is needed before an instruction.
    pub live: Vec<u32>,
    /// Where jumps go to: 1 forward, 2 backward.
    pub marks: Vec<u8>,
}

pub(super) fn plan(store: &Store, instance: &Instance, code: &Code) -> Plan {
    let count = code.ins.len();
    let mut marks = vec![0u8; count + 1];
    // How far the loop that starts at an instruction reaches.
    let mut ends = vec![0u32; count];
    for (at, ins) in code.ins.iter().enumerate() {
        for to in target(*ins).into_iter().chain(targets(code, *ins).iter().map(|to| *to as usize)) {
            marks[to] |= if to <= at { 2 } else { 1 };
            if to <= at {
                ends[to] = at as u32 + 1;
            }
        }
    }
    let mut depth = 0i32;
    let mut closing = vec![0i32; count + 1];
    // Weights as (whole, fraction, outside) for each slot.
    let mut weights = vec![(0u32, 0u32); code.frame];
    let mut depths = Vec::with_capacity(count);
    for (at, ins) in code.ins.iter().enumerate() {
        depth -= closing[at];
        if ends[at] > 0 {
            depth += 1;
            closing[ends[at] as usize] += 1;
        }
        let weight = 1u32 << (3 * depth.clamp(0, 6));
        depths.push(weight);
        let own = uses(store, instance, code, *ins);
        for (slot, float) in own.reads.into_iter().chain([own.write]).flatten() {
            let entry = &mut weights[slot as usize];
            if float != Some(true) {
                entry.0 = entry.0.saturating_add(weight);
            }
            if float != Some(false) {
                entry.1 = entry.1.saturating_add(weight);
            }
        }
    }
    let mut order: Vec<u16> = (0..code.frame as u16).filter(|slot| {
        let (whole, float) = weights[*slot as usize];
        whole.max(float) > 1
    }).collect();
    order.sort_by_key(|slot| core::cmp::Reverse(weights[*slot as usize].0.max(weights[*slot as usize].1)));
    let mut plan = Plan { places: vec![Place::Memory; code.frame], slots: Vec::new(), live: Vec::new(), marks };
    let (mut general, mut floats) = (GENERAL.iter(), FLOATS);
    for slot in order {
        let (whole, float) = weights[slot as usize];
        let place = if float > whole { floats.next().map(Place::Float) } else { general.next().map(|reg| Place::General(*reg)) };
        if let Some(place) = place {
            plan.places[slot as usize] = place;
            plan.slots.push(slot);
        }
    }
    plan.find_live(store, instance, code);
    // Around every call the registers go to the frame and back.
    let mut costs = vec![0u32; plan.slots.len()];
    for (at, ins) in code.ins.iter().enumerate() {
        if uses(store, instance, code, *ins).outside {
            let mut live = plan.live[at] & plan.live[at + 1];
            while live != 0 {
                let bit = live.trailing_zeros() as usize;
                live &= live - 1;
                costs[bit] = costs[bit].saturating_add(depths[at] * 2);
            }
        }
    }
    let before = plan.slots.len();
    let keep: Vec<bool> = plan.slots.iter().zip(&costs).map(|(slot, cost)| {
        let (whole, float) = weights[*slot as usize];
        whole.max(float) > *cost
    }).collect();
    for (slot, keep) in plan.slots.iter().zip(&keep) {
        if !keep {
            plan.places[*slot as usize] = Place::Memory;
        }
    }
    let mut keep = keep.into_iter();
    plan.slots.retain(|_| keep.next().unwrap());
    if plan.slots.len() != before {
        plan.find_live(store, instance, code);
    }
    plan
}

impl Plan {
    pub fn bit(&self, slot: u16) -> u32 {
        if self.places[slot as usize] == Place::Memory {
            return 0;
        }
        self.slots.iter().position(|own| *own == slot).map_or(0, |bit| 1 << bit)
    }

    pub fn bits(&self, first: u16, count: u16) -> u32 {
        self.slots.iter().enumerate()
            .filter(|(_, slot)| (first..first + count).contains(slot))
            .fold(0, |bits, (bit, _)| bits | 1 << bit)
    }

    fn find_live(&mut self, store: &Store, instance: &Instance, code: &Code) {
        let count = code.ins.len();
        let effects: Vec<(u32, u32)> = code.ins.iter().map(|ins| {
            let own = uses(store, instance, code, *ins);
            let mut reads = own.reads.into_iter().flatten().fold(0, |bits, (slot, _)| bits | self.bit(slot));
            let mut writes = own.write.map_or(0, |(slot, _)| self.bit(slot));
            if let Some((first, params, results)) = own.range {
                reads |= self.bits(first, params);
                writes |= self.bits(first, results);
            }
            (reads, writes)
        }).collect();
        self.live = vec![0; count + 1];
        loop {
            let mut changed = false;
            for at in (0..count).rev() {
                let ins = code.ins[at];
                let mut live = if goes_on(ins) { self.live[at + 1] } else { 0 };
                if let Some(to) = target(ins) {
                    live |= self.live[to];
                }
                for to in targets(code, ins) {
                    live |= self.live[*to as usize];
                }
                let live = live & !effects[at].1 | effects[at].0;
                changed |= live != self.live[at];
                self.live[at] = live;
            }
            if !changed {
                return;
            }
        }
    }
}
