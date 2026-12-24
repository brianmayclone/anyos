//! 3DNow! for processors that no longer have it.
//!
//! AMD dropped the instructions in 2011. Older programs still use them on any
//! processor that reports AMD, so each one raises an invalid opcode. This
//! module carries it out instead. Results are fully rounded where the hardware
//! returned an approximation, which its refinement instructions then keep.

/// One decoded instruction. `len` is its whole size.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Insn {
    op: Op,
    reg: usize,
    rm: Rm,
    len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Now(u8),
    /// FEMMS: every register is free for the FPU again.
    Leave,
    /// PREFETCH and PREFETCHW are hints.
    Hint,
    /// Common MMX instructions between the others, by their second byte.
    /// Handling them here saves an exception for each further instruction.
    Mmx(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Rm {
    Mmx(usize),
    Gpr(usize),
    Mem(u64),
}

/// Register numbers follow the instruction encoding: 0 is RAX, 4 is RSP.
fn decode(code: &[u8], rip: u64, long: bool, gpr: &[u64; 16]) -> Option<Insn> {
    let mut at = 0;
    let mut rex = 0;
    if long && code.first()? & 0xf0 == 0x40 {
        rex = code[0];
        at = 1;
    }
    if *code.get(at)? != 0x0f {
        return None;
    }
    let second = *code.get(at + 1)?;
    at += 2;
    let op = match second {
        0x0e => return Some(Insn { op: Op::Leave, reg: 0, rm: Rm::Mmx(0), len: at }),
        0x0f => Op::Now(0),
        0x0d => Op::Hint,
        // A 64-bit MOVD uses the same bytes with REX.W.
        0x6e | 0x7e if rex & 8 != 0 => return None,
        0x6e | 0x7e | 0x6f | 0x7f | 0x62 | 0x6a | 0xdb | 0xdf | 0xeb | 0xef => Op::Mmx(second),
        _ => return None,
    };
    let modrm = *code.get(at)?;
    at += 1;
    let reg = usize::from(modrm >> 3 & 7);
    let low = usize::from(modrm & 7);
    let mode = modrm >> 6;
    let suffix = usize::from(second == 0x0f);
    let rm = if mode == 3 {
        match second {
            0x0d => return None,
            0x6e | 0x7e => Rm::Gpr(low | usize::from(rex & 1) << 3),
            _ => Rm::Mmx(low),
        }
    } else {
        let mut address = 0u64;
        let mut absolute = false;
        let mut relative = false;
        if low == 4 {
            let sib = *code.get(at)?;
            at += 1;
            let index = usize::from(sib >> 3 & 7) | usize::from(rex >> 1 & 1) << 3;
            if index != 4 {
                address = gpr[index] << (sib >> 6);
            }
            if sib & 7 == 5 && mode == 0 {
                absolute = true;
            } else {
                address = address.wrapping_add(gpr[usize::from(sib & 7) | usize::from(rex & 1) << 3]);
            }
        } else if low == 5 && mode == 0 {
            absolute = true;
            relative = long;
        } else {
            address = gpr[low | usize::from(rex & 1) << 3];
        }
        if mode == 1 {
            address = address.wrapping_add(*code.get(at)? as i8 as u64);
            at += 1;
        } else if mode == 2 || absolute {
            let bytes = code.get(at..at + 4)?;
            address = address.wrapping_add(i32::from_le_bytes(bytes.try_into().ok()?) as u64);
            at += 4;
        }
        if relative {
            address = address.wrapping_add(rip.wrapping_add((at + suffix) as u64));
        }
        Rm::Mem(if long { address } else { address & 0xffff_ffff })
    };
    let op = if suffix == 1 {
        let kind = *code.get(at)?;
        at += 1;
        Op::Now(kind)
    } else {
        op
    };
    Some(Insn { op, reg, rm, len: at })
}

/// Register number, operand and size of an instruction whose second opcode byte
/// is at `second`. It is read as MOVD, which has the same operands.
pub(super) fn operand(code: &mut [u8], second: usize, rip: u64, long: bool, gpr: &[u64; 16]) -> Option<(usize, Rm, usize)> {
    *code.get_mut(second)? = 0x6e;
    decode(code, rip, long, gpr).map(|i| (i.reg, i.rm, i.len))
}

/// 3DNow! has no infinities and no denormals: results stay at the largest
/// number or become zero.
fn pack(v: f32) -> u32 {
    let bits = v.to_bits();
    let sign = bits & 0x8000_0000;
    match bits >> 23 & 255 {
        0 => sign,
        255 => sign | 0x7f7f_ffff,
        _ => bits,
    }
}

fn unpack(bits: u32) -> f32 {
    f32::from_bits(if bits >> 23 & 255 == 0 { bits & 0x8000_0000 } else { bits })
}

/// 1/sqrt(|v|) with the sign of `v`.
fn inverse_root(v: f32) -> f32 {
    let sign = v.to_bits() & 0x8000_0000;
    let bits = v.to_bits() & 0x7fff_ffff;
    if bits == 0 {
        return f32::from_bits(sign | 0x7f7f_ffff);
    }
    let x = f64::from(f32::from_bits(bits));
    let mut y = f64::from_bits(0x5fe6_eb50_c7b5_37a9 - (x.to_bits() >> 1));
    for _ in 0..4 {
        y *= 1.5 - 0.5 * x * y * y;
    }
    f32::from_bits(sign | (y as f32).to_bits())
}

fn words(a: u64, b: u64, f: impl Fn(u16, u16) -> u16) -> u64 {
    (0..4).fold(0, |out, i| {
        out | u64::from(f((a >> (16 * i)) as u16, (b >> (16 * i)) as u16)) << (16 * i)
    })
}

/// Destination `d`, source `s`. Returns None for an unknown suffix.
fn calculate(op: u8, d: u64, s: u64) -> Option<u64> {
    let (d0, d1) = (d as u32, (d >> 32) as u32);
    let (s0, s1) = (s as u32, (s >> 32) as u32);
    let join = |a: u32, b: u32| u64::from(a) | u64::from(b) << 32;
    let (fd0, fd1, fs0, fs1) = (unpack(d0), unpack(d1), unpack(s0), unpack(s1));
    let float = |a: f32, b: f32| join(pack(a), pack(b));
    let mask = |a: bool, b: bool| join((a as u32).wrapping_neg(), (b as u32).wrapping_neg());
    Some(match op {
        0x0c => float(s0 as i16 as f32, s1 as i16 as f32),
        0x0d => float(s0 as i32 as f32, s1 as i32 as f32),
        // Rust conversions truncate and saturate like PF2IW and PF2ID.
        0x1c => join(fs0 as i16 as u32, fs1 as i16 as u32),
        0x1d => join(fs0 as i32 as u32, fs1 as i32 as u32),
        0x8a => float(fd0 - fd1, fs0 - fs1),
        0x8e => float(fd0 - fd1, fs0 + fs1),
        0x90 => mask(fd0 >= fs0, fd1 >= fs1),
        0x94 => float(if fs0 < fd0 { fs0 } else { fd0 }, if fs1 < fd1 { fs1 } else { fd1 }),
        0x96 => {
            let v = pack(1.0 / fs0);
            join(v, v)
        }
        0x97 => {
            let v = pack(inverse_root(fs0));
            join(v, v)
        }
        0x9a => float(fd0 - fs0, fd1 - fs1),
        0x9e => float(fd0 + fs0, fd1 + fs1),
        0xa0 => mask(fd0 > fs0, fd1 > fs1),
        0xa4 => float(if fs0 > fd0 { fs0 } else { fd0 }, if fs1 > fd1 { fs1 } else { fd1 }),
        // The estimates above are exact. The last step of each documented
        // sequence takes the estimate as its source and returns it.
        0xa6 | 0xa7 | 0xb6 => s,
        0xaa => float(fs0 - fd0, fs1 - fd1),
        0xae => float(fd0 + fd1, fs0 + fs1),
        0xb0 => mask(fd0 == fs0, fd1 == fs1),
        0xb4 => float(fd0 * fs0, fd1 * fs1),
        0xb7 => words(d, s, |a, b| {
            ((i32::from(a as i16) * i32::from(b as i16) + 0x8000) >> 16) as u16
        }),
        0xbb => join(s1, s0),
        0xbf => {
            let (a, b) = (d.to_le_bytes(), s.to_le_bytes());
            u64::from_le_bytes(core::array::from_fn(|i| {
                ((u16::from(a[i]) + u16::from(b[i]) + 1) >> 1) as u8
            }))
        }
        _ => return None,
    })
}

fn mmx(op: u8, d: u64, s: u64) -> u64 {
    match op {
        0x6e => s & 0xffff_ffff,
        0x62 => d & 0xffff_ffff | s << 32,
        0x6a => d >> 32 | s & !0xffff_ffff,
        0xdb => d & s,
        0xdf => !d & s,
        0xeb => d | s,
        0xef => d ^ s,
        _ => s, // MOVQ
    }
}

/// The legacy x87 and SSE state as FXSAVE stores it.
#[repr(C, align(16))]
struct Image([u8; 512]);

impl Image {
    /// MMX registers are physical, the image counts from the stack top. An
    /// MMX instruction moves the top to zero and marks all registers used.
    fn enter(&mut self) {
        let top = usize::from(self.0[3] >> 3 & 7);
        if top != 0 {
            let mut old = [0; 128];
            old.copy_from_slice(&self.0[32..160]);
            for i in 0..8 {
                let from = (i + 8 - top) % 8 * 16;
                self.0[32 + i * 16..48 + i * 16].copy_from_slice(&old[from..from + 16]);
            }
        }
        self.0[3] &= !0x38;
        self.0[4] = 0xff;
    }
    fn get(&self, i: usize) -> u64 {
        u64::from_le_bytes(core::array::from_fn(|n| self.0[32 + i * 16 + n]))
    }
    fn set(&mut self, i: usize, value: u64) {
        let at = 32 + i * 16;
        self.0[at..at + 8].copy_from_slice(&value.to_le_bytes());
        self.0[at + 8..at + 10].fill(0xff);
    }
    fn leave(&mut self) {
        self.0[4] = 0;
    }
}

#[cfg(not(test))]
mod live {
    use super::*;
    use crate::arch::{hal, x86::idt::InterruptFrame};
    use crate::syscall::handlers::helpers::{copy_to_user_bytes, is_user_range_accessible};

    /// Instructions carried out for one exception.
    const RUN: usize = 64;

    fn read<const N: usize>(address: u64) -> Option<[u8; N]> {
        if !is_user_range_accessible(address, N as u64) {
            return None;
        }
        Some(unsafe { core::ptr::read_unaligned(address as *const [u8; N]) })
    }

    /// Run `f` while this thread's registers are the live ones.
    fn with_registers(f: impl FnOnce()) {
        let saved = hal::save_and_disable_interrupts();
        let cr0: u64;
        unsafe { core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack)) };
        if cr0 & 8 != 0 {
            crate::task::scheduler::handle_device_not_available();
        }
        f();
        hal::restore_interrupt_state(saved);
    }

    /// In the order of the instruction encoding
    pub(in super::super) fn registers(f: &InterruptFrame) -> [u64; 16] {
        [f.rax, f.rcx, f.rdx, f.rbx, f.rsp, f.rbp, f.rsi, f.rdi, f.r8, f.r9, f.r10, f.r11,
         f.r12, f.r13, f.r14, f.r15]
    }

    pub(in super::super) fn register(frame: &mut InterruptFrame, n: usize) -> &mut u64 {
        match n {
            0 => &mut frame.rax,
            1 => &mut frame.rcx,
            2 => &mut frame.rdx,
            3 => &mut frame.rbx,
            4 => &mut frame.rsp,
            5 => &mut frame.rbp,
            6 => &mut frame.rsi,
            7 => &mut frame.rdi,
            8 => &mut frame.r8,
            9 => &mut frame.r9,
            10 => &mut frame.r10,
            11 => &mut frame.r11,
            12 => &mut frame.r12,
            13 => &mut frame.r13,
            14 => &mut frame.r14,
            _ => &mut frame.r15,
        }
    }

    pub(in super::super) fn fetch(rip: u64) -> ([u8; 16], usize) {
        if let Some(code) = read::<16>(rip) {
            return (code, 16);
        }
        // The instruction may end right before an unmapped page.
        let mut code = [0; 16];
        let len = (4096 - (rip & 4095)).min(16) as usize;
        if !is_user_range_accessible(rip, len as u64) {
            return (code, 0);
        }
        for (i, byte) in code[..len].iter_mut().enumerate() {
            *byte = unsafe { *((rip + i as u64) as *const u8) };
        }
        (code, len)
    }

    /// Carry out the 3DNow! instruction at RIP and those that follow it.
    pub fn emulate(frame: &mut InterruptFrame) -> bool {
        let long = match frame.cs {
            0x1b => false,
            0x2b => true,
            _ => return false,
        };
        let next = |f: &InterruptFrame| {
            let (code, len) = fetch(f.rip);
            decode(&code[..len], f.rip, long, &registers(f))
        };
        let Some(first) = next(frame) else { return false };
        if matches!(first.op, Op::Mmx(_)) {
            return false;
        }
        let mut image = Image([0; 512]);
        with_registers(|| unsafe {
            core::arch::asm!("fxsave64 [{}]", in(reg) image.0.as_mut_ptr(), options(nostack));
        });
        // A pending x87 exception comes first. Leave that rare case alone.
        if image.0[2] & 0x80 != 0 {
            return false;
        }
        // A debugger that steps sees every instruction.
        let run = if frame.rflags & 0x100 != 0 { 1 } else { RUN };
        let mut insn = Some(first);
        let mut done = 0;
        while let Some(i) = insn {
            if !step(&mut image, frame, i) {
                break;
            }
            frame.rip += i.len as u64;
            if !long {
                frame.rip &= 0xffff_ffff;
            }
            done += 1;
            if done == run {
                break;
            }
            insn = next(frame);
        }
        if done == 0 {
            return false;
        }
        with_registers(|| unsafe {
            core::arch::asm!("fxrstor64 [{}]", in(reg) image.0.as_ptr(), options(nostack));
        });
        true
    }

    fn step(image: &mut Image, frame: &mut InterruptFrame, i: Insn) -> bool {
        // Only change the state once nothing can fail any more.
        let store = matches!(i.op, Op::Mmx(0x7e | 0x7f));
        if matches!(i.op, Op::Leave) {
            image.enter();
            image.leave();
            return true;
        }
        if matches!(i.op, Op::Hint) {
            return true;
        }
        if store {
            image.enter();
            let value = image.get(i.reg);
            return match (i.op, i.rm) {
                (Op::Mmx(0x7e), Rm::Mem(a)) => copy_to_user_bytes(a, &(value as u32).to_le_bytes(), 4),
                (_, Rm::Mem(a)) => copy_to_user_bytes(a, &value.to_le_bytes(), 8),
                (_, Rm::Mmx(n)) => {
                    image.set(n, value);
                    true
                }
                (_, Rm::Gpr(n)) => {
                    *register(frame, n) = value & 0xffff_ffff;
                    true
                }
            };
        }
        let memory = match (i.op, i.rm) {
            (Op::Mmx(0x6e | 0x62), Rm::Mem(a)) => match read::<4>(a) {
                Some(b) => Some(u64::from(u32::from_le_bytes(b))),
                None => return false,
            },
            (_, Rm::Mem(a)) => match read::<8>(a) {
                Some(b) => Some(u64::from_le_bytes(b)),
                None => return false,
            },
            (_, Rm::Gpr(n)) => Some(
                [frame.rax, frame.rcx, frame.rdx, frame.rbx, frame.rsp, frame.rbp, frame.rsi,
                 frame.rdi, frame.r8, frame.r9, frame.r10, frame.r11, frame.r12, frame.r13,
                 frame.r14, frame.r15][n],
            ),
            _ => None,
        };
        // An unknown suffix stays an invalid opcode.
        if matches!(i.op, Op::Now(op) if calculate(op, 0, 0).is_none()) {
            return false;
        }
        image.enter();
        let source = match i.rm {
            Rm::Mmx(n) => image.get(n),
            _ => memory.unwrap_or(0),
        };
        let old = image.get(i.reg);
        let value = match i.op {
            Op::Now(op) => calculate(op, old, source).unwrap_or(old),
            Op::Mmx(op) => mmx(op, old, source),
            _ => old,
        };
        image.set(i.reg, value);
        true
    }
}
#[cfg(not(test))]
pub use live::emulate;
#[cfg(not(test))]
pub(super) use live::{fetch, register, registers};

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(a: f32, b: f32) -> u64 {
        u64::from(a.to_bits()) | u64::from(b.to_bits()) << 32
    }
    fn split(v: u64) -> (f32, f32) {
        (f32::from_bits(v as u32), f32::from_bits((v >> 32) as u32))
    }

    #[test]
    fn arithmetic() {
        let (d, s) = (pair(3.0, -4.0), pair(0.5, 8.0));
        for (op, want) in [
            (0x9e, (3.5, 4.0)), (0x9a, (2.5, -12.0)), (0xaa, (-2.5, 12.0)), (0xb4, (1.5, -32.0)),
            (0xae, (-1.0, 8.5)), (0x8a, (7.0, -7.5)), (0x8e, (7.0, 8.5)), (0x94, (0.5, -4.0)),
            (0xa4, (3.0, 8.0)), (0xbb, (8.0, 0.5)), (0x96, (2.0, 2.0)),
        ] {
            assert_eq!(split(calculate(op, d, s).unwrap()), want, "{op:#x}");
        }
        assert_eq!(calculate(0x90, d, d), Some(u64::MAX));
        assert_eq!(calculate(0xa0, d, s), Some(0xffff_ffff));
        assert_eq!(calculate(0xb0, d, s), Some(0));
        assert_eq!(calculate(0x33, d, s), None);
    }

    #[test]
    fn conversions_truncate_and_saturate() {
        assert_eq!(calculate(0x1d, 0, pair(-2.9, 3e10)), Some(0x7fff_ffff_ffff_fffe));
        assert_eq!(calculate(0x1c, 0, pair(-2.9, 40000.0)), Some(0x0000_7fff_ffff_fffe));
        assert_eq!(split(calculate(0x0d, 0, 0x0000_0005_ffff_fffe).unwrap()), (-2.0, 5.0));
        assert_eq!(split(calculate(0x0c, 0, 0x1234_0005_1234_fffe).unwrap()), (-2.0, 5.0));
    }

    #[test]
    fn limits_replace_infinity_and_denormals() {
        assert_eq!(split(calculate(0xb4, pair(3e38, -3e38), pair(10.0, 10.0)).unwrap()), (f32::MAX, -f32::MAX));
        assert_eq!(calculate(0xb4, pair(1e-38, 0.0), pair(1e-5, 0.0)), Some(0));
        assert_eq!(split(calculate(0x96, 0, 0).unwrap()), (f32::MAX, f32::MAX));
    }

    #[test]
    fn documented_reciprocal_sequences() {
        for v in [0.1f32, 1.0, 2.0, 3.0, 12345.678, 1e-20, 1e20] {
            // PFRCP, PFRCPIT1, PFRCPIT2
            let estimate = calculate(0x96, 0, pair(v, 0.0)).unwrap();
            let step = calculate(0xa6, pair(v, v), estimate).unwrap();
            assert_eq!(split(calculate(0xb6, step, estimate).unwrap()).0, 1.0 / v);
            // PFRSQRT, PFMUL, PFRSQIT1, PFRCPIT2
            let estimate = calculate(0x97, 0, pair(v, 0.0)).unwrap();
            let square = calculate(0xb4, estimate, estimate).unwrap();
            let step = calculate(0xa7, square, pair(v, v)).unwrap();
            let root = split(calculate(0xb6, step, estimate).unwrap()).0;
            assert!((f64::from(root) * f64::from(v).sqrt() - 1.0).abs() < 1.2e-7, "{v}");
        }
    }

    #[test]
    fn integers() {
        assert_eq!(calculate(0xb7, 0x7fff_8000_0002_4000, 0x7fff_8000_4000_0004), Some(0x3fff_4000_0001_0001));
        assert_eq!(calculate(0xbf, 0xff00_0102_0304_0506, 0xff01_0202_0304_0507), Some(0xff01_0202_0304_0507));
    }

    #[test]
    fn addresses() {
        let mut r = [0; 16];
        r[0] = 0x1000;
        r[1] = 0x20;
        r[12] = 0x5000;
        let at = |code: &[u8], long| decode(code, 0x40_0000, long, &r).unwrap();
        // pfadd mm1, [eax+ecx*8+0x10]
        let i = at(&[0x0f, 0x0f, 0x4c, 0xc8, 0x10, 0x9e], false);
        assert_eq!(i, Insn { op: Op::Now(0x9e), reg: 1, rm: Rm::Mem(0x1110), len: 6 });
        // pfmul mm2, mm3 and an absolute 32-bit address
        assert_eq!(at(&[0x0f, 0x0f, 0xd3, 0xb4], false).rm, Rm::Mmx(3));
        let i = at(&[0x0f, 0x0f, 0x05, 0x00, 0x00, 0x00, 0x90, 0xb4], false);
        assert_eq!((i.rm, i.len), (Rm::Mem(0x9000_0000), 8));
        // The same bytes are relative to the next instruction in 64-bit code.
        let i = at(&[0x0f, 0x0f, 0x05, 0x10, 0x00, 0x00, 0x00, 0xb4], true);
        assert_eq!(i.rm, Rm::Mem(0x40_0018));
        let i = at(&[0x41, 0x0f, 0x0f, 0x44, 0x24, 0xf8, 0x9e], true);
        assert_eq!((i.rm, i.len), (Rm::Mem(0x4ff8), 7));
        // A negative offset wraps in 32 bits.
        let i = at(&[0x0f, 0x6f, 0x81, 0xc0, 0xff, 0xff, 0xff], false);
        assert_eq!((i.op, i.rm), (Op::Mmx(0x6f), Rm::Mem(0xffff_ffe0)));
        assert_eq!(decode(&[0x0f, 0x0b], 0, false, &r), None);
        assert_eq!(decode(&[0x0f, 0x0f, 0xc1], 0, false, &r), None);
    }

    #[test]
    fn registers_follow_the_stack_top() {
        let mut image = Image([0; 512]);
        image.0[3] = 6 << 3; // ST(0) is physical register 6
        image.0[32] = 0xaa;
        image.0[32 + 2 * 16] = 0xbb;
        image.enter();
        assert_eq!((image.get(6), image.get(0), image.0[3], image.0[4]), (0xaa, 0xbb, 0, 0xff));
        image.set(1, 7);
        assert_eq!((image.get(1), image.0[56], image.0[57]), (7, 255, 255));
        image.leave();
        assert_eq!(image.0[4], 0);
    }
}
