//! Deliver unresolved PE32 user data faults to an installed SEH chain.
//! The kernel never interprets or executes a language handler.

fn packet(
    sp: u64,
    bounds: (u64, u64),
    head: u64,
    ip: u64,
    error: u64,
    address: u64,
    flags: u64,
) -> Option<[u32; 5]> {
    let (low, high) = bounds;
    // Leave room for register state, dispatcher and the language handler.
    // Do not turn stack exhaustion into another exception on the same stack.
    if !matches!(error, 4..=7)
        || high > u32::MAX as u64
        || low < 65536
        || sp < low.checked_add(16384)?
        || head < sp
        || head.checked_add(8)? > high
        || (sp | head) & 3 != 0
        || ip < 65536
    {
        return None;
    }
    Some([
        u32::try_from(ip).ok()?,
        0xc0000005,
        flags as u32,
        ((error >> 1) & 1) as u32,
        u32::try_from(address).ok()?,
    ])
}

#[cfg(not(test))]
pub(crate) fn deliver(
    frame: &mut crate::arch::x86::idt::InterruptFrame,
    address: u64,
) -> Option<()> {
    use crate::{
        memory::virtual_mem as vm,
        task::{abi::AbiPersonality, scheduler},
    };
    if frame.cs != 0x1b
        || frame.ss != 0x23
        || scheduler::current_thread_abi() != AbiPersonality::WindowsI386
    {
        return None;
    }
    let pd = super::current_process_pd()?;
    let tid = scheduler::current_tid();
    let (entry, teb, stack) = {
        let processes = (0..4096).find_map(|_| {
            let guard = super::WXE_PROCESSES.try_lock();
            if guard.is_none() {
                core::hint::spin_loop();
            }
            guard
        })?;
        let p = processes.iter().find(|p| p.pd == pd)?;
        let entry = *p.pe32_imports.as_ref()?.0.get("Wxe32AccessViolation")?;
        let (teb, stack) = p
            .workers
            .exception_stack(tid)
            .unwrap_or((p.teb_base, p.main_stack));
        (u64::from(entry), teb, stack)
    };
    if frame.rip == entry || scheduler::current_thread_linux_fs_base() != teb {
        return None;
    }
    let sp = frame.rsp.checked_sub(20)?;
    vm::install_exception_packet32(entry, sp, teb, |head| {
        packet(frame.rsp, stack, head, frame.rip, frame.err_code, address, frame.rflags)
    })?;
    frame.rsp = sp;
    frame.rip = entry;
    frame.rflags &= !(0x100 | 0x400 | 0x40000); // clear TF, DF and AC during dispatch
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seh_data_fault_frame() {
        for (error, access) in [(4, 0), (5, 0), (6, 1), (7, 1)] {
            assert_eq!(
                packet(
                    0x16000,
                    (0x10000, 0x18000),
                    0x17000,
                    0x401000,
                    error,
                    0,
                    0x602
                ),
                Some([0x401000, 0xc0000005, 0x602, access, 0])
            );
        }
    }
    #[test]
    fn reject_other_faults_and_invalid_registration() {
        let make = |sp, head, error| {
            packet(
                sp,
                (0x10000, 0x18000),
                head,
                0x401000,
                error,
                0x30000,
                0x202,
            )
        };
        for error in [0, 1, 2, 3, 12, 20, 21, 36] {
            assert!(make(0x16000, 0x17000, error).is_none());
        }
        for head in [0, 0x15000, 0x16002, 0x17ffc, 0xffffffff] {
            assert!(make(0x16000, head, 4).is_none());
        }
        assert!(make(0x10040, 0x17000, 4).is_none());
        assert!(make(0x16001, 0x17000, 4).is_none());
    }
}
