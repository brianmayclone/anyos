//! Calls that stay open to a confined macOS program (`task::confinement`).
//! It works with the descriptors and the memory that it has, reads the files
//! that its rules name, and starts threads. With the internet among its rules
//! it opens connections, but takes none. The list is separate from the one
//! in `macos`, so that a call added there stays closed here.
use super::{linux_err, EFAULT, EINVAL, EPERM};
use crate::syscall::handlers;
use crate::task::confinement::{self, Confinement};

/// The process gives up its rights. `ptr` names the folders to be read.
pub(super) fn enter(ptr: u64, len: u64) -> u64 {
    if len > confinement::MAX_BYTES as u64 {
        return linux_err(EINVAL);
    }
    let text = if len == 0 { Some(alloc::vec::Vec::new()) } else { handlers::helpers::copy_user_bytes(ptr, len as usize, confinement::MAX_BYTES) };
    let Some(text) = text else { return linux_err(EFAULT) };
    let Some(next) = Confinement::new(&text) else { return linux_err(EINVAL) };
    if crate::task::scheduler::confine_process(next) { 0 } else { linux_err(EPERM) }
}

fn internet() -> bool {
    confinement::current().is_some_and(|own| own.has_internet())
}

fn own(tid: u64) -> bool {
    tid as u32 == 0 || confinement::own_task(tid as u32)
}

pub(super) fn allows(nr: u64, a: [u64; 6]) -> bool {
    match nr {
        // Descriptors and memory of its own.
        0 | 1 | 3 | 5 | 7..=15 | 17..=20 | 22..=28 | 32..=40 | 53 | 72..=75 | 77 | 149 | 150 | 213 | 221 | 228..=233
        | 270 | 271 | 281 | 283..=287 | 290..=293 | 310 | 311 | 319 | 436 => true,
        // Descriptors: close on exec, blocking, waiting bytes, size of a terminal.
        16 => matches!(a[1] as u32, 0x5450 | 0x5451 | 0x5421 | 0x541b | 0x5401 | 0x5413),
        // Connected sockets only, no address and no new connection. Sockets
        // with a name in the file system refuse both themselves.
        44 => a[4] == 0 || internet(),
        // Besides connections, the list of the network's own addresses (netlink
        // for routes), which programs choose the kind of a connection by.
        41 => (matches!(a[0], 2 | 10) && matches!(a[1] & 0xf, 1 | 2) && matches!(a[2], 0 | 6 | 17)
            || a[0] == 16 && matches!(a[1] & 0xf, 2 | 3) && a[2] == 0) && internet(),
        42 | 49 => internet(),
        45..=48 | 51 | 52 | 54 | 55 => true,
        // Files. The rules decide about their content, attributes are visible.
        // A new or gone name is refused outside of the folders for changes.
        82 | 83 | 84 | 87 | 258 | 263 | 264 => true,
        2 | 4 | 6 | 21 | 79 | 80 | 81 | 89 | 137 | 138 | 193 | 196 | 217 | 254 | 255 | 257 | 262 | 267 | 269 | 294 | 439 => true,
        // Threads and signals within the process.
        56 => a[0] & 0x10000 != 0,
        62 => a[0] as i64 > 0 && a[0] <= u32::MAX as u64 && own(a[0]),
        140 | 141 => a[0] == 0 && own(a[1]),
        142..=145 | 204 => own(a[0]),
        60 | 61 | 127 | 128 | 130 | 131 | 146 | 147 | 157 | 158 | 186 | 200 | 202 | 218 | 234 | 247 | 273 => true,
        // Time, numbers about the computer, the own identity.
        63 | 95..=100 | 102 | 104 | 107 | 108 | 110 | 111 | 115 | 118 | 120 | 121 | 124 | 201 | 302 | 318 => true,
        _ => false,
    }
}
