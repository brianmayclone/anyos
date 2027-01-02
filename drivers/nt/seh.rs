// SPDX-License-Identifier: MIT
//! `__try`, `__except` and `__finally` of Windows drivers. A driver guards with them what
//! it reads from a program: a wrong address there is an error for the program and no
//! reason to stop the device.
//!
//! The search goes through the calls of the driver up to the first one that is not its
//! own. Nobody is asked beyond that, because code of anyOS in between could not clean up.
//! Without a handler everything is as before: the device stops.
//!
//! The documentation of Microsoft's compiler describes the tables, `winnt.h` and `excpt.h`
//! the structures. Nothing here takes a lock for longer than a look or asks for memory.
use super::unwind::{self, Registers, Step};
use core::mem::offset_of;

/// Everything about an exception that nobody has handled yet
#[repr(C, align(16))]
pub(super) struct Trap {
    pub(super) at: Registers,
    pub(super) code: u32,
    pub(super) count: u32,
    pub(super) info: [u64; 2],
}
impl Trap {
    pub(super) const fn new(at: Registers, code: u32) -> Self {
        Self { at, code, count: 0, info: [0; 2] }
    }
    /// The fourth argument of the caller, in whose place the function got this
    pub(super) fn fourth(&self) -> u64 {
        self.at.general[9]
    }
}
pub(super) const ACCESS_VIOLATION: u32 = 0xc000_0005;
const DIVIDED_BY_ZERO: u32 = 0xc000_0094;
/// Frames between an exception and its handler
const DEEPEST: usize = 64;

const UNWINDING: u32 = 2;
const TARGET: u32 = 0x20;
const NONCONTINUABLE: u32 = 1;

// Answers of a handler
const GO_ON: u32 = 0;
const SEARCH: u32 = 1;

/// EXCEPTION_RECORD
#[repr(C)]
pub(super) struct Record {
    code: u32,
    flags: u32,
    former: u64,
    address: u64,
    count: u32,
    info: [u64; 15],
}
/// CONTEXT
#[repr(C, align(16))]
pub(super) struct State {
    homes: [u64; 6],
    flags: u32,
    control: u32,
    segments: [u16; 6],
    eflags: u32,
    debug: [u64; 6],
    general: [u64; 16],
    rip: u64,
    legacy: [u64; 20],
    wide: [[u64; 2]; 16],
    rest: [u64; 70],
}
const _: () = assert!(
    size_of::<Record>() == 152
        && size_of::<State>() == 1232
        && offset_of!(State, general) == 0x78
        && offset_of!(State, rip) == 0xf8
        && offset_of!(State, wide) == 0x1a0
);
/// DISPATCHER_CONTEXT
#[repr(C)]
pub(super) struct Visit {
    control: u64,
    base: u64,
    function: u64,
    frame: u64,
    target: u64,
    state: *mut State,
    routine: u64,
    data: u64,
    history: u64,
    scope: u32,
    fill: u32,
}
type Routine = unsafe extern "win64" fn(*mut Record, u64, *mut State, *mut Visit) -> u32;

impl State {
    fn new(r: &Registers) -> Self {
        Self {
            homes: [0; 6],
            flags: 0x10_000b, // CONTEXT_FULL
            control: 0x1f80,
            segments: [0; 6],
            eflags: r.flags as u32,
            debug: [0; 6],
            general: r.general,
            rip: r.rip,
            legacy: [0; 20],
            wide: r.wide,
            rest: [0; 70],
        }
    }
    fn registers(&self) -> Registers {
        Registers { general: self.general, rip: self.rip, flags: self.eflags.into(), wide: self.wide }
    }
}

/// What an exception of the processor means to a driver, or `None` for one that Windows
/// does not pass on either: only addresses of programs may be wrong. `visits`: a program
/// waits for this call, and it can name an address in the half of the system as well.
pub(super) fn meaning(vector: u64, error: u64, address: u64, irql: u8, visits: bool) -> Option<(u32, u32, [u64; 2])> {
    match vector {
        0 => Some((DIVIDED_BY_ZERO, 0, [0; 2])),
        13 if irql < 2 => Some((ACCESS_VIOLATION, 2, [0, u64::MAX])),
        14 if irql < 2 && (visits || address < 1 << 47) => {
            let what = if error & 16 != 0 { 8 } else { error >> 1 & 1 };
            Some((ACCESS_VIOLATION, 2, [what, address]))
        }
        _ => None,
    }
}

/// The next frame outwards, whose registers are in `r` then
fn leave(r: &mut Registers) -> Option<(u64, Step)> {
    let base = super::memory::image_at(r.rip)?;
    unwind::step(&super::memory::look, base, r).map(|step| (base, step))
}

/// Find the handler for an exception and go on where it says.
unsafe extern "win64" fn raise(trap: *mut Trap) -> ! {
    let trap = &mut *trap;
    let mut record = Record {
        code: trap.code,
        flags: 0,
        former: 0,
        address: trap.at.rip,
        count: trap.count,
        info: [0; 15],
    };
    record.info[..2].copy_from_slice(&trap.info);
    let mut state = State::new(&trap.at);
    // A filter may cause the next exception, which uses the same place.
    let (mut r, failed) = (trap.at, (trap.at.rip, trap.at.rsp()));
    for _ in 0..DEEPEST {
        let control = r.rip;
        let Some((base, step)) = leave(&mut r) else { break };
        let Some(h) = step.handler.filter(|h| h.asks) else { continue };
        let mut visit = Visit {
            control,
            base,
            function: step.function.map_or(0, |f| f.entry),
            frame: step.frame,
            target: 0,
            state: &mut state,
            routine: h.routine,
            data: h.data,
            history: 0,
            scope: 0,
            fill: 0,
        };
        let routine: Routine = core::mem::transmute(h.routine);
        match routine(&mut record, step.frame, &mut state, &mut visit) {
            GO_ON if record.flags & NONCONTINUABLE == 0 => restore(&state.registers()),
            SEARCH => {}
            _ => break,
        }
    }
    super::context::unhandled(record.code, failed.0, failed.1)
}

/// Leave all calls up to the one with this frame, which goes on at `target`.
unsafe fn unwind_to(frame: u64, target: u64, record: &mut Record, state: &mut State) -> ! {
    let mut r = state.registers();
    record.flags |= UNWINDING;
    for _ in 0..DEEPEST {
        let mut next = r;
        let Some((base, step)) = leave(&mut next) else { break };
        let last = step.frame == frame;
        if step.frame > frame {
            break;
        }
        if last {
            record.flags |= TARGET;
        }
        if let Some(h) = step.handler.filter(|h| h.cleans) {
            let mut here = State::new(&r);
            let mut visit = Visit {
                control: r.rip,
                base,
                function: step.function.map_or(0, |f| f.entry),
                frame: step.frame,
                target,
                state: &mut here,
                routine: h.routine,
                data: h.data,
                history: 0,
                scope: 0,
                fill: 0,
            };
            let routine: Routine = core::mem::transmute(h.routine);
            if routine(record, step.frame, &mut here, &mut visit) != SEARCH {
                break;
            }
        }
        if last {
            r.rip = target;
            r.general[0] = record.code.into();
            restore(&r);
        }
        r = next;
    }
    super::context::unhandled(record.code, record.address, state.registers().rsp())
}

/// `__C_specific_handler`: the handler of every function with `__try`
pub(super) unsafe extern "win64" fn handler(
    record: *mut Record, frame: u64, state: *mut State, visit: *mut Visit,
) -> u32 {
    let (record, visit) = (&mut *record, &mut *visit);
    let read = &super::memory::look;
    let at = (visit.control - visit.base) as u32;
    let target = visit.target.wrapping_sub(visit.base);
    let cleaning = record.flags & UNWINDING != 0;
    while let Some(s) = unwind::scope(read, visit.data, visit.scope) {
        visit.scope += 1;
        if !s.has(at) {
            continue;
        }
        if cleaning {
            // The one that goes on, or one around both places, is not left.
            if record.flags & TARGET != 0 && (u64::from(s.target) == target || target < 1 << 32 && s.has(target as u32)) {
                break;
            }
            if s.target == 0 {
                let end: unsafe extern "win64" fn(u8, u64) = core::mem::transmute(visit.base + u64::from(s.handler));
                end(1, frame);
            }
        } else if s.target != 0 {
            let answer = if s.handler == 1 {
                1
            } else {
                let filter: unsafe extern "win64" fn(*const [u64; 2], u64) -> i32 =
                    core::mem::transmute(visit.base + u64::from(s.handler));
                filter(&[record as *mut Record as u64, state as u64], frame)
            };
            if answer < 0 {
                return GO_ON;
            }
            if answer > 0 {
                unwind_to(frame, visit.base + u64::from(s.target), record, &mut *state);
            }
        }
    }
    SEARCH
}

// ---- the edge to the driver ------------------------------------------------------------

/// Room for a `Trap` and for what a call needs, with the stack at a multiple of 16
pub(super) const ROOM: usize = 32 + size_of::<Trap>() + 8;
const _: () = assert!(ROOM % 16 == 8);

/// An entry for a function that may raise an exception. It gets a `Trap` with the
/// registers of its caller as the fourth argument. The caller's own fourth one is in
/// its r9.
macro_rules! entry {
    ($(#[$doc:meta])* $name:ident => $inner:path) => {
        $(#[$doc])*
        #[unsafe(naked)]
        pub(crate) unsafe extern "win64" fn $name() {
            core::arch::naked_asm!(
                "sub rsp, {room}",
                "mov [rsp + 32 + 3 * 8], rbx",
                "mov [rsp + 32 + 5 * 8], rbp",
                "mov [rsp + 32 + 6 * 8], rsi",
                "mov [rsp + 32 + 7 * 8], rdi",
                "mov [rsp + 32 + 9 * 8], r9",
                "mov [rsp + 32 + 12 * 8], r12",
                "mov [rsp + 32 + 13 * 8], r13",
                "mov [rsp + 32 + 14 * 8], r14",
                "mov [rsp + 32 + 15 * 8], r15",
                "lea rax, [rsp + {room} + 8]",
                "mov [rsp + 32 + 4 * 8], rax",
                "mov rax, [rsp + {room}]",
                "mov [rsp + 32 + 16 * 8], rax",
                "pushfq",
                "pop rax",
                "mov [rsp + 32 + 17 * 8], rax",
                "lea r9, [rsp + 32]",
                "call {inner}",
                "add rsp, {room}",
                "ret",
                room = const $crate::drivers::nt::seh::ROOM,
                inner = sym $inner,
            )
        }
    };
}
pub(super) use entry;

/// Raise an exception for the caller of an entry. Nothing of the calls in between is
/// cleaned up.
pub(super) fn throw(trap: *mut Trap, code: u32) -> ! {
    unsafe {
        (*trap).code = code;
        (*trap).count = 0;
        save(trap)
    }
}
entry!(
    /// `ExRaiseStatus`
    raise_status => status
);
unsafe extern "win64" fn status(code: u32, _: u64, _: u64, trap: *mut Trap) -> ! {
    throw(trap, code)
}
entry!(
    /// `ExRaiseAccessViolation`
    raise_violation => violation
);
unsafe extern "win64" fn violation(_: u64, _: u64, _: u64, trap: *mut Trap) -> ! {
    throw(trap, ACCESS_VIOLATION)
}
entry!(
    /// `RtlRaiseException`
    raise_exception => exception
);
unsafe extern "win64" fn exception(record: *const Record, _: u64, _: u64, trap: *mut Trap) -> ! {
    throw(trap, (*record).code)
}

entry!(
    /// `RtlCaptureStackBackTrace`
    capture_calls => calls
);
/// The return addresses of the calls that led here, as far as they belong to drivers
unsafe extern "win64" fn calls(skip: u32, room: u32, out: *mut u64, trap: *mut Trap) -> u16 {
    let mut r = (*trap).at;
    let hash = r.general[9] as *mut u32;
    let (mut n, mut sum) = (0u16, 0u32);
    for i in 0..DEEPEST as u32 {
        if u32::from(n) >= room || super::memory::image_at(r.rip).is_none() {
            break;
        }
        if i >= skip {
            out.add(n.into()).write_unaligned(r.rip);
            sum = sum.wrapping_add(r.rip as u32);
            n += 1;
        }
        if leave(&mut r).is_none() {
            break;
        }
    }
    if n > 0 && !hash.is_null() {
        hash.write_unaligned(sum);
    }
    n
}

/// Where a thread goes on after an exception of the processor, with the address of the
/// `Trap` as its argument and the stack pointer at a multiple of 16.
#[unsafe(naked)]
pub(super) unsafe extern "win64" fn caught() -> ! {
    core::arch::naked_asm!("sub rsp, 32", "call {save}", "ud2", save = sym save)
}
/// The driver's floating point registers are still there: the kernel uses none.
#[unsafe(naked)]
unsafe extern "win64" fn save(trap: *mut Trap) -> ! {
    core::arch::naked_asm!(
        "movups [rcx + {w} + 0 * 16], xmm0",
        "movups [rcx + {w} + 1 * 16], xmm1",
        "movups [rcx + {w} + 2 * 16], xmm2",
        "movups [rcx + {w} + 3 * 16], xmm3",
        "movups [rcx + {w} + 4 * 16], xmm4",
        "movups [rcx + {w} + 5 * 16], xmm5",
        "movups [rcx + {w} + 6 * 16], xmm6",
        "movups [rcx + {w} + 7 * 16], xmm7",
        "movups [rcx + {w} + 8 * 16], xmm8",
        "movups [rcx + {w} + 9 * 16], xmm9",
        "movups [rcx + {w} + 10 * 16], xmm10",
        "movups [rcx + {w} + 11 * 16], xmm11",
        "movups [rcx + {w} + 12 * 16], xmm12",
        "movups [rcx + {w} + 13 * 16], xmm13",
        "movups [rcx + {w} + 14 * 16], xmm14",
        "movups [rcx + {w} + 15 * 16], xmm15",
        "jmp {raise}",
        w = const offset_of!(Registers, wide),
        raise = sym raise,
    )
}
/// Go on with these registers.
#[unsafe(naked)]
unsafe extern "win64" fn restore(r: *const Registers) -> ! {
    core::arch::naked_asm!(
        "movups xmm0, [rcx + {w} + 0 * 16]",
        "movups xmm1, [rcx + {w} + 1 * 16]",
        "movups xmm2, [rcx + {w} + 2 * 16]",
        "movups xmm3, [rcx + {w} + 3 * 16]",
        "movups xmm4, [rcx + {w} + 4 * 16]",
        "movups xmm5, [rcx + {w} + 5 * 16]",
        "movups xmm6, [rcx + {w} + 6 * 16]",
        "movups xmm7, [rcx + {w} + 7 * 16]",
        "movups xmm8, [rcx + {w} + 8 * 16]",
        "movups xmm9, [rcx + {w} + 9 * 16]",
        "movups xmm10, [rcx + {w} + 10 * 16]",
        "movups xmm11, [rcx + {w} + 11 * 16]",
        "movups xmm12, [rcx + {w} + 12 * 16]",
        "movups xmm13, [rcx + {w} + 13 * 16]",
        "movups xmm14, [rcx + {w} + 14 * 16]",
        "movups xmm15, [rcx + {w} + 15 * 16]",
        // Below everything that is still needed: a frame for the return.
        "and rsp, -16",
        "sub rsp, 8",
        "mov eax, ss",
        "push rax",
        "push qword ptr [rcx + 4 * 8]",
        "push qword ptr [rcx + 17 * 8]",
        "mov eax, cs",
        "push rax",
        "push qword ptr [rcx + 16 * 8]",
        "mov rax, [rcx]",
        "mov rdx, [rcx + 2 * 8]",
        "mov rbx, [rcx + 3 * 8]",
        "mov rbp, [rcx + 5 * 8]",
        "mov rsi, [rcx + 6 * 8]",
        "mov rdi, [rcx + 7 * 8]",
        "mov r8, [rcx + 8 * 8]",
        "mov r9, [rcx + 9 * 8]",
        "mov r10, [rcx + 10 * 8]",
        "mov r11, [rcx + 11 * 8]",
        "mov r12, [rcx + 12 * 8]",
        "mov r13, [rcx + 13 * 8]",
        "mov r14, [rcx + 14 * 8]",
        "mov r15, [rcx + 15 * 8]",
        "mov rcx, [rcx + 8]",
        "iretq",
        w = const offset_of!(Registers, wide),
    )
}
/// The code here that touches floating point registers, see also `registers.rs`
pub(super) fn uses_fpu(rip: u64) -> bool {
    const LONGEST: u64 = 160;
    [save as *const () as u64, restore as *const () as u64].iter().any(|f| rip.wrapping_sub(*f) < LONGEST)
}

/// The stack pointer with which `caught` begins. Nothing may be written below `rsp`
/// before that: the routine for the exception still runs there.
pub(super) fn begin(rsp: u64) -> u64 {
    (rsp - 256) & !15
}
