//! The CONTEXT record of ARM64 Windows, see docs/arm64-wxe-abi.md.

use crate::arch::arm64::exceptions::ExceptionFrame;
use crate::syscall::handlers::helpers;
use crate::task::scheduler;
use core::mem::{offset_of, size_of};

const ARM64: u32 = 0x0040_0000;
/// FP, LR, SP, PC and the condition flags
const CONTROL: u32 = 1;
/// X0 to X28
const INTEGER: u32 = 2;
const VECTORS: u32 = 4;
const DEBUG: u32 = 8;
/// X18, a part of CONTEXT_ALL. It stays the thread environment block.
const PLATFORM: u32 = 16;
/// Condition flags, the only part of the state that a program may choose.
const CPSR_FLAGS: u32 = 0xf000_0000;
const X18: usize = 18;
const FP: usize = 29;

#[repr(C, align(16))]
#[derive(Clone)]
pub(super) struct Context {
    flags: u32,
    cpsr: u32,
    pub x: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    vectors: [u128; 32],
    fpcr: u32,
    fpsr: u32,
    /// Breakpoints and watchpoints, always zero
    debug: [u32; 30],
}

const _: () = assert!(size_of::<Context>() == 0x390);
const _: () = assert!(offset_of!(Context, x) == 8 && offset_of!(Context, sp) == 0x100);
const _: () = assert!(offset_of!(Context, vectors) == 0x110 && offset_of!(Context, fpcr) == 0x310);

impl Context {
    /// Everything the running program has in its registers.
    pub fn of(frame: &ExceptionFrame) -> Self {
        let mut context = Self {
            flags: ARM64 | CONTROL | INTEGER | VECTORS,
            cpsr: frame.spsr_el1 as u32 & CPSR_FLAGS,
            x: frame.x,
            sp: frame.sp_el0,
            pc: frame.elr_el1,
            vectors: [0; 32],
            fpcr: 0,
            fpsr: 0,
            debug: [0; 30],
        };
        scheduler::with_saved_vectors(|saved| {
            // SAFETY: both are the 32 registers in order, without gaps.
            context.vectors = unsafe { core::mem::transmute(saved.registers) };
            context.fpcr = saved.control as u32;
            context.fpsr = saved.status as u32;
        });
        context
    }

    pub fn read(address: u64) -> Option<Self> {
        if address % 16 != 0 {
            return None;
        }
        let bytes = helpers::copy_user_bytes(address, size_of::<Self>(), size_of::<Self>())?;
        // SAFETY: the copy is complete, and any bits are valid numbers.
        Some(unsafe { bytes.as_ptr().cast::<Self>().read_unaligned() })
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: plain numbers without gaps, checked by the sizes above.
        unsafe { core::slice::from_raw_parts((&raw const *self).cast(), size_of::<Self>()) }
    }

    /// Continue the program with the parts that the record names. False, and
    /// nothing changed, if no program can run like that.
    pub fn apply(&self, frame: &mut ExceptionFrame) -> bool {
        let known = ARM64 | CONTROL | INTEGER | VECTORS | DEBUG | PLATFORM;
        if self.flags & ARM64 == 0 || self.flags & !known != 0 {
            return false;
        }
        if self.flags & CONTROL != 0 {
            let stack = self.sp.checked_sub(1).is_some_and(|last| helpers::is_valid_user_ptr(last, 1));
            if self.pc % 4 != 0 || self.sp % 16 != 0 || !stack || !helpers::is_valid_user_ptr(self.pc, 4) {
                return false;
            }
            frame.x[FP..].copy_from_slice(&self.x[FP..]);
            frame.sp_el0 = self.sp;
            frame.elr_el1 = self.pc;
            frame.spsr_el1 = (self.cpsr & CPSR_FLAGS) as u64;
        }
        if self.flags & INTEGER != 0 {
            frame.x[..FP].copy_from_slice(&self.x[..FP]);
        }
        frame.x[X18] = scheduler::current_thread_windows_gs_base();
        if self.flags & VECTORS != 0 {
            scheduler::with_saved_vectors(|saved| {
                // SAFETY: as in `of`.
                saved.registers = unsafe { core::mem::transmute(self.vectors) };
                saved.control = self.fpcr as u64;
                saved.status = self.fpsr as u64;
            });
        }
        true
    }
}
