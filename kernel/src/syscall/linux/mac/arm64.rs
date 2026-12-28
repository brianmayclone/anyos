//! MXE uses the common ARM64 Linux ABI for ordinary calls, including
//! uname, stat and openat. Only private host calls lack a Linux number.
use super::{dispatch_mac, linux_err, CONFINE, EINVAL, ENOSYS};
use crate::arch::arm64::{context::set_read_only_thread_pointer, exceptions::ExceptionFrame};
use crate::{arch::hal, task::scheduler};

/// "MXTP": X0 is the address of the values of this thread, where programs
/// find them with TPIDRRO_EL0. Only the kernel can write that register.
const THREAD_POINTER: u64 = 0x4d58_5450;

/// "AYPC": output of sound, as on x86-64.
const SOUND: u64 = 0x4159_5043;

/// Never interpret an unknown X8 as an internal syscall number. MXLK
/// takes the address and byte count of the confinement rules in X0/X1.
pub(in crate::syscall::linux) fn extension(frame: &mut ExceptionFrame) -> u64 {
    match frame.x[8] {
        number @ (CONFINE | SOUND) => dispatch_mac(&mut super::super::arm64::registers(number, frame)),
        THREAD_POINTER => set_thread_pointer(frame.x[0]),
        _ => linux_err(ENOSYS),
    }
}

fn set_thread_pointer(address: u64) -> u64 {
    if address >= 1 << 47 {
        return linux_err(EINVAL);
    }
    let irq = hal::save_and_disable_interrupts();
    scheduler::set_thread_user_gs_base(scheduler::current_tid(), address);
    set_read_only_thread_pointer(address);
    hal::restore_interrupt_state(irq);
    0
}
