// Exceptions of x86-64, a part of faults.rs.
use crate::arch::x86::idt::InterruptFrame;

/// Exception code, distance from the reported to the saved instruction,
/// number of parameters and the parameters.
type Description = (u32, u64, u32, [u64; 2]);

fn describe(vector: u64, error: u64, address: u64) -> Option<Description> {
    Some(match vector {
        0 => (0xc0000094, 0, 0, [0; 2]),
        1 => (0x80000004, 0, 0, [0; 2]),
        3 => (0x80000003, 1, 1, [0; 2]),
        6 => (0xc000001d, 0, 0, [0; 2]),
        // Error codes with a gate number come from INT n, among them the
        // fail-fast request 0x29, which must not reach any handler.
        13 if error & 2 == 0 => (ACCESS_VIOLATION, 0, 2, [0, u64::MAX]),
        14 => {
            let access = if error & 16 != 0 { 8 } else { error >> 1 & 1 };
            (ACCESS_VIOLATION, 0, 2, [access, address])
        }
        // The dispatcher finds the cause in the saved floating-point state.
        16 => (0xc0000090, 0, 0, [0; 2]),
        17 => (0x80000002, 0, 0, [0; 2]),
        19 => (0xc00002b5, 0, 2, [0; 2]),
        _ => return None,
    })
}

/// Hand a processor exception to the program. Called last, after demand
/// paging and an attached debugger have declined it.
pub(crate) fn deliver(frame: &mut InterruptFrame, vector: u64, address: u64) -> bool {
    let abi = scheduler::current_thread_abi();
    match (abi, frame.cs) {
        (AbiPersonality::WindowsX86_64, 0x2b) | (AbiPersonality::WindowsI386, 0x1b) => {}
        _ => return false,
    }
    // The fault came from ring 3, so this thread holds no kernel lock. Its
    // stack may have to be paged in.
    crate::arch::hal::enable_interrupts();
    let done = prepare(frame, vector, address).is_some();
    crate::arch::hal::disable_interrupts();
    scheduler::stop_retired_user_thread();
    done
}

/// The current thread ends its process with an exception that nobody handled.
pub(crate) fn crashed() {
    if let Some(guard) = current() {
        match guard.code.load(Ordering::Acquire) {
            0 => {}
            code => super::handles::record_exit(code),
        }
    }
}

fn prepare(frame: &mut InterruptFrame, vector: u64, address: u64) -> Option<()> {
    let (mut code, back, count, args) = describe(vector, frame.err_code, address)?;
    let guard = current()?;
    let ip = frame.rip.wrapping_sub(back);
    if guard.unhandled.swap(NOWHERE, Ordering::AcqRel) == ip {
        return None;
    }
    if vector == 14 && guard.overflow(address) {
        code = STACK_OVERFLOW;
    } else if vector == 14 && frame.err_code & 1 == 0 && crate::memory::vma::lazy_files::allowed(address) {
        code = IN_PAGE_ERROR;
    }
    guard.code.store(code, Ordering::Release);
    report(code, ip, args);
    let flags = frame.rflags & if vector == 1 { !0x100 } else { u64::MAX };
    if guard.compat {
        return super::access32::deliver(frame, (guard.low, guard.high), guard.teb, ip, code, args, flags);
    }
    let entry = {
        let pd = current_process_pd()?;
        let known = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)?.exception_entry;
        if known != 0 {
            known
        } else {
            let base = super::lookup_current_module_base("wxegdi.dll")?;
            let entry = resolve_user_export_by_name(base, "KiUserExceptionDispatcher", 0)?;
            WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd)?.exception_entry = entry;
            entry
        }
    };
    if frame.rip == entry {
        return None;
    }
    let sp = frame.rsp.checked_sub(64)? & !15;
    let mut packet = [0u8; 64];
    for (slot, value) in packet.chunks_exact_mut(8).zip([
        ip, flags, frame.rsp, u64::from(code), u64::from(count), args[0], args[1], 0,
    ]) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    if !helpers::copy_to_user_bytes(sp, &packet, packet.len()) {
        return None;
    }
    frame.rsp = sp;
    frame.rip = entry;
    frame.rflags &= !(0x100 | 0x400 | 0x40000); // clear TF, DF and AC during dispatch
    Some(())
}
