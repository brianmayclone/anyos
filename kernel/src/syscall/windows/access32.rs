//! Deliver processor exceptions of PE32 threads to an installed SEH chain.
//! The kernel never interprets or executes a language handler.

#[allow(clippy::too_many_arguments)]
fn packet(
    sp: u64,
    bounds: (u64, u64),
    head: u64,
    ip: u64,
    code: u32,
    args: [u64; 2],
    flags: u64,
) -> Option<[u32; 5]> {
    let (low, high) = bounds;
    // Leave room for register state, dispatcher and the language handler.
    // An overflow leaves the reserve below the guard page. A fault on the
    // rest of it does not become another exception on the same stack.
    // Go runs on stacks of its own. There only vectored handlers count, and the
    // dispatcher finds out that no frame of the chain is on this stack.
    let own = !(low..=high).contains(&sp);
    if high > u32::MAX as u64
        || low < 65536
        || (!own && sp < low.checked_add(8192)?)
        || sp & 3 != 0
        || (!own && head != u64::from(u32::MAX)
            && (head < sp || head & 3 != 0 || head.checked_add(8)? > high))
    {
        return None;
    }
    Some([
        u32::try_from(ip).ok()?,
        code,
        flags as u32,
        args[0] as u32,
        args[1] as u32,
    ])
}

#[cfg(not(test))]
pub(super) fn deliver(
    frame: &mut crate::arch::x86::idt::InterruptFrame,
    stack: (u64, u64),
    teb: u64,
    ip: u64,
    code: u32,
    args: [u64; 2],
    flags: u64,
) -> Option<()> {
    use crate::{memory::virtual_mem as vm, task::scheduler};
    let pd = super::current_process_pd()?;
    let entry = {
        let processes = super::WXE_PROCESSES.lock();
        let p = processes.iter().find(|p| p.pd == pd)?;
        u64::from(*p.pe32_imports.as_ref()?.0.get("Wxe32AccessViolation")?)
    };
    if frame.rip == entry || scheduler::current_thread_linux_fs_base() != teb {
        return None;
    }
    let sp = frame.rsp.checked_sub(20)?;
    // The packet can straddle a page that has to be brought in first.
    crate::syscall::handlers::helpers::is_user_range_writable(sp, 20).then_some(())?;
    vm::install_exception_packet32(entry, sp, teb, |head| {
        packet(frame.rsp, stack, head, ip, code, args, flags)
    })?;
    frame.rsp = sp;
    frame.rip = entry;
    frame.rflags &= !(0x100 | 0x400 | 0x40000); // clear TF, DF and AC during dispatch
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const STACK: (u64, u64) = (0x10000, 0x18000);
    #[test]
    fn seh_fault_frame() {
        for (code, args) in [(0xc0000005, [1, 0]), (0xc00000fd, [1, 0x13ffc]), (0x80000003, [0, 0])] {
            assert_eq!(
                packet(0x16000, STACK, 0x17000, 0x401000, code, args, 0x602),
                Some([0x401000, code, 0x602, args[0] as u32, args[1] as u32])
            );
        }
        // The first frame above an opened guard page still has the reserve.
        assert!(packet(0x13ffc, STACK, 0x17000, 0x401000, 0xc00000fd, [1, 0], 0x202).is_some());
    }
    #[test]
    fn reject_invalid_registration() {
        let make = |sp, head| packet(sp, STACK, head, 0x401000, 0xc0000005, [0, 0x30000], 0x202);
        for head in [0, 0x15000, 0x16002, 0x17ffc, 0xfffffffc] {
            assert!(make(0x16000, head).is_none());
        }
        // Vectored handlers do not need a chain.
        assert!(make(0x16000, 0xffffffff).is_some());
        assert!(make(0x10040, 0x17000).is_none());
        assert!(make(0x16001, 0x17000).is_none());
    }
    #[test]
    fn stack_of_the_program() {
        for head in [0x17000, 0xffffffff] {
            assert!(packet(0x90000, STACK, head, 0x401000, 0xc0000005, [1, 0], 0x202).is_some());
        }
        assert!(packet(0x90002, STACK, 0x17000, 0x401000, 0xc0000005, [1, 0], 0x202).is_none());
    }
    #[test]
    fn call_through_null_pointer() {
        assert_eq!(
            packet(0x16000, STACK, 0x17000, 0, 0xc0000005, [8, 0], 0x202),
            Some([0, 0xc0000005, 0x202, 8, 0])
        );
    }
}
