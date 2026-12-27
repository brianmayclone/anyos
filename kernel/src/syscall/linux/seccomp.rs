//! Linux seccomp filter mode. Programs are copied once, verified as
//! forward-only classic BPF and retained across fork and exec.
use super::*;
use crate::task::scheduler;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};

const KILL_PROCESS: u32 = 0x80000000;
const KILL_THREAD: u32 = 0;
const TRAP: u32 = 0x30000;
const ERRNO: u32 = 0x50000;
const ALLOW: u32 = 0x7fff0000;
const ACTION: u32 = 0xffff0000;
const AUDIT_ARCH_AARCH64: u32 = 0xc000_00b7;
/// Result register at the start of the handler for TRAP. On ARM64 it is also
/// the first argument, the number of the signal.
const IN_HANDLER: u64 = if cfg!(target_arch = "aarch64") { 31 } else { 0 };
const MAX_INSNS: usize = 4096;
const MAX_CHAIN: usize = 32768;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
struct Insn {
    op: u16,
    yes: u8,
    no: u8,
    k: u32,
}

#[derive(Debug)]
pub(crate) struct Filters {
    programs: Vec<Arc<Vec<Insn>>>,
    cost: usize,
}

impl Filters {
    // A common prefix requires identical installed programs, even when
    // two independently installed filters contain the same instructions.
    pub(crate) fn extends(&self, parent: &Self) -> bool {
        self.programs.len() >= parent.programs.len()
            && self.programs.iter().zip(&parent.programs).all(|(a, b)| Arc::ptr_eq(a, b))
    }
}

impl Drop for Filters {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}

fn program(ptr: u64) -> Result<Vec<Insn>, i32> {
    let n = if compat32() { 8 } else { 16 };
    let header = handlers::helpers::copy_user_bytes(ptr, n, 16).ok_or(EFAULT)?;
    let len = u16::from_le_bytes([header[0], header[1]]) as usize;
    if !(1..=MAX_INSNS).contains(&len) {
        return Err(EINVAL);
    }
    let base = if n == 8 {
        u32::from_le_bytes(header[4..8].try_into().unwrap()) as u64
    } else {
        u64::from_le_bytes(header[8..16].try_into().unwrap())
    };
    let bytes = handlers::helpers::copy_user_bytes(base, len * 8, MAX_INSNS * 8).ok_or(EFAULT)?;
    let mut code = Vec::new();
    code.try_reserve_exact(len).map_err(|_| ENOMEM)?;
    // Intersect initialized scratch words at all forward branch joins.
    let mut init = Vec::new();
    init.try_reserve_exact(len + 1).map_err(|_| ENOMEM)?;
    init.resize(len + 1, u16::MAX);
    init[0] = 0;
    for (i, b) in bytes.chunks_exact(8).enumerate() {
        let op = u16::from_le_bytes([b[0], b[1]]);
        let k = u32::from_le_bytes(b[4..].try_into().unwrap());
        let (yes, no) = (b[2], b[3]);
        let mut mask = init[i];
        let remaining = len - i - 1;
        let mut fallthrough = true;
        match op {
            0x00 | 0x01 | 0x80 | 0x81 | 0x07 | 0x87 | 0x84 => (),
            0x20 if k < 64 && k % 4 == 0 => (),
            0x02 | 0x03 if k < 16 => mask |= 1 << k,
            0x60 | 0x61 if k < 16 && mask & (1 << k) != 0 => (),
            0x04 | 0x0c | 0x14 | 0x1c | 0x24 | 0x2c | 0x3c | 0x44 | 0x4c | 0x54 | 0x5c | 0x6c
            | 0x7c | 0x9c | 0xa4 | 0xac => (),
            0x34 | 0x94 if k != 0 => (),
            0x64 | 0x74 if k < 32 => (),
            0x05 if (k as usize) < remaining => {
                init[i + 1 + k as usize] &= mask;
                fallthrough = false;
            }
            0x15 | 0x1d | 0x25 | 0x2d | 0x35 | 0x3d | 0x45 | 0x4d => {
                if yes.max(no) as usize >= remaining {
                    return Err(EINVAL);
                }
                init[i + 1 + yes as usize] &= mask;
                init[i + 1 + no as usize] &= mask;
                fallthrough = false;
            }
            0x06 | 0x16 => fallthrough = false,
            _ => return Err(EINVAL),
        }
        if fallthrough {
            init[i + 1] &= mask;
        }
        code.push(Insn { op, yes, no, k });
    }
    if !matches!(code[len - 1].op, 0x06 | 0x16) {
        return Err(EINVAL);
    }
    Ok(code)
}

fn evaluate(code: &[Insn], data: &[u32; 16]) -> u32 {
    let (mut a, mut x, mut pc) = (0u32, 0u32, 0usize);
    let mut mem = [0u32; 16];
    while let Some(insn) = code.get(pc) {
        pc += 1;
        let k = insn.k;
        let v = if insn.op & 8 == 0 { k } else { x };
        match insn.op {
            0x06 => return k,
            0x16 => return a,
            0x00 => a = k,
            0x01 => x = k,
            0x80 => a = 64,
            0x81 => x = 64,
            0x20 => a = data[(k / 4) as usize],
            0x02 => mem[k as usize] = a,
            0x03 => mem[k as usize] = x,
            0x60 => a = mem[k as usize],
            0x61 => x = mem[k as usize],
            0x07 => x = a,
            0x87 => a = x,
            0x05 => pc += k as usize,
            op if op & 7 == 5 => {
                let yes = match op & 0xf0 {
                    0x10 => a == v,
                    0x20 => a > v,
                    0x30 => a >= v,
                    _ => a & v != 0,
                };
                pc += if yes { insn.yes } else { insn.no } as usize;
            }
            op => {
                a = match op & 0xf0 {
                    0x00 => a.wrapping_add(v),
                    0x10 => a.wrapping_sub(v),
                    0x20 => a.wrapping_mul(v),
                    0x30 if v != 0 => a / v,
                    0x40 => a | v,
                    0x50 => a & v,
                    0x60 => a.wrapping_shl(v),
                    0x70 => a.wrapping_shr(v),
                    0x80 => a.wrapping_neg(),
                    0x90 if v != 0 => a % v,
                    0xa0 => a ^ v,
                    _ => return KILL_THREAD,
                }
            }
        }
    }
    KILL_PROCESS
}

pub(super) fn mode() -> u64 {
    if scheduler::current_linux_identity().filters.is_some() {
        2
    } else {
        0
    }
}

pub(super) fn syscall(op: u64, flags: u64, ptr: u64) -> u64 {
    const TSYNC: u64 = 1;
    if flags != 0 && !(op == 1 && flags == TSYNC) {
        return linux_err(EINVAL);
    }
    if op == 2 {
        let Some(data) = handlers::helpers::copy_user_bytes(ptr, 4, 4) else {
            return linux_err(EFAULT);
        };
        return match u32::from_le_bytes(data[..].try_into().unwrap()) {
            KILL_PROCESS | KILL_THREAD | ERRNO | ALLOW => 0,
            TRAP if !compat32() => 0,
            _ => linux_err(EOPNOTSUPP),
        };
    }
    if op != 1 {
        return linux_err(EINVAL);
    }
    let id = scheduler::current_linux_identity();
    if !id.no_new_privs && !id.may_admin_mounts(current_linux_id(true)) {
        return linux_err(EACCES);
    }
    let code = match program(ptr) {
        Ok(c) => c,
        Err(e) => return linux_err(e),
    };
    let cost = code.len() + id.filters.as_ref().map_or(0, |f| f.cost + 4);
    if cost > MAX_CHAIN {
        return linux_err(ENOMEM);
    }
    let mut programs = id
        .filters
        .as_ref()
        .map_or_else(Vec::new, |f| f.programs.clone());
    programs.push(Arc::new(code));
    ACTIVE.fetch_add(1, Ordering::Release);
    let next = Arc::new(Filters { programs, cost });
    match scheduler::install_linux_filters(id.filters.as_ref(), next, flags == TSYNC) {
        Ok(()) => 0,
        Err(0) => linux_err(EAGAIN),
        Err(tid) => tid as u64,
    }
}

pub(super) fn check(nr: u32, ip: u64, args: [u64; 6], regs: Option<&mut SyscallRegs>) -> Option<u64> {
    let i386 = regs.is_none();
    if ACTIVE.load(Ordering::Acquire) == 0 {
        return None;
    }
    let filters = scheduler::current_linux_identity().filters?;
    let mut data = [0; 16];
    data[0] = nr;
    data[1] = if cfg!(target_arch = "aarch64") {
        AUDIT_ARCH_AARCH64
    } else if i386 {
        0x40000003
    } else {
        0xc000003e
    };
    for (pair, word) in data[2..]
        .chunks_exact_mut(2)
        .zip(core::iter::once(ip).chain(args))
    {
        pair[0] = word as u32;
        pair[1] = (word >> 32) as u32;
    }
    let mut result = ALLOW;
    for code in filters.programs.iter().rev() {
        let mut action = evaluate(code, &data);
        if !matches!(action & ACTION, ALLOW | KILL_THREAD | KILL_PROCESS | ERRNO)
            && (i386 || action & ACTION != TRAP)
        {
            action = KILL_PROCESS;
        }
        if ((action & ACTION) as i32) < ((result & ACTION) as i32) {
            result = action;
        }
    }
    match result & ACTION {
        ALLOW => None,
        ERRNO => Some(linux_err((result & 0xffff).min(4095) as i32)),
        action => {
            // TRAP consumes the syscall even when a handler is present.
            // No handler, a blocked signal or an invalid frame fails closed.
            if action == TRAP && regs.is_some_and(|frame|
                handlers::deliver_linux_seccomp_trap(frame, nr, result as u16))
            {
                return Some(IN_HANDLER);
            }
            let action = if action == TRAP { KILL_PROCESS } else { action };
            let code = scheduler::LINUX_SECCOMP_EXIT;
            if action == KILL_PROCESS {
                scheduler::exit_linux_group(code);
            }
            if action == KILL_PROCESS || !scheduler::has_live_pd_siblings() {
                if let Some(pd) = scheduler::current_thread_page_directory() {
                    undo_semaphores(pd);
                }
            }
            Some(handlers::sys_exit(code) as u64)
        }
    }
}
