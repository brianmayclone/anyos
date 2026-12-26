//! DR0 to DR3 of a guest, the addresses of its breakpoints.
//!
//! VMRUN switches DR6 and DR7 but leaves these four to us (AMD APM Vol. 2,
//! 15.5). Few guests ever use them, and every access costs time where the
//! computer is itself a virtual machine. So the guest gets them at its first
//! access, and they are switched only while it has them.
use super::{super::exit_reason, Vmcb, VmExitInfo, VMEXIT_INTR};
use crate::task::debug::watch;
use core::arch::asm;

/// VMEXIT codes of reads and writes of DR0 to DR15
const FIRST_EXIT: u64 = 0x20;
const LAST_EXIT: u64 = 0x3F;
const READS: u16 = 0x000F;
/// DR7 too, which arms the addresses, and DR5, its other name.
const WRITES: u16 = 0x00AF;
/// Bits of DR7 that arm a breakpoint
const ARMED: u64 = 0xFF;

#[derive(Default)]
pub(super) struct Breakpoints {
    places: [u64; 4],
    /// The guest reaches the registers without an exit.
    given: bool,
}

impl Breakpoints {
    /// The registers for the next run, if the guest has them.
    pub fn enter(&mut self, vmcb: &mut Vmcb) -> Option<[u64; 4]> {
        self.given |= vmcb.state.dr7 & ARMED != 0;
        (vmcb.control.intercept_dr_reads, vmcb.control.intercept_dr_writes) =
            if self.given { (0, 0) } else { (READS, WRITES) };
        self.given.then_some(self.places)
    }

    /// After the run, with what the registers held at its end. Returns the exit
    /// for the caller if the guest only wanted the registers. It then repeats
    /// its instruction.
    pub fn leave(&mut self, places: Option<[u64; 4]>, vmcb: &Vmcb) -> Option<VmExitInfo> {
        let exit = vmcb.control.exit_code;
        if let Some(places) = places {
            self.places = places;
            // An interrupt may have come before the access that asked for them.
            self.given = exit == VMEXIT_INTR || vmcb.state.dr7 & ARMED != 0;
        }
        if !(FIRST_EXIT..=LAST_EXIT).contains(&exit) {
            return None;
        }
        self.given = true;
        Some(VmExitInfo { reason: exit_reason::CR_ACCESS_EMULATED, hw_reason: exit as u32, ..Default::default() })
    }
}

/// Carries out `run` with these registers. Interrupts are off. DR7 is off on
/// both sides of VMRUN, so nothing stops in between.
pub(super) unsafe fn with(places: &mut Option<[u64; 4]>, vmcb: *const Vmcb, run: impl FnOnce()) {
    let watched = watch::suspend();
    if let Some([a, b, c, d]) = *places {
        asm!("mov dr0, {}", "mov dr1, {}", "mov dr2, {}", "mov dr3, {}",
            in(reg) a, in(reg) b, in(reg) c, in(reg) d, options(nostack, nomem, preserves_flags));
    }
    run();
    if let Some([a, b, c, d]) = places {
        asm!("mov {}, dr0", "mov {}, dr1", "mov {}, dr2", "mov {}, dr3",
            out(reg) *a, out(reg) *b, out(reg) *c, out(reg) *d, options(nostack, nomem, preserves_flags));
    }
    // DR6 still has the value of the guest.
    watch::resume(watched, core::ptr::addr_of!((*vmcb).state.dr6).read());
}

#[cfg(feature = "kunit")]
pub(crate) fn test_breakpoints(ctx: &mut crate::kunit::TestContext) {
    // SAFETY: a VMCB consists of integers.
    let mut vmcb: alloc::boxed::Box<Vmcb> = unsafe { alloc::boxed::Box::new_zeroed().assume_init() };
    let mut b = Breakpoints::default();
    vmcb.state.dr7 = 0x400;
    ctx.expect_true(b.enter(&mut vmcb).is_none(), "a guest without breakpoints costs nothing");
    ctx.expect_true(vmcb.control.intercept_dr_writes == WRITES, "its first access is noticed");
    vmcb.control.exit_code = 0x30;
    ctx.expect_true(b.leave(None, &vmcb).is_some(), "the access is not an exit for the monitor");
    ctx.expect_true(b.enter(&mut vmcb) == Some([0; 4]) && vmcb.control.intercept_dr_writes == 0, "the guest gets them");
    vmcb.control.exit_code = VMEXIT_INTR;
    ctx.expect_true(b.leave(Some([0; 4]), &vmcb).is_none(), "an interrupt before the access");
    ctx.expect_true(b.enter(&mut vmcb).is_some(), "does not take them away");
    vmcb.control.exit_code = 0x78;
    b.leave(Some([1, 2, 3, 4]), &vmcb);
    ctx.expect_true(b.enter(&mut vmcb).is_none(), "nothing is armed, so nothing is switched");
    vmcb.state.dr7 = 0x401;
    ctx.expect_true(b.enter(&mut vmcb) == Some([1, 2, 3, 4]), "the addresses are still known");
    b.leave(Some([1, 2, 3, 4]), &vmcb);
    ctx.expect_true(b.enter(&mut vmcb).is_some(), "an armed breakpoint stays");
}
