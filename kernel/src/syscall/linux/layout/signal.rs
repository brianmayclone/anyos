//! Linux AArch64 LP64 signal delivery (asm/ucontext.h, asm/sigcontext.h).
//! This models the FPSIMD-only frame emitted by the host. A signal return
//! must independently validate user-supplied records and processor state.

use core::mem::{align_of, offset_of, size_of};

pub const FPSIMD_MAGIC: u32 = 0x4650_8001;
pub const FRAME_SIZE: usize = size_of::<RtSigFrame>();
/// MINSIGSTKSZ, larger than on x86-64 because of the area for extensions
pub const MINIMUM_STACK: u64 = 5120;

#[repr(C)]
pub struct Stack {
    pub ss_sp: u64,
    pub ss_flags: i32,
    pub pad: u32,
    pub ss_size: u64,
}

#[repr(C)]
pub struct ContextHeader {
    pub magic: u32,
    pub size: u32,
}

#[repr(C, align(16))]
pub struct FpsimdContext {
    pub head: ContextHeader,
    pub fpsr: u32,
    pub fpcr: u32,
    pub vregs: [u128; 32],
}

/// The aligned 4096-byte extension area in sigcontext. Each record occupies
/// a multiple of 16 bytes, including the final empty header and its padding.
#[repr(C, align(16))]
pub struct Extensions {
    pub fpsimd: FpsimdContext,
    pub terminator: ContextHeader,
    pub pad: [u8; 8],
    pub unused: [u8; 4096 - size_of::<FpsimdContext>() - 16],
}

#[repr(C)]
pub struct SigContext {
    pub fault_address: u64,
    pub regs: [u64; 31],
    pub sp: u64,
    pub pc: u64,
    pub pstate: u64,
    pub pad: u64,
    pub reserved: Extensions,
}

#[repr(C)]
pub struct UContext {
    pub uc_flags: u64,
    pub uc_link: u64,
    pub uc_stack: Stack,
    pub uc_sigmask: u64,
    // Linux uses one mask word and leaves room for libc's 1024-bit sigset_t.
    pub unused: [u8; 120],
    pub pad: u64,
    pub uc_mcontext: SigContext,
}

#[repr(C)]
pub struct RtSigFrame {
    pub info: [u8; 128],
    pub uc: UContext,
}

impl RtSigFrame {
    /// Fill in siginfo, stack state, mask and saved registers before delivery.
    /// The empty alternate stack starts disabled (SS_DISABLE).
    pub const EMPTY: Self = Self {
        info: [0; 128],
        uc: UContext {
            uc_flags: 0,
            uc_link: 0,
            uc_stack: Stack { ss_sp: 0, ss_flags: 2, pad: 0, ss_size: 0 },
            uc_sigmask: 0,
            unused: [0; 120],
            pad: 0,
            uc_mcontext: SigContext {
                fault_address: 0,
                regs: [0; 31],
                sp: 0,
                pc: 0,
                pstate: 0,
                pad: 0,
                reserved: Extensions {
                    fpsimd: FpsimdContext {
                        head: ContextHeader {
                            magic: FPSIMD_MAGIC,
                            size: size_of::<FpsimdContext>() as u32,
                        },
                        fpsr: 0,
                        fpcr: 0,
                        vregs: [0; 32],
                    },
                    terminator: ContextHeader { magic: 0, size: 0 },
                    pad: [0; 8],
                    unused: [0; 4096 - size_of::<FpsimdContext>() - 16],
                },
            },
        },
    };
}

const _: () = {
    assert!(size_of::<Stack>() == 24);
    assert!(offset_of!(Stack, ss_sp) == 0);
    assert!(offset_of!(Stack, ss_flags) == 8);
    assert!(offset_of!(Stack, ss_size) == 16);
    assert!(size_of::<ContextHeader>() == 8);
    assert!(offset_of!(ContextHeader, size) == 4);
    assert!(size_of::<FpsimdContext>() == 528);
    assert!(align_of::<FpsimdContext>() == 16);
    assert!(offset_of!(FpsimdContext, head) == 0);
    assert!(offset_of!(FpsimdContext, fpsr) == 8);
    assert!(offset_of!(FpsimdContext, fpcr) == 12);
    assert!(offset_of!(FpsimdContext, vregs) == 16);
    assert!(size_of::<Extensions>() == 4096);
    assert!(offset_of!(Extensions, fpsimd) == 0);
    assert!(offset_of!(Extensions, terminator) == 528);
    assert!(offset_of!(Extensions, unused) == 544);
    assert!(size_of::<SigContext>() == 4384);
    assert!(align_of::<SigContext>() == 16);
    assert!(offset_of!(SigContext, fault_address) == 0);
    assert!(offset_of!(SigContext, regs) == 8);
    assert!(offset_of!(SigContext, sp) == 256);
    assert!(offset_of!(SigContext, pc) == 264);
    assert!(offset_of!(SigContext, pstate) == 272);
    assert!(offset_of!(SigContext, reserved) == 288);
    assert!(size_of::<UContext>() == 4560);
    assert!(offset_of!(UContext, uc_flags) == 0);
    assert!(offset_of!(UContext, uc_link) == 8);
    assert!(offset_of!(UContext, uc_stack) == 16);
    assert!(offset_of!(UContext, uc_sigmask) == 40);
    assert!(offset_of!(UContext, uc_mcontext) == 176);
    assert!(FRAME_SIZE == 4688);
    assert!(align_of::<RtSigFrame>() == 16);
    assert!(offset_of!(RtSigFrame, info) == 0);
    assert!(offset_of!(RtSigFrame, uc) == 128);
    assert!(offset_of!(RtSigFrame, uc.uc_mcontext.reserved.fpsimd) == 592);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_has_one_fpsimd_record_and_a_null_terminator() {
        let frame = RtSigFrame::EMPTY;
        assert_eq!(frame.uc.uc_stack.ss_flags, 2);
        let extension = &frame.uc.uc_mcontext.reserved;
        assert_eq!(extension.fpsimd.head.magic, 0x4650_8001);
        assert_eq!(extension.fpsimd.head.size, 0x210);
        assert_eq!(extension.fpsimd.vregs, [0; 32]);
        assert_eq!(extension.terminator.magic, 0);
        assert_eq!(extension.terminator.size, 0);
        assert!(extension.unused.iter().all(|byte| *byte == 0));
    }

    #[test]
    fn handler_visible_register_offsets() {
        assert_eq!(offset_of!(RtSigFrame, uc.uc_sigmask), 168);
        assert_eq!(offset_of!(RtSigFrame, uc.uc_mcontext.regs), 312);
        assert_eq!(offset_of!(RtSigFrame, uc.uc_mcontext.sp), 560);
        assert_eq!(offset_of!(RtSigFrame, uc.uc_mcontext.pc), 568);
        assert_eq!(offset_of!(RtSigFrame, uc.uc_mcontext.reserved.fpsimd.vregs), 608);
        assert_eq!(offset_of!(RtSigFrame, uc.uc_mcontext.reserved.terminator), 1120);
    }
}
