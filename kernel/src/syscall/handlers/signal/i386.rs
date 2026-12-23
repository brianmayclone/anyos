//! i386 Linux signals return through the INT 0x80 interrupt frame. The
//! application sees either a legacy sigcontext or an rt frame containing
//! siginfo and ucontext. Never restore segment selectors from user memory.

use super::{linux_mask_from_internal, transfer_fpstate, LINUX_SA_NODEFER};
use crate::{
    arch::x86::{gdt, idt::InterruptFrame},
    ipc::signal::{signal_bit, SIGKILL, SIGSEGV, SIGSTOP},
    syscall::handlers::helpers,
    task::{scheduler, thread::FPU_STATE_SIZE},
};

// Read-only executable page above the randomized stack. Linux i386 callers
// need a return path even when they provide no SA_RESTORER of their own.
pub(crate) const I386_SIGRETURN_PAGE: u64 = 0xffff_f000;
pub(crate) const I386_SIGRETURN_CODE: [u8; 16] = [
    0x58, 0xb8, 119, 0, 0, 0, 0xcd, 0x80, // pop eax; mov eax,119; int 0x80
    0xb8, 173, 0, 0, 0, 0xcd, 0x80, 0xcc, // mov eax,173; int 0x80
];

const SA_SIGINFO: u64 = 4;
const SA_RESTORER: u64 = 0x0400_0000;
const SA_ONSTACK: u64 = 0x0800_0000;
const SA_RESETHAND: u64 = 0x8000_0000;
const INFO: usize = 16;
const UC: usize = INFO + 128;
const RT_SC: usize = UC + 20;
const RT_MASK: usize = RT_SC + 88;
const OLD_SC: usize = 8;
const OLD_EXTRA_MASK: usize = OLD_SC + 88 + 624;
const MAGIC_OFFSET: usize = OLD_EXTRA_MASK + 4 + 8;
const MAGIC: u32 = 0x464d_3332;
// Align the hardware state to 64 bytes when ESP is 60 mod 64. The i386
// _fpstate starts with a 112-byte i387 prefix before its FXSAVE fields.
const FX: usize = 14 * 64 + 4;
const FP: usize = FX - 112;
const SIZE: u64 = (FX + FPU_STATE_SIZE) as u64;

fn put(dst: &mut [u8], at: usize, value: u64) {
    dst[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn get(src: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(src[at..at + 4].try_into().unwrap()) as u64
}

// Linux's compat _fpstate exposes the original x87 register format even
// on FXSR machines. Its two-bit tags describe physical registers, while
// the saved register slots start at logical ST(0).
pub(super) fn export_i387(dst: &mut [u8], fx: &[u8]) {
    let top = (fx[3] >> 3) as usize & 7;
    let mut tags = 0xffff_0000u32;
    for i in 0..8 {
        let reg = (top + i) & 7;
        let value = &fx[32 + i * 16..42 + i * 16];
        dst[28 + i * 10..38 + i * 10].copy_from_slice(value);
        let exp = u16::from_le_bytes([value[8], value[9]]) & 0x7fff;
        let tag = if fx[4] & (1 << reg) == 0 {
            3 // empty
        } else if exp == 0 && value[..8] == [0; 8] {
            1 // zero
        } else if exp == 0 || exp == 0x7fff || value[7] & 0x80 == 0 {
            2 // special
        } else {
            0 // finite, normal
        };
        tags |= tag << (reg * 2);
    }
    dst[..2].copy_from_slice(&fx[..2]);
    dst[2..4].fill(0xff);
    dst[4..6].copy_from_slice(&fx[2..4]);
    dst[6..8].fill(0xff);
    dst[8..12].copy_from_slice(&tags.to_le_bytes());
    dst[12..16].copy_from_slice(&fx[8..12]);
    dst[16] = 0x1b;
    dst[18..20].copy_from_slice(&fx[6..8]);
    dst[20..24].copy_from_slice(&fx[16..20]);
    dst[24] = 0x23;
    dst[108..110].copy_from_slice(&fx[2..4]);
}

pub(super) fn import_i387(src: &[u8], fx: &mut [u8]) {
    fx[..2].copy_from_slice(&src[..2]);
    fx[2..4].copy_from_slice(&src[4..6]);
    fx[4] = 0;
    fx[6..8].copy_from_slice(&src[18..20]);
    fx[8..12].copy_from_slice(&src[12..16]);
    fx[16..20].copy_from_slice(&src[20..24]);
    let tags = u16::from_le_bytes([src[8], src[9]]);
    for i in 0..8 {
        if tags >> (2 * i) & 3 != 3 {
            fx[4] |= 1 << i;
        }
        fx[32 + i * 16..42 + i * 16].copy_from_slice(&src[28 + i * 10..38 + i * 10]);
    }
}

pub(crate) fn deliver_pending_signal_linux32(frame: &mut InterruptFrame, call: u32) {
    let next = super::next_linux_handler(|_| false);
    let returned = matches!(call, 119 | 173); // sigreturn: EAX belongs to the program
    let always = frame.rax as u32 == -crate::syscall::linux::ERESTARTNOINTR as u32;
    if !returned && (always || frame.rax as u32 == -crate::syscall::linux::ERESTARTSYS as u32) {
        if always || next.is_none_or(|(_, action, _, _)| action.1 & super::SA_RESTART != 0) {
            frame.rax = call as u64;
            frame.rip -= 2; // INT 0x80
        } else {
            frame.rax = -4i32 as u32 as u64; // EINTR
        }
    }
    let Some((sig, action, active, blocked)) = next else {
        return;
    };
    if !install(frame, sig, action, active, blocked, None) {
        crate::syscall::handlers::sys_exit(128 + SIGSEGV);
    }
}

pub(super) fn synchronous_fault(frame: &mut InterruptFrame, sig: u32, fault: super::LinuxFault) -> bool {
    let blocked = scheduler::current_signal_get_blocked();
    let action = scheduler::current_signal_action(sig);
    action.0 > 1
        && blocked & (1 << sig) == 0
        && install(frame, sig, action, blocked, blocked, Some(fault))
}

pub(super) fn install(
    frame: &mut InterruptFrame,
    sig: u32,
    (handler, flags, restorer, mask): super::LinuxAction,
    active: u64,
    blocked: u64,
    fault: Option<super::LinuxFault>,
) -> bool {
    let rt = flags & SA_SIGINFO != 0;
    let restorer = if flags & SA_RESTORER != 0 {
        restorer
    } else {
        I386_SIGRETURN_PAGE + if rt { 8 } else { 0 }
    };
    if ![handler, restorer]
        .iter()
        .all(|&p| p > 1 && p <= u32::MAX as u64)
    {
        return false;
    }
    let (alt, len) = scheduler::current_altstack(None);
    let on_stack = frame.rsp.wrapping_sub(alt) < len;
    let switch = flags & SA_ONSTACK != 0 && len != 0 && !on_stack;
    let top = if switch { alt + len } else { frame.rsp };
    let Some(base) = top.checked_sub(SIZE + 60).map(|p| (p & !63) + 60) else {
        return false;
    };
    if top > 1u64 << 32
        || base + SIZE > top
        || ((on_stack || switch) && base < alt)
        || !helpers::is_user_range_writable(base, SIZE)
    {
        return false;
    }

    let mut buf = [0u8; FX];
    put(&mut buf, 0, restorer);
    put(&mut buf, 4, sig as u64);
    let old = linux_mask_from_internal(blocked);
    let sc = if rt {
        put(&mut buf, 8, base + INFO as u64);
        put(&mut buf, 12, base + UC as u64);
        let info = scheduler::current_signal_info(sig);
        put(&mut buf, INFO, sig as u64);
        if let Some(fault) = fault {
            put(&mut buf, INFO + 8, fault.code as u64);
            put(&mut buf, INFO + 12, fault.addr);
        } else {
            put(&mut buf, INFO + 8, info.code as u64);
            put(&mut buf, INFO + 12, info.pid as u64);
            put(&mut buf, INFO + 16, info.uid as u64);
            put(&mut buf, INFO + 20, if info.has_value() { info.value } else { info.status as u64 });
        }
        put(&mut buf, UC + 8, alt);
        put(
            &mut buf,
            UC + 12,
            if len == 0 { 2 } else { on_stack as u64 },
        );
        put(&mut buf, UC + 16, len);
        put(&mut buf, RT_MASK, old);
        put(&mut buf, RT_MASK + 4, old >> 32);
        buf[RT_MASK + 8..RT_MASK + 16].copy_from_slice(&I386_SIGRETURN_CODE[8..]);
        RT_SC
    } else {
        put(&mut buf, OLD_EXTRA_MASK, old >> 32);
        buf[OLD_EXTRA_MASK + 4..MAGIC_OFFSET].copy_from_slice(&I386_SIGRETURN_CODE[..8]);
        OLD_SC
    };

    let gs = if scheduler::current_thread_user_gs_base() != 0 {
        ((gdt::TLS_INDEX << 3) | 3) as u64
    } else {
        0
    };
    let context = [
        gs,
        0,
        0x23,
        0x23,
        frame.rdi,
        frame.rsi,
        frame.rbp,
        frame.rsp,
        frame.rbx,
        frame.rdx,
        frame.rcx,
        frame.rax,
        fault.map_or(0, |f| f.trap),
        fault.map_or(0, |f| f.error),
        frame.rip,
        0x1b,
        frame.rflags,
        frame.rsp,
        0x23,
        base + FP as u64,
        old,
        fault.filter(|f| f.trap == 14).map_or(0, |f| f.addr),
    ];
    for (i, value) in context.into_iter().enumerate() {
        put(&mut buf, sc + i * 4, value);
    }
    put(&mut buf, MAGIC_OFFSET, (MAGIC | rt as u32) as u64);
    transfer_fpstate(base + FX as u64, false, Some(&mut buf[FP..]));
    if !helpers::copy_to_user_bytes(base, &buf, FX) {
        return false;
    }
    if flags & SA_RESETHAND != 0 {
        scheduler::current_signal_set_action(sig, 0, 0, 0, 0);
    }
    let mut next = active | mask;
    if flags & LINUX_SA_NODEFER == 0 {
        next |= signal_bit(sig);
    }
    scheduler::current_signal_set_blocked(next);
    frame.rsp = base;
    frame.rip = handler;
    frame.rax = sig as u64;
    frame.rdx = if rt { base + INFO as u64 } else { 0 };
    frame.rcx = if rt { base + UC as u64 } else { 0 };
    frame.rflags &= !0x10500;
    true
}

pub(crate) fn linux_sigreturn32(frame: &mut InterruptFrame, rt: bool) -> u64 {
    let fault = (-14i64) as u64; // EFAULT
    let Some(base) = frame.rsp.checked_sub(if rt { 4 } else { 8 }) else {
        return fault;
    };
    if base & 63 != 60
        || base > (1u64 << 32) - SIZE
        || !helpers::is_user_range_accessible(base, SIZE)
    {
        return fault;
    }
    let Some(mut buf) = helpers::copy_user_bytes(base, FX, FX) else {
        return fault;
    };
    if get(&buf, MAGIC_OFFSET) != (MAGIC | rt as u32) as u64 {
        return fault;
    }
    let sc = if rt { RT_SC } else { OLD_SC };
    let word = |n: usize| get(&buf, sc + n * 4);
    let (ip, sp) = (word(14), word(7));
    if ip == 0 || sp == 0 || word(19) != base + FP as u64 {
        return fault;
    }
    let (low, high) = if rt { (get(&buf, RT_MASK), RT_MASK + 4) } else { (word(20), OLD_EXTRA_MASK) };
    let blocked = (low | get(&buf, high) << 32).rotate_left(1) & !((1 << SIGKILL) | (1 << SIGSTOP));
    scheduler::current_signal_set_blocked(blocked);
    frame.rdi = word(4);
    frame.rsi = word(5);
    frame.rbp = word(6);
    frame.rsp = sp;
    frame.rbx = word(8);
    frame.rdx = word(9);
    frame.rcx = word(10);
    frame.rip = ip;
    frame.rflags = (word(16) & 0x250dd5) | 0x202;
    let result = word(11);
    transfer_fpstate(base + FX as u64, true, Some(&mut buf[FP..]));
    result
}
