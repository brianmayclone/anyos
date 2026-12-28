//! Native Darwin ARM64 signal and Mach exception frames.
use super::{around, exception, mxe_run_handler, put, set_to_linux, set_to_mac, two_words, Handler, Link};
use std::ffi::{c_int, c_void};
use std::mem::{offset_of, size_of};

const NZCV: u64 = 0xf000_0000;
const FPSIMD: u32 = 0x4650_8001;
const ESR: u32 = 0x4553_5201;

// Linux places aligned extension records after pstate, in a private field
// of libc::mcontext_t. Only touch the two records we understand.
unsafe fn record(m: &mut libc::mcontext_t, magic: u32, minimum: usize) -> Option<*mut u32> {
    let mut at = (offset_of!(libc::mcontext_t, pstate) + 8).next_multiple_of(16);
    let end = size_of::<libc::mcontext_t>().min(at + 4096);
    while at + 8 <= end {
        let header = (m as *mut libc::mcontext_t).cast::<u8>().add(at).cast::<u32>();
        let size = *header.add(1) as usize;
        if size < 16 || size % 16 != 0 || size > end - at {
            return None;
        }
        if *header == magic && size >= minimum {
            return Some(header.add(2));
        }
        at += size;
    }
    None
}

#[repr(C, align(16))]
struct Machine {
    address: u64,
    syndrome: u32,
    exception: u32,
    // Darwin ARM_THREAD_STATE64, including SP and PC.
    x: [u64; 33],
    flags: u64,
    // Darwin ARM_NEON_STATE64, including FPSR and FPCR.
    vectors: [u32; 132],
}

impl Machine {
    unsafe fn capture(m: &mut libc::mcontext_t) -> Self {
        let mut frame = Self {
            address: m.fault_address,
            syndrome: record(m, ESR, 16).map_or(0, |p| *p),
            exception: 0,
            x: [0; 33],
            flags: m.pstate & NZCV,
            vectors: [0; 132],
        };
        frame.x[..31].copy_from_slice(&m.regs);
        frame.x[31] = m.sp;
        frame.x[32] = m.pc;
        if let Some(fp) = record(m, FPSIMD, 528) {
            std::ptr::copy_nonoverlapping(fp.add(2), frame.vectors.as_mut_ptr(), 128);
            frame.vectors[128] = *fp;
            frame.vectors[129] = *fp.add(1);
        }
        frame
    }

    unsafe fn restore(&self, m: &mut libc::mcontext_t) {
        m.regs.copy_from_slice(&self.x[..31]);
        m.sp = self.x[31];
        m.pc = self.x[32];
        m.pstate = (m.pstate & !NZCV) | (self.flags & NZCV);
        if let Some(fp) = record(m, FPSIMD, 528) {
            std::ptr::copy_nonoverlapping(self.vectors.as_ptr(), fp.add(2), 128);
            *fp = self.vectors[128];
            *fp.add(1) = self.vectors[129];
        }
    }
}

// The frame pointer leads from the handler to the interrupted code.
std::arch::global_asm!(
    ".globl mxe_run_handler",
    "mxe_run_handler:",
    "stp x29, x30, [sp, #-16]!",
    "mov x9, x0",
    "mov w0, w1",
    "mov x1, x2",
    "mov x2, x3",
    "add x29, x4, #16",
    "blr x9",
    "ldp x29, x30, [sp], #16",
    "ret",
);

pub(super) unsafe fn invoke(
    signal: c_int, handler: usize, siginfo: bool, info: *mut u8, context: &mut libc::ucontext_t,
) {
    let f: Handler = std::mem::transmute(handler);
    let link = Link::native(context);
    if !siginfo {
        return mxe_run_handler(f, signal, info, std::ptr::null_mut(), &link);
    }
    let mut machine = Machine::capture(&mut context.uc_mcontext);
    let mut user = [0u64; 8];
    let u = user.as_mut_ptr().cast::<u8>();
    let mask = set_to_mac(&context.uc_sigmask);
    put(u, 4, mask);
    put(u, 8, context.uc_stack.ss_sp as usize);
    put(u, 16, context.uc_stack.ss_size);
    put(u, 40, size_of::<Machine>());
    put(u, 48, &raw mut machine as usize);
    mxe_run_handler(f, signal, info, u, &link);
    machine.restore(&mut context.uc_mcontext);
    let new_mask = u.add(4).cast::<u32>().read();
    if new_mask != mask {
        context.uc_sigmask = set_to_linux(new_mask);
    }
}

pub(super) unsafe fn raise_native(
    signal: c_int, info: *const libc::siginfo_t, context: &mut libc::ucontext_t,
) -> bool {
    let mut machine = Machine::capture(&mut context.uc_mcontext);
    let mut regs: Vec<u32> = machine.x.iter().flat_map(|x| [*x as u32, (*x >> 32) as u32]).collect();
    regs.extend([machine.flags as u32, 0]);
    let mut state = exception::State {
        registers: (6, regs),
        floats: (17, machine.vectors.to_vec()),
    };
    // A native instruction can be execute-only. Do not fetch it in a handler.
    if !exception::raise(signal, (*info).si_code, (*info).si_addr() as usize, 0, &mut state) {
        return false;
    }
    let new = &state.registers.1;
    for (x, pair) in machine.x.iter_mut().zip(new.chunks_exact(2)) {
        *x = pair[0] as u64 | (pair[1] as u64) << 32;
    }
    machine.flags = new[66] as u64;
    machine.vectors.copy_from_slice(&state.floats.1);
    machine.restore(&mut context.uc_mcontext);
    true
}

/// What the functions return to, the last one first. The stack may be damaged.
unsafe fn calls(m: &libc::mcontext_t) -> String {
    let show = |back: usize| format!("mxe:   called from {}\n", crate::arm64::place(back));
    // A function that has no frame yet, such as a leaf, returns to X30.
    let mut text = show(m.regs[30] as usize);
    let mut frame = m.regs[29] as usize;
    for _ in 0..40 {
        let Some([next, back]) = two_words(frame).filter(|words| words[1] != 0) else { break };
        text += &show(back);
        if next <= frame {
            break;
        }
        frame = next;
    }
    text
}

pub(super) unsafe extern "C" fn fault(linux: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    let m = &(*context.cast::<libc::ucontext_t>()).uc_mcontext;
    let (place, address) = (crate::arm64::place(m.pc as usize), (*info).si_addr() as usize);
    crate::report::tell(&format!("mxe: the program was stopped by signal {linux} at address {address:#x} in {place}\n"));
    crate::report::tell(&around(address));
    crate::report::tell(&calls(m));
    libc::signal(linux, libc::SIG_DFL);
}

// Only the translator has a second set of registers to inspect.
pub fn answer_looks() {}
/// Shows what the threads wait for, for a program that stands still.
pub fn look_after(seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        eprint!("{}{}", crate::sys::port::overview(), crate::sys::kqueue::overview());
    });
}
