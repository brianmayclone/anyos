//! The CONTEXT record of ARM64 Windows, see docs/arm64-wxe-abi.md.

use crate::arch::arm64::exceptions::ExceptionFrame;
use crate::syscall::handlers::helpers;
use crate::task::scheduler::{self, SavedVectors};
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
/// The program asks in what state the thread is.
const STATE_REQUEST: u32 = 0x4000_0000;
const STATE_REPORTED: u32 = 0x8000_0000;
const STATE_IN_CALL: u32 = 0x1000_0000;
/// These bits report and select nothing.
const STATE: u32 = 0xfc00_0000;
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
        let mut context = Self::take(frame, None);
        scheduler::with_saved_vectors(|saved| context = Self::take(frame, Some(saved)));
        context
    }

    pub fn take(frame: &ExceptionFrame, saved: Option<&SavedVectors>) -> Self {
        Self {
            flags: ARM64 | CONTROL | INTEGER | VECTORS,
            cpsr: frame.spsr_el1 as u32 & CPSR_FLAGS,
            x: frame.x,
            sp: frame.sp_el0,
            pc: frame.elr_el1,
            // SAFETY: both are the 32 registers in order, without gaps.
            vectors: saved.map_or([0; 32], |saved| unsafe { core::mem::transmute(saved.registers) }),
            fpcr: saved.map_or(0, |saved| saved.control as u32),
            fpsr: saved.map_or(0, |saved| saved.status as u32),
            debug: [0; 30],
        }
    }

    /// Registers of a thread before its first instruction.
    pub fn unstarted(pc: u64, sp: u64, teb: u64) -> Self {
        let mut context = Self {
            flags: ARM64 | CONTROL | INTEGER | VECTORS,
            cpsr: 0, x: [0; 31], sp, pc, vectors: [0; 32], fpcr: 0, fpsr: 0, debug: [0; 30],
        };
        context.x[X18] = teb;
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

    pub fn is_native(&self) -> bool {
        self.flags & ARM64 != 0
    }

    /// Whether a program can run with the parts that the record names.
    pub fn is_valid(&self) -> bool {
        let known = ARM64 | CONTROL | INTEGER | VECTORS | DEBUG | PLATFORM | STATE;
        if !self.is_native() || self.flags & !known != 0 {
            return false;
        }
        let stack = self.sp.checked_sub(1).is_some_and(|last| helpers::is_valid_user_ptr(last, 1));
        self.flags & CONTROL == 0
            || self.pc % 4 == 0 && self.sp % 16 == 0 && stack && helpers::is_valid_user_ptr(self.pc, 4)
    }

    /// Whether the record switches a breakpoint or watchpoint on.
    pub fn sets_breakpoints(&self) -> bool {
        let controls = self.debug[..8].iter().chain(&self.debug[24..26]);
        self.flags & DEBUG != 0 && controls.fold(0, |all, one| all | one) & 1 != 0
    }

    /// Entry and stack of a thread that has not started, `now` if the record
    /// does not name them. None if it changes other registers.
    pub fn new_start(&self, now: (u64, u64)) -> Option<(u64, u64)> {
        let general = |i: &usize| *i != X18 && (self.flags & if *i < FP { INTEGER } else { CONTROL }) != 0;
        let empty = (0..self.x.len()).filter(general).all(|i| self.x[i] == 0)
            && (self.flags & VECTORS == 0 || self.vectors == [0; 32] && self.fpcr == 0);
        empty.then_some(if self.flags & CONTROL != 0 { (self.pc, self.sp) } else { now })
    }

    /// Copy the parts that this record asks for. The others stay as they are.
    pub fn fill(&mut self, from: &Self, in_call: bool) {
        if self.flags & CONTROL != 0 {
            self.x[FP..].copy_from_slice(&from.x[FP..]);
            (self.sp, self.pc, self.cpsr) = (from.sp, from.pc, from.cpsr);
        }
        if self.flags & INTEGER != 0 {
            self.x[..FP].copy_from_slice(&from.x[..FP]);
        }
        if self.flags & PLATFORM != 0 {
            self.x[X18] = from.x[X18];
        }
        if self.flags & VECTORS != 0 {
            (self.vectors, self.fpcr, self.fpsr) = (from.vectors, from.fpcr, from.fpsr);
        }
        if self.flags & DEBUG != 0 {
            self.debug = [0; 30];
        }
        let request = self.flags & STATE_REQUEST;
        self.flags &= ARM64 | CONTROL | INTEGER | VECTORS | DEBUG | PLATFORM;
        if request != 0 {
            self.flags |= request | STATE_REPORTED | if in_call { STATE_IN_CALL } else { 0 };
        }
    }

    /// Continue the program with the parts that the record names. False, and
    /// nothing changed, if no program can run like that.
    pub fn apply(&self, frame: &mut ExceptionFrame) -> bool {
        let valid = self.is_valid();
        if valid {
            let teb = scheduler::current_thread_windows_gs_base();
            scheduler::with_saved_vectors(|saved| self.put(frame, saved, teb));
        }
        valid
    }

    /// Only for a valid record.
    pub fn put(&self, frame: &mut ExceptionFrame, saved: &mut SavedVectors, teb: u64) {
        if self.flags & CONTROL != 0 {
            frame.x[FP..].copy_from_slice(&self.x[FP..]);
            frame.sp_el0 = self.sp;
            frame.elr_el1 = self.pc;
            frame.spsr_el1 = (self.cpsr & CPSR_FLAGS) as u64;
        }
        if self.flags & INTEGER != 0 {
            frame.x[..FP].copy_from_slice(&self.x[..FP]);
        }
        frame.x[X18] = teb;
        if self.flags & VECTORS != 0 {
            // SAFETY: as in `take`.
            saved.registers = unsafe { core::mem::transmute(self.vectors) };
            saved.control = self.fpcr as u64;
            saved.status = self.fpsr as u64;
        }
    }
}
