//! System calls of the MXE host, the only program of this process type.
//!
//! The host translates the macOS interface to Linux calls. Everything it does
//! not use stays closed: a macOS program runs in the same process and can
//! issue any call itself. Each call needs the capability of its native
//! counterpart. File access is checked in `fs::vfs::foreign`, and what a
//! process may do that has confined itself in `confined`.
//!
//! An allowed call goes to `linux::dispatch` and nowhere else. The start of
//! such a process is in `task::loader::macos`.
use super::{linux, SyscallRegs};
use crate::task::capabilities::*;
use alloc::string::String;
use alloc::vec::Vec;

mod confined;

const EPERM: i32 = 1;
const ESRCH: i32 = 3;
const EFAULT: i32 = 14;
const EINVAL: i32 = 22;
const ENOSYS: i32 = 38;

/// The result of a refused call, as Linux gives it.
fn linux_err(errno: i32) -> u64 {
    -(errno as i64) as u64
}

const THREAD_CALL: u64 = 0x10000; // CLONE_THREAD
/// "MXLK": the process confines itself.
const CONFINE: u64 = 0x4d58_4c4b;
const NEW_NAMESPACES: u64 = 0x7e02_0000;

/// Vulkan of the graphics card, see `syscall::vulkan`. The host has a driver of
/// its own for the processor and asks only for a card.
const GRAPHICS: u64 = 0x4159_564e;
/// `aos`, see `handlers::commands`
const COMMANDS: u64 = 0x4159_434d;

/// The file that tells programs which name server the network has. macOS
/// keeps it up to date, so it is made from the configuration on each access.
pub(super) const RESOLVER: u16 = 0x3a00;

pub(super) fn is_resolver(path: &str) -> bool {
    matches!(path, "/etc/resolv.conf" | "/private/etc/resolv.conf" | "/var/run/resolv.conf" | "/private/var/run/resolv.conf")
        && crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::MacX86_64
}

pub(super) fn resolver() -> Vec<u8> {
    let config = crate::net::config();
    let mut text = String::new();
    if config.dns.0 != [0; 4] {
        text += &alloc::format!("nameserver {}\n", config.dns);
    }
    if !config.ipv6_dns.is_unspecified() {
        text += &alloc::format!("nameserver {}\n", config.ipv6_dns);
    }
    text.into_bytes()
}

/// `None` closes the call.
fn required(nr: u64, a1: u64, a2: u64, a3: u64) -> Option<CapSet> {
    Some(match nr {
        // Descriptors, memory, signals, time, identity.
        0 | 1 | 3 | 5 | 7..=20 | 23..=28 | 32..=40 | 63 | 72..=75 | 77 | 79 | 95..=100 | 102 | 104..=121
        | 124 | 127 | 128 | 130 | 131 | 138 | 140 | 142..=147 | 158 | 160 | 162 | 186 | 201 | 202 | 204
        | 213 | 218 | 221 | 228..=233 | 270 | 271 | 273 | 281 | 283..=287 | 290..=292 | 302 | 318 => 0,
        149 | 150 | 310 | 311 | 436 => 0, // keep in memory, copy within the own address space, close many
        60 | 61 | 247 => 0, // exit and waiting for own children
        0x4159_5043 if a1 <= 2 => CAP_AUDIO, // output of sound
        GRAPHICS => CAP_DISPLAY,
        157 if matches!(a1, 3 | 4 | 15 | 16) => 0, // prctl: dumpable, name
        200 | 234 => 0, // tkill and tgkill, limited to own threads below
        2 | 4 | 6 | 21 | 76 | 80..=94 | 137 | 191..=196 | 217 | 235 | 253..=255 | 257 | 258 | 260..=269 | 280
        | 294 | 316 | 439 => {
            CAP_FILESYSTEM
        }
        133 if a2 & 0o170000 == 0o010000 => CAP_FILESYSTEM, // named pipe
        319 => CAP_SHM, // memory without a name, for windows
        29..=31 | 64..=67 => CAP_SHM, // memory and semaphores by number, limited to the user
        22 | 53 | 293 => CAP_PIPE,
        41 if a1 == 1 => CAP_PIPE,
        41 if matches!(a1, 2 | 10) => CAP_NETWORK,
        41 if a1 == 16 && a3 == 0 => CAP_NETWORK, // list of the network interfaces
        42..=52 | 54 | 55 | 288 => 0, // the socket call decided
        56 if a1 & NEW_NAMESPACES != 0 => return None,
        56 if a1 & THREAD_CALL != 0 => CAP_THREAD,
        56..=59 | 62 | 141 | COMMANDS => CAP_PROCESS,
        _ => return None,
    })
}

pub(super) fn dispatch(regs: &mut SyscallRegs) -> u64 {
    let arguments = [regs.rdi, regs.rsi, regs.rdx, regs.r10, regs.r8, regs.r9];
    if regs.rax == CONFINE {
        return confined::enter(regs.rdi, regs.rsi);
    }
    match required(regs.rax, regs.rdi, regs.rsi, regs.rdx) {
        None => {
            crate::serial_verbose_println!("mxe: call {} is not available", regs.rax);
            linux_err(ENOSYS)
        }
        Some(caps) if crate::task::scheduler::current_thread_capabilities() & caps != caps => linux_err(EPERM),
        Some(_) if crate::task::confinement::current().is_some() && !confined::allows(regs.rax, arguments) => {
            crate::serial_verbose_println!("mxe: confined process may not use call {} ({:x}, {:x}, {:x})", regs.rax, regs.rdi, regs.rsi, regs.rdx);
            linux_err(EPERM)
        }
        Some(_) if matches!(regs.rax, 200 | 234) && !crate::task::confinement::own_task(if regs.rax == 200 { regs.rdi } else { regs.rsi } as u32) => {
            linux_err(ESRCH)
        }
        Some(_) if regs.rax == GRAPHICS => super::vulkan::call(arguments),
        Some(_) => linux::dispatch(regs),
    }
}
