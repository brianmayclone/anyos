// SPDX-License-Identifier: MIT
//! The few x86-64 instructions the compilers use.

use alloc::vec::Vec;

pub type Reg = u8;
pub const RAX: Reg = 0;
pub const RCX: Reg = 1;
pub const RDX: Reg = 2;
pub const RBX: Reg = 3;
pub const RSP: Reg = 4;
pub const RBP: Reg = 5;
pub const RSI: Reg = 6;
pub const RDI: Reg = 7;
pub const R8: Reg = 8;
pub const R9: Reg = 9;
pub const R12: Reg = 12;
pub const R13: Reg = 13;
pub const R14: Reg = 14;
pub const R15: Reg = 15;

/// Conditions as encoded in `jcc` and `setcc`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Cond {
    Overflow = 0,
    Below = 2,
    AboveEqual = 3,
    Equal = 4,
    NotEqual = 5,
    BelowEqual = 6,
    Above = 7,
    Sign = 8,
    Parity = 10,
    NoParity = 11,
    Less = 12,
    GreaterEqual = 13,
    LessEqual = 14,
    Greater = 15,
}

impl Cond {
    pub fn not(self) -> Self {
        match self {
            Cond::Below => Cond::AboveEqual,
            Cond::AboveEqual => Cond::Below,
            Cond::Equal => Cond::NotEqual,
            Cond::NotEqual => Cond::Equal,
            Cond::BelowEqual => Cond::Above,
            Cond::Above => Cond::BelowEqual,
            Cond::Less => Cond::GreaterEqual,
            Cond::GreaterEqual => Cond::Less,
            Cond::LessEqual => Cond::Greater,
            Cond::Greater => Cond::LessEqual,
            Cond::Parity => Cond::NoParity,
            Cond::NoParity => Cond::Parity,
            Cond::Overflow | Cond::Sign => unreachable!(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Label(pub(crate) u32);

/// Arithmetic opcodes in the form `op reg, r/m`.
pub const ADD: u8 = 0x03;
pub const OR: u8 = 0x0b;
pub const AND: u8 = 0x23;
pub const XOR: u8 = 0x33;
pub const SUB: u8 = 0x2b;
pub const CMP: u8 = 0x3b;

/// Scalar double opcodes behind `F2 0F`.
pub const ADDSD: u8 = 0x58;
pub const MULSD: u8 = 0x59;
pub const SUBSD: u8 = 0x5c;
pub const DIVSD: u8 = 0x5e;

#[derive(Default)]
pub struct Asm {
    pub code: Vec<u8>,
    labels: Vec<usize>,
    fixups: Vec<(usize, Label)>,
}

const UNBOUND: usize = usize::MAX;

impl Asm {
    pub fn label(&mut self) -> Label {
        self.labels.push(UNBOUND);
        Label(self.labels.len() as u32 - 1)
    }

    pub fn bind(&mut self, label: Label) {
        debug_assert_eq!(self.labels[label.0 as usize], UNBOUND);
        self.labels[label.0 as usize] = self.code.len();
    }

    /// Where a label that is already bound lies.
    pub fn place(&self, label: Label) -> usize {
        self.labels[label.0 as usize]
    }

    pub fn finish(mut self) -> Vec<u8> {
        for &(at, label) in &self.fixups {
            let target = self.labels[label.0 as usize];
            assert!(target != UNBOUND);
            let distance = target as i64 - (at as i64 + 4);
            self.code[at..at + 4].copy_from_slice(&(distance as i32).to_le_bytes());
        }
        self.code
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.code.extend_from_slice(bytes);
    }

    fn prefix(&mut self, prefix: u8, wide: bool, reg: Reg, base: Reg, byte: bool) {
        if prefix != 0 {
            self.code.push(prefix);
        }
        let rex = 0x40 | (wide as u8) << 3 | (reg >> 3) << 2 | base >> 3;
        if rex != 0x40 || byte && reg >= 4 {
            self.code.push(rex);
        }
    }

    /// `op reg, [base + disp]` or the reverse, depending on the opcode.
    pub fn memory(&mut self, prefix: u8, wide: bool, op: &[u8], reg: Reg, base: Reg, disp: i32) {
        self.prefix(prefix, wide, reg, base, false);
        self.bytes(op);
        let short = i8::try_from(disp).ok();
        self.code.push(if short.is_some() { 0x40 } else { 0x80 } | (reg & 7) << 3 | base & 7);
        if base & 7 == RSP {
            self.code.push(0x24);
        }
        match short {
            Some(disp) => self.code.push(disp as u8),
            None => self.bytes(&disp.to_le_bytes()),
        }
    }

    /// `op reg, [base + index + disp]` or the reverse.
    pub fn indexed(&mut self, prefix: u8, wide: bool, op: &[u8], reg: Reg, base: Reg, index: Reg, disp: i32) {
        debug_assert!(index != RSP);
        if prefix != 0 {
            self.code.push(prefix);
        }
        let rex = 0x40 | (wide as u8) << 3 | (reg >> 3) << 2 | (index >> 3) << 1 | base >> 3;
        if rex != 0x40 {
            self.code.push(rex);
        }
        self.bytes(op);
        let short = i8::try_from(disp).ok();
        self.code.push(if short.is_some() { 0x44 } else { 0x84 } | (reg & 7) << 3);
        self.code.push((index & 7) << 3 | base & 7);
        match short {
            Some(disp) => self.code.push(disp as u8),
            None => self.bytes(&disp.to_le_bytes()),
        }
    }

    pub fn registers(&mut self, prefix: u8, wide: bool, op: &[u8], reg: Reg, rm: Reg) {
        self.prefix(prefix, wide, reg, rm, false);
        self.bytes(op);
        self.code.push(0xc0 | (reg & 7) << 3 | rm & 7);
    }

    pub fn load(&mut self, reg: Reg, base: Reg, disp: i32) {
        self.memory(0, true, &[0x8b], reg, base, disp);
    }
    pub fn load32(&mut self, reg: Reg, base: Reg, disp: i32) {
        self.memory(0, false, &[0x8b], reg, base, disp);
    }
    pub fn load_byte(&mut self, reg: Reg, base: Reg, disp: i32) {
        self.memory(0, false, &[0x0f, 0xb6], reg, base, disp);
    }
    pub fn store(&mut self, base: Reg, disp: i32, reg: Reg) {
        self.memory(0, true, &[0x89], reg, base, disp);
    }
    /// The value is sign-extended to eight bytes.
    pub fn store_imm(&mut self, base: Reg, disp: i32, value: i32) {
        self.memory(0, true, &[0xc7], 0, base, disp);
        self.bytes(&value.to_le_bytes());
    }
    pub fn lea(&mut self, reg: Reg, base: Reg, disp: i32) {
        self.memory(0, true, &[0x8d], reg, base, disp);
    }
    pub fn cmp32_mem_imm(&mut self, base: Reg, disp: i32, value: i8) {
        self.memory(0, false, &[0x83], 7, base, disp);
        self.code.push(value as u8);
    }
    pub fn cmp_mem_imm(&mut self, base: Reg, disp: i32, value: i8) {
        self.memory(0, true, &[0x83], 7, base, disp);
        self.code.push(value as u8);
    }
    pub fn inc_mem(&mut self, base: Reg, disp: i32) {
        self.memory(0, true, &[0xff], 0, base, disp);
    }
    pub fn dec_mem(&mut self, base: Reg, disp: i32) {
        self.memory(0, true, &[0xff], 1, base, disp);
    }
    pub fn alu_mem(&mut self, op: u8, reg: Reg, base: Reg, disp: i32) {
        self.memory(0, true, &[op], reg, base, disp);
    }

    pub fn mov(&mut self, to: Reg, from: Reg) {
        self.registers(0, true, &[0x8b], to, from);
    }
    pub fn mov32(&mut self, to: Reg, from: Reg) {
        self.registers(0, false, &[0x8b], to, from);
    }
    pub fn imm(&mut self, reg: Reg, value: u64) {
        if value <= u32::MAX as u64 {
            self.prefix(0, false, 0, reg, false);
            self.code.push(0xb8 | reg & 7);
            self.bytes(&(value as u32).to_le_bytes());
        } else {
            self.prefix(0, true, 0, reg, false);
            self.code.push(0xb8 | reg & 7);
            self.bytes(&value.to_le_bytes());
        }
    }
    pub fn alu(&mut self, op: u8, to: Reg, from: Reg) {
        self.registers(0, true, &[op], to, from);
    }
    pub fn alu32(&mut self, op: u8, to: Reg, from: Reg) {
        self.registers(0, false, &[op], to, from);
    }
    /// `kind` is the opcode extension: 0 add, 4 and, 5 sub, 6 xor, 7 cmp.
    pub fn immediate(&mut self, wide: bool, kind: u8, reg: Reg, value: i32) {
        match i8::try_from(value) {
            Ok(value) => {
                self.registers(0, wide, &[0x83], kind, reg);
                self.code.push(value as u8);
            }
            Err(_) => {
                self.registers(0, wide, &[0x81], kind, reg);
                self.bytes(&value.to_le_bytes());
            }
        }
    }
    pub fn add_imm(&mut self, reg: Reg, value: i32) {
        self.immediate(true, 0, reg, value);
    }
    pub fn cmp_imm(&mut self, reg: Reg, value: i32) {
        self.immediate(true, 7, reg, value);
    }
    pub fn sub32_imm(&mut self, reg: Reg, value: i32) {
        self.immediate(false, 5, reg, value);
    }
    pub fn xor32_imm(&mut self, reg: Reg, value: i32) {
        self.immediate(false, 6, reg, value);
    }
    pub fn cmp32_imm(&mut self, reg: Reg, value: i32) {
        self.immediate(false, 7, reg, value);
    }
    pub fn test32(&mut self, a: Reg, b: Reg) {
        self.registers(0, false, &[0x85], a, b);
    }
    pub fn test(&mut self, a: Reg, b: Reg) {
        self.registers(0, true, &[0x85], a, b);
    }
    pub fn not32(&mut self, reg: Reg) {
        self.registers(0, false, &[0xf7], 2, reg);
    }
    /// Shift by `cl`. `kind`: 4 left, 5 logical right, 7 arithmetic right.
    pub fn shift32(&mut self, kind: u8, reg: Reg) {
        self.registers(0, false, &[0xd3], kind, reg);
    }
    pub fn shift_left(&mut self, reg: Reg, bits: u8) {
        self.registers(0, true, &[0xc1], 4, reg);
        self.code.push(bits);
    }
    /// `eax / reg`, remainder in `edx`.
    pub fn idiv32(&mut self, reg: Reg) {
        self.code.push(0x99);
        self.registers(0, false, &[0xf7], 7, reg);
    }
    /// The low byte of `reg` becomes 0 or 1, the rest zero.
    pub fn set(&mut self, cond: Cond, reg: Reg) {
        debug_assert!(reg < 4);
        self.bytes(&[0x0f, 0x90 | cond as u8, 0xc0 | reg]);
        self.registers(0, false, &[0x0f, 0xb6], reg, reg);
    }

    /// Sets only the low byte, and the flags stay.
    pub fn set_keeping(&mut self, cond: Cond, reg: Reg) {
        debug_assert!(reg < 4);
        self.bytes(&[0x0f, 0x90 | cond as u8, 0xc0 | reg]);
    }

    pub fn push(&mut self, reg: Reg) {
        self.prefix(0, false, 0, reg, false);
        self.code.push(0x50 | reg & 7);
    }
    pub fn pop(&mut self, reg: Reg) {
        self.prefix(0, false, 0, reg, false);
        self.code.push(0x58 | reg & 7);
    }
    pub fn ret(&mut self) {
        self.code.push(0xc3);
    }
    pub fn jump_reg(&mut self, reg: Reg) {
        self.registers(0, false, &[0xff], 4, reg);
    }
    pub fn call(&mut self, function: usize) {
        self.imm(RAX, function as u64);
        self.registers(0, false, &[0xff], 2, RAX);
    }
    pub fn jump(&mut self, label: Label) {
        self.code.push(0xe9);
        self.reference(label);
    }
    pub fn jump_if(&mut self, cond: Cond, label: Label) {
        self.bytes(&[0x0f, 0x80 | cond as u8]);
        self.reference(label);
    }
    /// The address of the label into r8.
    pub fn address_r8(&mut self, label: Label) {
        self.bytes(&[0x4c, 0x8d, 0x05]);
        self.reference(label);
    }
    pub fn reference(&mut self, label: Label) {
        self.fixups.push((self.code.len(), label));
        self.bytes(&[0; 4]);
    }

    pub fn load_f64(&mut self, xmm: Reg, base: Reg, disp: i32) {
        self.memory(0xf2, false, &[0x0f, 0x10], xmm, base, disp);
    }
    pub fn store_f64(&mut self, base: Reg, disp: i32, xmm: Reg) {
        self.memory(0xf2, false, &[0x0f, 0x11], xmm, base, disp);
    }
    pub fn mov_f64(&mut self, to: Reg, from: Reg) {
        self.registers(0, false, &[0x0f, 0x28], to, from);
    }
    pub fn math(&mut self, op: u8, to: Reg, from: Reg) {
        self.registers(0xf2, false, &[0x0f, op], to, from);
    }
    pub fn compare_f64(&mut self, a: Reg, b: Reg) {
        self.registers(0x66, false, &[0x0f, 0x2e], a, b);
    }
    pub fn xor_f64(&mut self, to: Reg, from: Reg) {
        self.registers(0x66, false, &[0x0f, 0x57], to, from);
    }
    pub fn bits_to_f64(&mut self, xmm: Reg, reg: Reg) {
        self.registers(0x66, true, &[0x0f, 0x6e], xmm, reg);
    }
    pub fn f64_to_bits(&mut self, reg: Reg, xmm: Reg) {
        self.registers(0x66, true, &[0x0f, 0x7e], xmm, reg);
    }
    /// Truncating. Out of range gives the smallest integer.
    pub fn f64_to_i32(&mut self, reg: Reg, xmm: Reg) {
        self.registers(0xf2, false, &[0x0f, 0x2c], reg, xmm);
    }
    pub fn f64_to_i64(&mut self, reg: Reg, xmm: Reg) {
        self.registers(0xf2, true, &[0x0f, 0x2c], reg, xmm);
    }
    pub fn i32_to_f64(&mut self, xmm: Reg, reg: Reg) {
        self.registers(0xf2, false, &[0x0f, 0x2a], xmm, reg);
    }
    pub fn i64_to_f64(&mut self, xmm: Reg, reg: Reg) {
        self.registers(0xf2, true, &[0x0f, 0x2a], xmm, reg);
    }
}

#[test]
fn encodings_match_the_architecture_manual() {
    let mut a = Asm::default();
    let mut check = |emit: &mut dyn FnMut(&mut Asm), bytes: &[u8]| {
        a.code.clear();
        emit(&mut a);
        assert_eq!(a.code, bytes);
    };
    check(&mut |a| a.load(RAX, R12, -16), &[0x49, 0x8b, 0x44, 0x24, 0xf0]);
    check(&mut |a| a.load(R14, RBX, 0x100), &[0x4c, 0x8b, 0xb3, 0, 1, 0, 0]);
    check(&mut |a| a.store(R13, 8, RDX), &[0x49, 0x89, 0x55, 0x08]);
    check(&mut |a| a.cmp32_mem_imm(R13, 0, 4), &[0x41, 0x83, 0x7d, 0, 4]);
    check(&mut |a| a.inc_mem(RDX, 0), &[0x48, 0xff, 0x42, 0]);
    check(&mut |a| a.imm(RAX, 5), &[0xb8, 5, 0, 0, 0]);
    check(&mut |a| a.imm(R12, 1 << 40), &[0x49, 0xbc, 0, 0, 0, 0, 0, 1, 0, 0]);
    check(&mut |a| a.sub32_imm(R14, 3), &[0x41, 0x83, 0xee, 3]);
    check(&mut |a| a.push(R15), &[0x41, 0x57]);
    check(&mut |a| a.call(1), &[0xb8, 1, 0, 0, 0, 0xff, 0xd0]);
    check(&mut |a| a.jump_reg(RSI), &[0xff, 0xe6]);
    check(&mut |a| a.load_f64(9, R13, 8), &[0xf2, 0x45, 0x0f, 0x10, 0x4d, 8]);
    check(&mut |a| a.math(MULSD, 1, 10), &[0xf2, 0x41, 0x0f, 0x59, 0xca]);
    check(&mut |a| a.compare_f64(14, 2), &[0x66, 0x44, 0x0f, 0x2e, 0xf2]);
    check(&mut |a| a.bits_to_f64(15, RAX), &[0x66, 0x4c, 0x0f, 0x6e, 0xf8]);
    check(&mut |a| a.f64_to_bits(RAX, 3), &[0x66, 0x48, 0x0f, 0x7e, 0xd8]);
    check(&mut |a| a.f64_to_i32(RCX, 8), &[0xf2, 0x41, 0x0f, 0x2c, 0xc8]);
    check(&mut |a| a.indexed(0, false, &[0x8b], RAX, R13, RCX, 0), &[0x41, 0x8b, 0x44, 0x0d, 0]);
    check(&mut |a| a.indexed(0x66, false, &[0x89], 10, R13, RCX, 256), &[0x66, 0x45, 0x89, 0x94, 0x0d, 0, 1, 0, 0]);
    check(&mut |a| a.set(Cond::Equal, RCX), &[0x0f, 0x94, 0xc1, 0x0f, 0xb6, 0xc9]);
}
