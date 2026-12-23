//! Instructions that compute with a device register in one step, such as
//! `or dword [apic + 0xf0], 0x1ff`. The device sees a read and a write.
use libavm::AvmRegs;

use super::{
    checked_len, decode_reg, modrm_memory_len, operand_width, read_immediate, read_register,
    write_register, Register,
};

const CF: u64 = 1;
const PF: u64 = 1 << 2;
const AF: u64 = 1 << 4;
const ZF: u64 = 1 << 6;
const SF: u64 = 1 << 7;
const OF: u64 = 1 << 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Or,
    Adc,
    Sbb,
    And,
    Sub,
    Xor,
    Cmp,
    Test,
    Exchange,
}

const GROUP1: [Op; 8] = [Op::Add, Op::Or, Op::Adc, Op::Sbb, Op::And, Op::Sub, Op::Xor, Op::Cmp];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Alu {
    op: Op,
    /// The other operand is this register instead of an immediate value.
    register: Option<Register>,
    /// The register receives the result, not the device.
    to_register: bool,
    value: u64,
    pub(super) width: u8,
    pub(super) instruction_len: u32,
}

/// What the device and the CPU get after the device was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Outcome {
    pub(super) store: Option<u64>,
    pub(super) rflags: u64,
}

pub(super) fn decode(bytes: &[u8], regs: &AvmRegs, long_mode: bool) -> Option<Alu> {
    let bytes = &bytes[..bytes.len().min(15)];
    let (mut index, mut operand16, mut address16, mut rex) = (0, false, false, 0);
    loop {
        match *bytes.get(index)? {
            0x66 => operand16 = true,
            0x67 => address16 = true,
            // Virtual CPUs take turns, so every access is already atomic.
            0xf0 | 0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 => {}
            byte @ 0x40..=0x4f if long_mode => rex = byte,
            _ => break,
        }
        index += 1;
    }
    let opcode = bytes[index];
    let modrm_at = index + 1;
    let modrm = *bytes.get(modrm_at)?;
    let field = (modrm >> 3) & 7;
    let byte = opcode & 1 == 0;
    let width = if byte { 1 } else { operand_width(operand16, rex, long_mode) };
    let end = modrm_memory_len(bytes, modrm_at, address16 && !long_mode)?;
    let with_register = |op, to_register| {
        let register = decode_reg(field, rex, byte);
        Alu {
            op,
            register: Some(register),
            to_register,
            value: read_register(regs, register, width),
            width,
            instruction_len: end as u32,
        }
    };
    let with_immediate = |op, size: usize| {
        let after = checked_len(bytes, end, size)?;
        let raw = read_immediate(&bytes[end..after], size);
        // Immediates are signed and extend to the operand size.
        let unused = 64 - size as u32 * 8;
        let value = (((raw << unused) as i64) >> unused) as u64 & mask(width);
        Some(Alu { op, register: None, to_register: false, value, width, instruction_len: after as u32 })
    };
    match opcode {
        0x00..=0x3f if opcode & 7 < 4 => {
            Some(with_register(GROUP1[opcode as usize >> 3], opcode & 2 != 0))
        }
        0x80 | 0x83 => with_immediate(GROUP1[field as usize], 1),
        0x81 => with_immediate(GROUP1[field as usize], width.min(4) as usize),
        0x84 | 0x85 => Some(with_register(Op::Test, false)),
        0x86 | 0x87 => Some(with_register(Op::Exchange, false)),
        0xf6 | 0xf7 if field < 2 => with_immediate(Op::Test, width.min(4) as usize),
        _ => None,
    }
}

fn mask(width: u8) -> u64 {
    u64::MAX >> (64 - width as u32 * 8)
}

impl Alu {
    /// Compute with the value `device` had. Results for a register go there.
    pub(super) fn apply(&self, device: u64, regs: &mut AvmRegs, rflags: u64) -> Outcome {
        let mask = mask(self.width);
        let sign = (mask >> 1) + 1;
        let device = device & mask;
        if self.op == Op::Exchange {
            if let Some(register) = self.register {
                write_register(regs, register, self.width, device);
            }
            return Outcome { store: Some(self.value), rflags };
        }
        let (a, b) = if self.to_register { (self.value, device) } else { (device, self.value) };
        let carry = rflags & CF;
        let (result, cf, of) = match self.op {
            Op::Add | Op::Adc => {
                let carry = if self.op == Op::Adc { carry } else { 0 };
                let wide = a as u128 + b as u128 + carry as u128;
                let result = wide as u64 & mask;
                (result, wide > mask as u128, (a ^ result) & (b ^ result) & sign != 0)
            }
            Op::Sub | Op::Cmp | Op::Sbb => {
                let borrow = if self.op == Op::Sbb { carry } else { 0 };
                let result = a.wrapping_sub(b).wrapping_sub(borrow) & mask;
                let below = (a as u128) < b as u128 + borrow as u128;
                (result, below, (a ^ b) & (a ^ result) & sign != 0)
            }
            Op::Or => (a | b, false, false),
            Op::Xor => (a ^ b, false, false),
            Op::And | Op::Test | Op::Exchange => (a & b, false, false),
        };
        let logic = matches!(self.op, Op::Or | Op::Xor | Op::And | Op::Test);
        let mut flags = rflags & !(CF | PF | AF | ZF | SF | OF);
        for (set, flag) in [
            (cf, CF),
            ((result as u8).count_ones() % 2 == 0, PF),
            (!logic && (a ^ b ^ result) & 0x10 != 0, AF),
            (result == 0, ZF),
            (result & sign != 0, SF),
            (of, OF),
        ] {
            if set {
                flags |= flag;
            }
        }
        let discard = matches!(self.op, Op::Cmp | Op::Test);
        if self.to_register && !discard {
            if let Some(register) = self.register {
                write_register(regs, register, self.width, result);
            }
        }
        Outcome { store: (!self.to_register && !discard).then_some(result), rflags: flags }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(bytes: &[u8], regs: &mut AvmRegs, device: u64, flags: u64) -> (Outcome, u32) {
        let alu = decode(bytes, regs, true).unwrap();
        (alu.apply(device, regs, flags), alu.instruction_len)
    }

    #[test]
    fn enables_the_interrupt_controller() {
        let code = [0x81, 0x0c, 0x25, 0xf0, 0x00, 0x10, 0xd0, 0xff, 0x01, 0x00, 0x00, 0xc7];
        let (out, len) = run(&code, &mut AvmRegs::default(), 0x1000, CF | OF);
        assert_eq!((out.store, len), (Some(0x11ff), 11));
        assert_eq!(out.rflags, PF);
    }

    #[test]
    fn compares_and_tests_without_a_write() {
        // cmp dword [rax], 5 / test dword [rax], ecx / cmp ecx, [rax]
        let mut regs = AvmRegs { rcx: 0x1000, ..Default::default() };
        let (out, len) = run(&[0x83, 0x38, 0x05], &mut regs, 5, 0);
        assert_eq!((out.store, out.rflags, len), (None, ZF | PF, 3));
        assert_eq!(run(&[0x85, 0x08], &mut regs, 0x1000, 0).0, Outcome { store: None, rflags: PF });
        let (out, _) = run(&[0x3b, 0x08], &mut regs, 0x2000, 0);
        assert_eq!((out.store, out.rflags), (None, CF | SF | PF));
        assert_eq!(regs.rcx, 0x1000);
    }

    #[test]
    fn signed_immediates_and_registers_as_target() {
        // and dword [rax], -2 / or rcx, [rax] / sub word [rax], 1
        let mut regs = AvmRegs { rcx: 1 << 40, ..Default::default() };
        assert_eq!(run(&[0x83, 0x20, 0xfe], &mut regs, 0xffff_ffff, 0).0.store, Some(0xffff_fffe));
        assert_eq!(run(&[0x48, 0x0b, 0x08], &mut regs, 6, 0).0.store, None);
        assert_eq!(regs.rcx, 1 << 40 | 6);
        let (out, len) = run(&[0x66, 0x83, 0x28, 0x01], &mut regs, 0x8000, 0);
        assert_eq!((out.store, len), (Some(0x7fff), 4));
        assert_eq!(out.rflags, OF | AF | PF);
    }

    #[test]
    fn carries_and_exchanges() {
        // adc dword [rax], ecx / lock xchg [rax], ecx
        let mut regs = AvmRegs { rcx: 0xffff_ffff, ..Default::default() };
        let (out, _) = run(&[0x11, 0x08], &mut regs, 0, CF);
        assert_eq!((out.store, out.rflags), (Some(0), CF | PF | AF | ZF));
        let (out, len) = run(&[0xf0, 0x87, 0x08], &mut regs, 7, SF);
        assert_eq!((out, len), (Outcome { store: Some(0xffff_ffff), rflags: SF }, 3));
        assert_eq!(regs.rcx, 7);
    }

    #[test]
    fn leaves_other_instructions_alone() {
        let regs = AvmRegs::default();
        for code in [&[0x8b, 0x08][..], &[0xf7, 0x18], &[0x81, 0xc9, 1, 0, 0, 0], &[0x0f, 0xb6, 0x01], &[0x81, 0x08, 1]] {
            assert_eq!(decode(code, &regs, true), None);
        }
    }
}
