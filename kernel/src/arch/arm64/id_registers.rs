//! Linux programs may read the identification registers of the processor with
//! MRS, as HWCAP_CPUID promises. The processor refuses that to programs, so
//! the kernel answers. Like in hwcap.rs, only what every processor can do and
//! the kernel preserves is visible. Everything else reads as absent.

use core::sync::atomic::{AtomicU64, Ordering};

const ISAR0: usize = 0;
const ISAR1: usize = 1;
const PFR0: usize = 2;
const MMFR2: usize = 3;
const MMFR1: usize = 4;

/// First bits of the visible fields, each four bits wide and unsigned.
const VISIBLE: [&[u32]; 5] = [
    &[4, 8, 12, 16, 20, 28, 32, 36, 40, 44, 48, 52, 60],
    // Without pointer authentication.
    &[0, 12, 16, 20, 32, 36, 44, 48, 52],
    &[],
    &[32], // unaligned atomic access
    &[44], // further settings in FPCR
];
/// Fields of PFR0 where 15 means absent: floating point and AdvSIMD.
const SIGNED: [u32; 2] = [16, 20];

/// What two processors have in common.
fn common(register: usize, a: u64, b: u64) -> u64 {
    let field = |value: u64, first: u32| value >> first & 15;
    let mut both = 0;
    for &first in VISIBLE[register] {
        both |= field(a, first).min(field(b, first)) << first;
    }
    if register == PFR0 {
        for first in SIGNED {
            let signed = |value: u64| (field(value, first) << 60) as i64 >> 60;
            both |= (signed(a).min(signed(b)) as u64 & 15) << first;
        }
    }
    both
}

/// The highest values of all fields, before any processor told its own.
static COMMON: [AtomicU64; 5] = [
    AtomicU64::new(u64::MAX),
    AtomicU64::new(u64::MAX),
    AtomicU64::new(0x77 << 16),
    AtomicU64::new(u64::MAX),
    AtomicU64::new(u64::MAX),
];

fn include(values: [u64; 5]) {
    for (register, value) in values.into_iter().enumerate() {
        let _ = COMMON[register].fetch_update(Ordering::AcqRel, Ordering::Acquire,
            |old| Some(common(register, old, value)));
    }
}

pub(super) fn include_cpu() {
    let (isar0, isar1, pfr0, mmfr2, mmfr1): (u64, u64, u64, u64, u64);
    // SAFETY: read-only processor identification registers at EL1.
    unsafe {
        core::arch::asm!(
            "mrs {}, id_aa64isar0_el1",
            "mrs {}, id_aa64isar1_el1",
            "mrs {}, id_aa64pfr0_el1",
            "mrs {}, id_aa64mmfr2_el1",
            "mrs {}, id_aa64mmfr1_el1",
            out(reg) isar0, out(reg) isar1, out(reg) pfr0, out(reg) mmfr2, out(reg) mmfr1,
            options(nomem, nostack, preserves_flags),
        );
    }
    include([isar0, isar1, pfr0, mmfr2, mmfr1]);
}

/// A processor that did not report in time may lack everything.
pub(super) fn missing_cpu() {
    include([0, 0, 0xff << 16, 0, 0]);
}

/// One MRS of a register with op0 = 3, op1 = 0 and CRn = 0.
#[derive(Debug, PartialEq)]
struct Read {
    crm: u32,
    op2: u32,
    target: usize,
}

impl Read {
    fn of_instruction(code: u32) -> Option<Self> {
        (code & 0xffff_f000 == 0xd538_0000).then_some(Self {
            crm: code >> 8 & 15,
            op2: code >> 5 & 7,
            target: (code & 31) as usize,
        })
    }

    /// Newer processors describe the instruction themselves.
    fn of_syndrome(iss: u32) -> Option<Self> {
        // op0 = 3, op1 = 0, CRn = 0 and the direction of a read.
        (iss & 0x31_fc01 == 0x30_0001).then_some(Self {
            crm: iss >> 1 & 15,
            op2: iss >> 17 & 7,
            target: (iss >> 5 & 31) as usize,
        })
    }

    /// The same registers as Linux. None for all others.
    fn value(&self, midr: u64) -> Option<u64> {
        let common = |register: usize| COMMON[register].load(Ordering::Acquire);
        Some(match (self.crm, self.op2) {
            (0, 0) => midr,
            (0, 5) => 1 << 31, // MPIDR without a position
            (0, 6) => 0,
            // Programs run in 64-bit mode only, and so does the kernel.
            (4, 0) => common(PFR0) | 0x11,
            (6, 0) => common(ISAR0),
            (6, 1) => common(ISAR1),
            // Page sizes stay unknown to programs.
            (7, 0) => 0xff00_0000,
            (7, 1) => common(MMFR1),
            (7, 2) => common(MMFR2),
            (2..=7, _) => 0,
            _ => return None,
        })
    }
}

/// Answer such an instruction of a Linux, Android or macOS program, or of the
/// translator for x64, and continue behind it.
/// Once a debugger can step through programs here, this has to end its step.
#[cfg(not(test))]
pub(super) fn answer(frame: &mut super::exceptions::ExceptionFrame, esr: u64) -> bool {
    /// Expected kind of the next jump, which this instruction ends.
    const BTYPE: u64 = 3 << 10;
    let class = esr >> 26 & 0x3f;
    if !matches!(class, 0x00 | 0x18) {
        return false;
    }
    // On Windows only the translator for x64 asks, which runs without DLLs.
    if !crate::task::scheduler::current_thread_abi().is_linux() && !crate::syscall::windows::faults::in_translator() {
        return false;
    }
    let read = if class == 0x18 {
        Read::of_syndrome(esr as u32 & 0x01ff_ffff)
    } else {
        let mut code = [0u8; 4];
        let at = frame.elr_el1;
        // SAFETY: `code` has room for the instruction, and a program runs in
        // the lower half. A page that is gone meanwhile only fails the copy.
        let copied = at < 1 << 47
            && unsafe { crate::memory::user_copy::copy(code.as_mut_ptr(), at as *const u8, code.len()) };
        copied.then(|| Read::of_instruction(u32::from_le_bytes(code))).flatten()
    };
    let Some(read) = read else { return false };
    let midr: u64;
    // SAFETY: a read-only register.
    unsafe {
        core::arch::asm!("mrs {}, midr_el1", out(reg) midr, options(nomem, nostack, preserves_flags));
    }
    let Some(value) = read.value(midr) else { return false };
    // Register 31 is the zero register.
    if read.target < 31 {
        frame.x[read.target] = value;
    }
    frame.elr_el1 += 4;
    frame.spsr_el1 &= !BTYPE;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_descriptions_of_an_instruction() {
        // mrs x7, id_aa64isar1_el1
        let read = Some(Read { crm: 6, op2: 1, target: 7 });
        assert_eq!(Read::of_instruction(0xd538_0627), read);
        assert_eq!(Read::of_syndrome(3 << 20 | 1 << 17 | 7 << 5 | 6 << 1 | 1), read);
        // msr, another op1, another CRn, and a permanently undefined one.
        for code in [0xd518_0627, 0xd539_0627, 0xd538_1027, 0] {
            assert_eq!(Read::of_instruction(code), None);
        }
        for iss in [3 << 20 | 6 << 1, 3 << 20 | 1 << 14 | 1, 3 << 20 | 1 << 10 | 1, 2 << 20 | 1] {
            assert_eq!(Read::of_syndrome(iss), None);
        }
    }

    #[test]
    fn only_common_and_preserved_features() {
        // Bit 5 and the atomics on one processor only.
        assert_eq!(common(ISAR0, 0x20_0020, 0x20), 0x20);
        // No pointer authentication.
        assert_eq!(common(ISAR1, 0x30_0110, 0x20_0110), 0x20_0000);
        // SVE is hidden, half precision needs both, absent stays absent.
        assert_eq!(common(PFR0, 1 << 32 | 0x11 << 16, 0x01 << 16), 0x01 << 16);
        assert_eq!(common(PFR0, 0xff << 16, 0x11 << 16), 0xff << 16);
    }

    #[test]
    fn registers_like_linux() {
        let value = |crm, op2| Read { crm, op2, target: 0 }.value(0x410f_d083);
        assert_eq!(value(0, 0), Some(0x410f_d083));
        assert_eq!(value(0, 5), Some(1 << 31));
        assert_eq!((value(4, 4), value(7, 7)), (Some(0), Some(0)));
        assert_eq!((value(0, 1), value(1, 0), value(8, 0)), (None, None, None));
    }
}
