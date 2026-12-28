// Exceptions of ARM64, a part of faults.rs.
use super::registers::Context;
use crate::arch::arm64::{exceptions::ExceptionFrame, syscall::with_interrupts};

const MISALIGNED: u32 = 0x80000002;
const BREAKPOINT: u32 = 0x80000003;
const SINGLE_STEP: u32 = 0x80000004;
const ILLEGAL_INSTRUCTION: u32 = 0xc000001d;
const FLOAT_INVALID_OPERATION: u32 = 0xc0000090;
const FAIL_FAST: u32 = 0xc0000409;
const ASSERTION_FAILURE: u32 = 0xc0000420;
const INTEGER_DIVIDE_BY_ZERO: u32 = 0xc0000094;
/// Numbers of `brk` with a meaning of their own
const BRK_ASSERTION: u64 = 0xf001;
/// Asks for the end of the process without handlers.
const BRK_FAIL_FAST: u64 = 0xf003;
/// Compilers test the divisor, the processor itself returns zero.
const BRK_DIVIDE_BY_ZERO: u64 = 0xf004;

const MOST_PARAMETERS: usize = 15;
const RECORD_SIZE: usize = 0x98;
const CONTEXT_SIZE: usize = core::mem::size_of::<Context>();

/// EXCEPTION_RECORD64
struct Record([u8; RECORD_SIZE]);

impl Record {
    fn new(code: u32, address: u64, parameters: &[u64]) -> Self {
        let mut record = Self([0; RECORD_SIZE]);
        record.0[..4].copy_from_slice(&code.to_le_bytes());
        record.0[16..24].copy_from_slice(&address.to_le_bytes());
        record.0[24..28].copy_from_slice(&(parameters.len() as u32).to_le_bytes());
        for (slot, value) in record.0[32..].chunks_exact_mut(8).zip(parameters) {
            slot.copy_from_slice(&value.to_le_bytes());
        }
        record
    }

    fn read(address: u64) -> Option<Self> {
        let bytes = helpers::copy_user_bytes(address, RECORD_SIZE, RECORD_SIZE)?;
        let record = Self(bytes[..].try_into().ok()?);
        (record.word(24) as usize <= MOST_PARAMETERS).then_some(record)
    }

    fn word(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }

    fn code(&self) -> u32 {
        self.word(0)
    }
}

/// The program caused an exception that the kernel cannot resolve. Its
/// handlers run, or the process ends. False if this is no Windows program or
/// the exception is none of its own.
pub(crate) fn deliver(frame: &mut ExceptionFrame, syndrome: u64, address: u64) -> bool {
    if scheduler::current_thread_abi() != AbiPersonality::WindowsX86_64 {
        return false;
    }
    let pc = frame.elr_el1;
    let class = syndrome >> 26 & 0x3f;
    let status = syndrome & 0x3f;
    let access = |kind| (ACCESS_VIOLATION, [kind, address], 2);
    let (code, parameters, count) = match class {
        0x20 => access(8),
        0x24 if status == 0x21 => (MISALIGNED, [0; 2], 0),
        0x24 => access(syndrome >> 6 & 1),
        0x22 | 0x26 => (MISALIGNED, [0; 2], 0),
        0x2c => (FLOAT_INVALID_OPERATION, [0; 2], 0),
        0x3c if syndrome & 0xffff == BRK_FAIL_FAST => (FAIL_FAST, [frame.x[0], 0], 1),
        0x3c if syndrome & 0xffff == BRK_ASSERTION => (ASSERTION_FAILURE, [0; 2], 0),
        0x3c if syndrome & 0xffff == BRK_DIVIDE_BY_ZERO => (INTEGER_DIVIDE_BY_ZERO, [0; 2], 0),
        0x3c => (BREAKPOINT, [0; 2], 1),
        0x32 => (SINGLE_STEP, [0; 2], 0),
        // Calls, the first use of the vector registers and hardware breakpoints
        0x15 | 0x07 | 0x30 => return false,
        // Undefined and trapped instructions, a jump past its landing pad (BTI),
        // a wrong signature of a pointer (FPAC) and what later processors add.
        // That Windows reports BTI and FPAC with this code is an assumption.
        _ => (ILLEGAL_INSTRUCTION, [0; 2], 0),
    };
    // The fault came from the program, so this thread holds no kernel lock.
    with_interrupts(|| {
        let missing = matches!(class, 0x20 | 0x24) && status & 0x3c == 4;
        let code = match code {
            // A translator reports it again as one of its program.
            ACCESS_VIOLATION if super::host::present() => code,
            ACCESS_VIOLATION if current().is_some_and(|guard| guard.overflow(address)) => STACK_OVERFLOW,
            ACCESS_VIOLATION if missing && crate::memory::vma::lazy_files::allowed(address) => IN_PAGE_ERROR,
            code => code,
        };
        report(code, pc, parameters);
        let record = Record::new(code, pc, &parameters[..count]);
        if code == FAIL_FAST || dispatch(frame, &record).is_none() {
            end(code);
        }
    });
    scheduler::stop_retired_user_thread();
    true
}

/// Continue in the dispatcher of the runtime. The record and the registers
/// lie on the stack of the program.
fn dispatch(frame: &mut ExceptionFrame, record: &Record) -> Option<()> {
    let guard = current()?;
    // The mark of a program in the translator is an instruction of that program.
    // It stays for the report of the translator.
    if !super::host::present() && guard.unhandled.swap(NOWHERE, Ordering::AcqRel) == frame.elr_el1 {
        return None;
    }
    let known = dispatcher()?;
    let entry = known & !OWN_STACK;
    // The dispatcher itself failed.
    if frame.elr_el1 == entry {
        return None;
    }
    let context = Context::of(frame);
    let top = if known & OWN_STACK != 0 { recovery_stack(frame.tpidr_el0)? } else { frame.sp_el0 };
    let base = top.checked_sub((CONTEXT_SIZE + RECORD_SIZE) as u64)? & !15;
    let at_record = base + CONTEXT_SIZE as u64;
    if !helpers::copy_to_user_bytes(base, context.bytes(), CONTEXT_SIZE)
        || !helpers::copy_to_user_bytes(at_record, &record.0, RECORD_SIZE)
    {
        return None;
    }
    frame.x[0] = at_record;
    frame.x[1] = base;
    frame.x[18] = scheduler::current_thread_windows_gs_base();
    frame.sp_el0 = base;
    frame.elr_el1 = entry;
    Some(())
}

/// Marks an entry that a translator set. It gets a stack of its own, since the
/// stack of the program says nothing about that of the ARM64 thread.
const OWN_STACK: u64 = 1;

/// TPIDR_EL0 of such a thread points to two values: the top of the stack for
/// exceptions, and whether it is in use. The entry clears the second one
/// before it goes on. An exception before that cannot be handled.
fn recovery_stack(thread: u64) -> Option<u64> {
    let (Some(top), Some(used)) = (super::read_user_u64(thread), super::read_user_u64(thread.wrapping_add(8))) else {
        crate::serial_println!("wxe translator: T{} has no stack for exceptions", scheduler::current_tid());
        return None;
    };
    if used != 0 {
        crate::serial_println!("wxe translator: T{} failed while it handled an exception", scheduler::current_tid());
        return None;
    }
    write_user_u64(thread + 8, 1).then_some(top)
}

/// The translator takes the place of the dispatcher in ntdll, once. No other
/// program may do that.
pub(super) fn set_entry(entry: u64) -> u64 {
    if entry % 4 != 0 || !helpers::is_valid_user_ptr(entry, 4) {
        return u64::from(super::STATUS_INVALID_PARAMETER);
    }
    if !super::host::contains(entry) {
        return u64::from(super::STATUS_ACCESS_DENIED);
    }
    let Some(pd) = current_process_pd() else { return u64::from(super::STATUS_INVALID_HANDLE) };
    let mut processes = WXE_PROCESSES.lock();
    match processes.iter_mut().find(|p| p.pd == pd) {
        Some(process) if process.exception_entry == 0 => {
            process.exception_entry = entry | OWN_STACK;
            0
        }
        _ => STATUS_ALREADY_SET,
    }
}

/// Whether a translator runs the current program.
pub(crate) fn in_translator() -> bool {
    if scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsX86_64 {
        return false;
    }
    current_process_pd().is_some_and(|pd| {
        WXE_PROCESSES.lock().iter().any(|p| p.pd == pd && p.exception_entry & OWN_STACK != 0)
    })
}

/// STATUS_ALREADY_REGISTERED
const STATUS_ALREADY_SET: u64 = 0xc000_0718;

fn dispatcher() -> Option<u64> {
    let pd = current_process_pd()?;
    let known = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)?.exception_entry;
    if known != 0 {
        return Some(known);
    }
    let base = super::lookup_current_module_base("ntdll.dll")?;
    let entry = resolve_user_export_by_name(base, "KiUserExceptionDispatcher", 0)
        .filter(|&entry| entry % 4 == 0 && helpers::is_valid_user_ptr(entry, 4))?;
    WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd)?.exception_entry = entry;
    Some(entry)
}

fn end(code: u32) {
    super::nt_terminate_process(super::NT_CURRENT_PROCESS, u64::from(code));
}

/// NtContinue: the program goes on with the registers of the record. Returns
/// the value for X0.
pub(super) fn resume(frame: &mut ExceptionFrame, context: u64) -> u64 {
    match Context::read(context) {
        None => u64::from(ACCESS_VIOLATION),
        Some(context) if context.apply(frame) => frame.x[0],
        Some(_) => u64::from(super::STATUS_INVALID_PARAMETER),
    }
}

/// NtRaiseException: an exception that the program describes itself.
pub(super) fn raise(frame: &mut ExceptionFrame, record: u64, context: u64, first_chance: bool) -> u64 {
    let (Some(record), Some(context)) = (Record::read(record), Context::read(context)) else {
        return u64::from(ACCESS_VIOLATION);
    };
    if !first_chance {
        end(record.code());
    }
    if !context.apply(frame) {
        return u64::from(super::STATUS_INVALID_PARAMETER);
    }
    if dispatch(frame, &record).is_none() {
        end(record.code());
    }
    frame.x[0]
}

/// A process that crashes ends itself here with the code of the exception, so
/// its parent finds the code at the thread like that of any other end.
pub(super) fn child_code(_child: u32) -> Option<u32> {
    None
}

pub(super) fn forget_child(_child: u32) {}
