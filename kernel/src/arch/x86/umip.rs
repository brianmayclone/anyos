//! SGDT, SIDT, SLDT, SMSW and STR in programs.
//!
//! They tell any program where the kernel keeps its tables. UMIP forbids them
//! outside the kernel. A few programs use them all the same, mostly to find
//! out whether they run in a virtual machine, and get the same fixed answers
//! on every computer.

use super::threednow::{operand, Rm};

const GDT: u64 = 0xffff_ffff_fffe_0000;
const IDT: u64 = 0xffff_ffff_ffff_0000;
/// CR0 as every CPU has it while programs run
const CR0: u64 = 0x8005_0033;
const TASK: u64 = 0x40;

#[derive(Debug, PartialEq)]
enum Answer {
    /// Limit and base of a table
    Table(u64),
    /// Two bytes in memory, a register gets more of it
    Word(u64),
}

struct Insn {
    answer: Answer,
    rm: Rm,
    /// Bytes that a register operand receives
    width: usize,
    len: usize,
}

fn decode(code: &[u8], rip: u64, long: bool, gpr: &[u64; 16]) -> Option<Insn> {
    let mut at = 0;
    let mut width = 4;
    loop {
        match *code.get(at)? {
            0x66 => width = 2,
            // The bases of these segments are zero.
            0x26 | 0x2e | 0x36 | 0x3e => {}
            _ => break,
        }
        at += 1;
    }
    let mut plain = [0u8; 15];
    let rest = code.get(at..)?;
    let n = rest.len().min(plain.len());
    plain[..n].copy_from_slice(&rest[..n]);
    let mut op = 0;
    if long && plain[0] & 0xf0 == 0x40 {
        if plain[0] & 8 != 0 {
            width = 8;
            plain[0] &= !8;
        }
        op = 1;
    }
    let second = plain[op + 1];
    if plain[op] != 0x0f || second > 1 {
        return None;
    }
    let (reg, rm, len) = operand(&mut plain[..n], op + 1, rip.wrapping_add(at as u64), long, gpr)?;
    let answer = match (second, reg) {
        (0, 0) => Answer::Word(0),
        (0, 1) => Answer::Word(TASK),
        (1, 0) if matches!(rm, Rm::Mem(_)) => Answer::Table(GDT),
        (1, 1) if matches!(rm, Rm::Mem(_)) => Answer::Table(IDT),
        (1, 4) => Answer::Word(CR0),
        _ => return None,
    };
    Some(Insn { answer, rm, width, len: at + len })
}

/// The bytes that go to memory, and how many
fn bytes(answer: &Answer, long: bool) -> ([u8; 10], usize) {
    let mut out = [0; 10];
    match *answer {
        Answer::Table(base) => {
            out[2..].copy_from_slice(&base.to_le_bytes());
            (out, if long { 10 } else { 6 })
        }
        Answer::Word(v) => {
            out[..2].copy_from_slice(&(v as u16).to_le_bytes());
            (out, 2)
        }
    }
}

fn merged(old: u64, value: u64, width: usize) -> u64 {
    match width {
        2 => old & !0xffff | value & 0xffff,
        _ => value,
    }
}

#[cfg(not(test))]
pub fn emulate(frame: &mut super::idt::InterruptFrame) -> bool {
    let long = match frame.cs {
        0x1b => false,
        0x2b => true,
        _ => return false,
    };
    let gpr = super::threednow::registers(frame);
    let (code, len) = super::threednow::fetch(frame.rip);
    let Some(insn) = decode(&code[..len], frame.rip, long, &gpr) else { return false };
    match (insn.rm, &insn.answer) {
        (Rm::Mem(address), answer) => {
            let (data, n) = bytes(answer, long);
            if !crate::syscall::handlers::helpers::copy_to_user_bytes(address, &data[..n], n) {
                return false;
            }
        }
        (Rm::Gpr(n), Answer::Word(value)) => {
            *super::threednow::register(frame, n) = merged(gpr[n], *value, insn.width);
        }
        _ => return false,
    }
    frame.rip += insn.len as u64;
    if !long {
        frame.rip &= 0xffff_ffff;
    }
    true
}

/// Cases with their addresses and lengths, for the tests of the kernel
#[cfg(feature = "kunit")]
pub fn kunit_check() -> bool {
    let mut gpr = [0u64; 16];
    gpr[0] = 0x1000;
    gpr[4] = 0x7000;
    gpr[9] = 0x9000;
    let at = |code: &[u8], long| decode(code, 0x40_0000, long, &gpr).map(|i| (i.answer, i.rm, i.width, i.len));
    // sgdt [rax]; sidt [rsp+8]; sgdt [rip+0x10]; sldt ax; str r9d; smsw r9; smsw [eax]
    at(&[0x0f, 0x01, 0x00], true) == Some((Answer::Table(GDT), Rm::Mem(0x1000), 4, 3))
        && at(&[0x0f, 0x01, 0x4c, 0x24, 0x08], true) == Some((Answer::Table(IDT), Rm::Mem(0x7008), 4, 5))
        && at(&[0x0f, 0x01, 0x05, 0x10, 0, 0, 0], true) == Some((Answer::Table(GDT), Rm::Mem(0x40_0017), 4, 7))
        && at(&[0x66, 0x0f, 0x00, 0xc0], true) == Some((Answer::Word(0), Rm::Gpr(0), 2, 4))
        && at(&[0x41, 0x0f, 0x00, 0xc9], true) == Some((Answer::Word(TASK), Rm::Gpr(9), 4, 4))
        && at(&[0x49, 0x0f, 0x01, 0xe1], true) == Some((Answer::Word(CR0), Rm::Gpr(9), 8, 4))
        && at(&[0x0f, 0x01, 0x20], false) == Some((Answer::Word(CR0), Rm::Mem(0x1000), 4, 3))
        // LGDT and VMCALL stay forbidden, other instructions are not ours.
        && at(&[0x0f, 0x01, 0x10], true).is_none()
        && at(&[0x0f, 0x01, 0xc1], true).is_none()
        && at(&[0x0f, 0x00, 0x10], true).is_none()
        && at(&[0xf4], true).is_none()
        && merged(0x1234_5678, 0x33, 2) == 0x1234_0033
        && bytes(&Answer::Table(IDT), false) == ([0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], 6)
}
