//! Device management and DLL loading syscall handlers.
//!
//! Covers device listing, open/close/read/write/ioctl, IRQ waiting,
//! and dynamic library loading.

use super::helpers::{copy_to_user_bytes, copy_user_bytes, is_valid_user_ptr, read_user_str};

/// sys_devlist - List devices. Each entry is 64 bytes:
///   [0..32]  path (null-terminated)
///   [32..56] driver name (null-terminated, 24 bytes)
///   [56]     driver_type (0=Block,1=Char,2=Network,3=Display,4=Input,5=Audio,6=Output,7=Sensor,8=Monitor,9=Bus,10=Unknown)
///   [57..64] padding (zeroed)
pub fn sys_devlist(buf_ptr: u64, buf_size: u32) -> u32 {
    let devices = crate::drivers::hal::list_devices();
    let count = devices.len();
    if buf_ptr != 0 && buf_size > 0 && is_valid_user_ptr(buf_ptr as u64, buf_size as u64) {
        let entry_size = 64usize;
        let max_entries = buf_size as usize / entry_size;
        let write = max_entries.min(count);
        let total = write * entry_size;
        if total > 0 {
            // Assemble all entries in a kernel-owned buffer (zero-initialized),
            // then copy out once via the mapping-validated helper.
            let mut out = alloc::vec![0u8; total];
            for (i, (path, name, dtype)) in devices.iter().enumerate().take(write) {
                let offset = i * entry_size;
                // Path [0..32]
                let path_bytes = path.as_bytes();
                let plen = path_bytes.len().min(31);
                out[offset..offset + plen].copy_from_slice(&path_bytes[..plen]);
                // Driver name [32..56]
                let name_bytes = name.as_bytes();
                let nlen = name_bytes.len().min(23);
                out[offset + 32..offset + 32 + nlen].copy_from_slice(&name_bytes[..nlen]);
                // Driver type [56]
                out[offset + 56] = match dtype {
                    crate::drivers::hal::DriverType::Block => 0,
                    crate::drivers::hal::DriverType::Char => 1,
                    crate::drivers::hal::DriverType::Network => 2,
                    crate::drivers::hal::DriverType::Display => 3,
                    crate::drivers::hal::DriverType::Input => 4,
                    crate::drivers::hal::DriverType::Audio => 5,
                    crate::drivers::hal::DriverType::Output => 6,
                    crate::drivers::hal::DriverType::Sensor => 7,
                    crate::drivers::hal::DriverType::Monitor => 8,
                    crate::drivers::hal::DriverType::Bus => 9,
                    crate::drivers::hal::DriverType::Unknown => 10,
                };
            }
            // Best-effort write; still return the device count regardless.
            let _ = copy_to_user_bytes(buf_ptr, &out, total);
        }
    }
    count as u32
}

pub fn sys_devopen(path_ptr: u64, _flags: u32) -> u32 {
    let path = unsafe { read_user_str(path_ptr) };
    let devices = crate::drivers::hal::list_devices();
    // ENOENT = 2
    if devices.iter().any(|(p, _, _)| p == path) {
        0
    } else {
        (-2i32) as u32
    }
}

pub fn sys_devclose(_handle: u32) -> u32 {
    0
}
/// Unimplemented — returns -ENOSYS (38).
pub fn sys_devread(_handle: u32, _buf_ptr: u64, _len: u32) -> u32 {
    (-38i32) as u32
}
/// Unimplemented — returns -ENOSYS (38).
pub fn sys_devwrite(_handle: u32, _buf_ptr: u64, _len: u32) -> u32 {
    (-38i32) as u32
}
/// sys_devioctl - Send ioctl to a device by driver type.
/// handle = DriverType as u32 (0=Block,1=Char,2=Network,3=Display,4=Input,5=Audio,6=Output,7=Sensor,8=Monitor,9=Bus)
pub fn sys_devioctl(dtype: u32, cmd: u32, arg: u64) -> u32 {
    use crate::drivers::hal::{device_ioctl_by_type, DriverType};
    // All SYS_DEVIOCTL operations require CAP_DEVICE. The USB class driver
    // owns Bluetooth, independently of the first bus registered in the HAL.
    #[cfg(target_arch = "x86_64")]
    if dtype == 9 {
        use crate::drivers::bluetooth as bt;
        return match cmd {
            // Managed KDRV activation. Both the local and signed paths are
            // admin-only; never accept an arbitrary kernel module path.
            0x0710 => {
                if !crate::task::scheduler::current_thread_is_root() { return (-13i32) as u32; }
                let Some(req) = copy_user_bytes(arg, 24, 24) else { return (-14i32) as u32; };
                let vendor = u16::from_le_bytes(req[..2].try_into().unwrap());
                let product = u16::from_le_bytes(req[2..4].try_into().unwrap());
                let n = u32::from_le_bytes(req[4..8].try_into().unwrap()) as usize;
                let data = u64::from_le_bytes(req[8..16].try_into().unwrap());
                let sig = u64::from_le_bytes(req[16..24].try_into().unwrap());
                if (n, data, sig) == (0, 0, 0) {
                    return crate::drivers::kdrv::activate((vendor, product), None);
                }
                let Some(index) = copy_user_bytes(data, n, 1024 * 1024) else { return (-14i32) as u32; };
                let Some(signature) = copy_user_bytes(sig, 384, 384) else { return (-14i32) as u32; };
                crate::drivers::kdrv::activate((vendor, product), Some((&index, &signature)))
            }
            // Windows driver packages: start the installed one for a device,
            // or read what became of it. Only the administrator can install.
            0x0711 => {
                if !crate::task::scheduler::current_thread_is_root() { return (-13i32) as u32; }
                let Some(at) = copy_user_bytes(arg, 3, 3) else { return (-14i32) as u32; };
                crate::drivers::nt::activate((at[0], at[1], at[2]), false)
            }
            0x0712 => {
                let Some(req) = copy_user_bytes(arg, 16, 16) else { return (-14i32) as u32; };
                let Some(text) = crate::drivers::nt::status((req[0], req[1], req[2])) else { return 0; };
                let room = u32::from_le_bytes(req[4..8].try_into().unwrap()) as usize;
                let n = text.len().min(room).min(1024);
                let out = u64::from_le_bytes(req[8..16].try_into().unwrap());
                if n > 0 && !copy_to_user_bytes(out, &text.as_bytes()[..n], n) { return (-14i32) as u32; }
                n as u32
            }
            // Driver development: load, unload and query a module by name.
            0x0714..=0x0716 => {
                use crate::drivers::module::live;
                if !crate::task::scheduler::current_thread_is_root() { return (-13i32) as u32; }
                let Some(req) = copy_user_bytes(arg, 24, 24) else { return (-14i32) as u32; };
                let word = |at: usize| u32::from_le_bytes(req[at..at + 4].try_into().unwrap()) as usize;
                let pointer = |at: usize| u64::from_le_bytes(req[at..at + 8].try_into().unwrap());
                let Some(name) = copy_user_bytes(pointer(8), word(0), 64) else { return (-14i32) as u32; };
                let Ok(name) = core::str::from_utf8(&name) else { return (-22i32) as u32; };
                match cmd {
                    0x0714 => live::load(name) as u32,
                    0x0715 => live::unload(name) as u32,
                    _ => {
                        let Some(text) = live::status(name) else { return 0; };
                        let n = text.len().min(word(4)).min(1024);
                        if n > 0 && !copy_to_user_bytes(pointer(16), &text.as_bytes()[..n], n) { return (-14i32) as u32; }
                        n as u32
                    }
                }
            }
            // Own drivers: install one from memory, remove it, list all,
            // read what one printed. The
            // reply is text. A negative result comes with a reason.
            0x0717..=0x071a => {
                use crate::{drivers::module::own, syscall::handlers::authorization};
                let Some(req) = copy_user_bytes(arg, 40, 40) else { return (-14i32) as u32; };
                let word = |at: usize| u32::from_le_bytes(req[at..at + 4].try_into().unwrap()) as usize;
                let pointer = |at: usize| u64::from_le_bytes(req[at..at + 8].try_into().unwrap());
                let reply = |text: &str| {
                    let n = text.len().min(word(8));
                    n == 0 || copy_to_user_bytes(pointer(32), &text.as_bytes()[..n], n)
                };
                if cmd == 0x0719 {
                    let text = own::list();
                    return if reply(&text) { text.len().min(word(8)) as u32 } else { (-14i32) as u32 };
                }
                let Some(name) = copy_user_bytes(pointer(16), word(0), 64) else { return (-22i32) as u32; };
                let Ok(name) = core::str::from_utf8(&name) else { return (-22i32) as u32; };
                if cmd == 0x071a {
                    let text = own::printed(name, word(8).min(64 << 10));
                    return if reply(&text) { text.len() as u32 } else { (-14i32) as u32 };
                }
                let action = if cmd == 0x0718 { authorization::REMOVE_DRIVER } else { authorization::INSTALL_DRIVER };
                if !authorization::driver_change(action, name) { return (-13i32) as u32; }
                if cmd == 0x0718 {
                    let code = own::remove(name);
                    authorization::spend(action);
                    return code as u32;
                }
                let Some(file) = copy_user_bytes(pointer(24), word(4), 16 << 20) else { return (-14i32) as u32; };
                let done = own::install(name, &file);
                authorization::spend(action);
                match done {
                    Ok(()) => 0,
                    Err((code, why)) => { reply(&why); code as u32 }
                }
            }
            // A trial never replaces the installed driver package.
            0x071b => {
                use crate::{drivers::network::selection, syscall::handlers::authorization};
                let Some(req) = copy_user_bytes(arg, 4, 4) else { return (-14i32) as u32; };
                let at = [req[0], req[1], req[2]];
                let action = match req[3] {
                    0 => return selection::change(at, None) as u32,
                    1 => authorization::INSTALL_DRIVER,
                    2 | 4 => authorization::REMOVE_DRIVER,
                    // At every start: on, off, and what the next one does
                    3 => authorization::INSTALL_DRIVER,
                    5 => return selection::always(at, None) as u32,
                    _ => return (-22i32) as u32,
                };
                let what = if req[3] > 2 { "Always" } else { "Test" };
                let name = alloc::format!("WiFi-{what}-{:02x}-{:02x}-{}", at[0], at[1], at[2]);
                if !authorization::driver_change(action, &name) { return (-13i32) as u32; }
                let result = match req[3] {
                    3 | 4 => selection::always(at, Some(req[3] == 3)),
                    _ => selection::change(at, Some(req[3] == 1)),
                };
                authorization::spend(action);
                result as u32
            }
            0x071c => graphics_trial(arg),
            // Windows display drivers: 0 whether one can be used on this card,
            // 1 stop, 2 owns desktop, 3 no picture, 4 start before login,
            // 5 finish before login, 6 matching package on the desktop card.
            0x071d => {
                let Some(r) = copy_user_bytes(arg, 4, 4) else { return (-14i32) as u32; };
                let at = (r[0], r[1], r[2]);
                match r[3] {
                    0 => crate::drivers::nt::cards::usable(at),
                    1 | 4 | 5 | 6 if !crate::task::scheduler::current_thread_is_root() => (-13i32) as u32,
                    1 => crate::drivers::nt::cards::stop(at),
                    2 => crate::drivers::nt::cards::shows(at) as u32,
                    3 => crate::drivers::nt::cards::dark() as u32,
                    4 => crate::drivers::nt::activate(at, true),
                    5 => crate::drivers::nt::cards::finish_boot() as u32,
                    6 => crate::drivers::nt::cards::boot_package() as u32,
                    _ => (-22i32) as u32,
                }
            }
            0x0713 if arg == 0 => crate::drivers::nt::revision(),
            0x0700 if arg == 0 => bt::usb_transport::status().0 as u32,
            0x0701 if arg == 0 => if bt::start_discovery() { 0 } else { (-16i32) as u32 },
            0x0702 if arg == 0 => if bt::cancel_discovery() { 0 } else { (-16i32) as u32 },
            0x0704..=0x0708 => {
                let Some(input) = copy_user_bytes(arg, 12, 12) else { return (-14i32) as u32 };
                let owner = crate::task::scheduler::current_tid();
                let Some(out) = bt::usb_transport::pairing(owner, cmd, input[..].try_into().unwrap(), cmd == 0x704 && bt::management::manager(owner))
                else {
                    return (-16i32) as u32;
                };
                if cmd != 0x0705 || copy_to_user_bytes(arg, &out, out.len()) {
                    0
                } else {
                    (-14i32) as u32
                }
            }
            0x709 | 0x70a => {
                let owner = crate::task::scheduler::current_tid();
                if !bt::management::manager(owner) { return (-13i32) as u32 }
                let Some(mut data) = copy_user_bytes(arg, 30, 30) else { return (-14i32) as u32 };
                let ok = bt::usb_transport::bond(owner, cmd == 0x70a, &mut data)
                    && (cmd != 0x709 || copy_to_user_bytes(arg, &data, 30));
                for b in &mut data { unsafe { core::ptr::write_volatile(b, 0) } }
                if ok { 0 } else { (-16i32) as u32 }
            }
            0x70b..=0x70e => {
                use bt::management as desk;
                let tid = crate::task::scheduler::current_tid();
                let ok = match cmd {
                    0x70b => copy_user_bytes(arg, desk::PAGE, desk::PAGE).is_some_and(|p| desk::publish(tid, &p)),
                    0x70c => {
                        let mut rows = [0; desk::PAGE];
                        desk::read(tid, &mut rows) && copy_to_user_bytes(arg, &rows, desk::PAGE)
                    }
                    0x70d => copy_user_bytes(arg, 7, 7).is_some_and(|r| desk::request(tid, &r)),
                    _ => desk::take(tid).is_some_and(|r| copy_to_user_bytes(arg, &r, 7)),
                };
                if ok { 0 } else { (-16i32) as u32 }
            }
            0x0703 => {
                let Some(input) = copy_user_bytes(arg, 4, 4) else { return (-14i32) as u32 };
                let first = u32::from_le_bytes(input[..4].try_into().unwrap());
                let mut out = [0; bt::DISCOVERY_PAGE_SIZE];
                let count = bt::discovery_page(first as usize, &mut out);
                // The device lock is released before touching user memory.
                if copy_to_user_bytes(arg, &out, out.len()) { count } else { (-14i32) as u32 }
            }
            _ => (-22i32) as u32,
        };
    }
    let driver_type = match dtype {
        0 => DriverType::Block,
        1 => DriverType::Char,
        2 => DriverType::Network,
        3 => DriverType::Display,
        4 => DriverType::Input,
        5 => DriverType::Audio,
        6 => DriverType::Output,
        7 => DriverType::Sensor,
        8 => DriverType::Monitor,
        _ => return (-22i32) as u32, // EINVAL
    };
    match device_ioctl_by_type(driver_type, cmd, arg as u32) {
        Ok(val) => val,
        Err(_) => (-5i32) as u32, // EIO
    }
}
pub fn sys_irqwait(_irq: u32) -> u32 {
    0
}

// =========================================================================
// DLL (SYS_DLL_LOAD)
// =========================================================================

/// sys_dll_load - Load/map a DLL into the current process.
/// arg1=path_ptr (null-terminated), arg2=path_len (unused, null-terminated).
/// Returns base virtual address of the DLL, or 0 on failure.
pub fn sys_dll_load(path_ptr: u64, _path_len: u32) -> u32 {
    if path_ptr == 0 {
        return 0;
    }
    let path = &crate::fs::vfs::path::normalize_path(unsafe { read_user_str(path_ptr) })[..];
    // Try existing loaded DLLs first
    if let Some(base) = crate::task::dll::get_dll_base(path) {
        let mapped = crate::task::dll::ensure_dll_mapped_current(path).unwrap_or(base);
        if path == "/Libraries/libfont.so" {
            let phys = crate::memory::virtual_mem::virt_to_phys(
                crate::memory::address::VirtAddr::new(mapped),
            )
            .unwrap_or(0);
            let pte =
                crate::memory::virtual_mem::read_pte(crate::memory::address::VirtAddr::new(mapped));
            let user_bytes = copy_user_bytes(mapped as u64, 4, 4);
            crate::serial_verbose_println!(
                "[dll] existing {} -> base={:#x} phys={:#x} pte={:#x} user={}",
                path,
                mapped,
                phys,
                pte,
                match user_bytes {
                    Some(b) if b.len() == 4 =>
                        alloc::format!("{:02x} {:02x} {:02x} {:02x}", b[0], b[1], b[2], b[3]),
                    _ => alloc::format!("(unreadable)"),
                }
            );
        }
        return mapped as u32;
    }
    // Try loading from filesystem (dload)
    match crate::task::dll::load_dll_dynamic(path) {
        Some(base) => {
            let mapped = crate::task::dll::ensure_dll_mapped_current(path).unwrap_or(base);
            if path == "/Libraries/libfont.so" {
                let phys = crate::memory::virtual_mem::virt_to_phys(
                    crate::memory::address::VirtAddr::new(mapped),
                )
                .unwrap_or(0);
                let pte = crate::memory::virtual_mem::read_pte(
                    crate::memory::address::VirtAddr::new(mapped),
                );
                let user_bytes = copy_user_bytes(mapped as u64, 4, 4);
                crate::serial_verbose_println!(
                    "[dll] fresh {} -> base={:#x} phys={:#x} pte={:#x} user={}",
                    path,
                    mapped,
                    phys,
                    pte,
                    match user_bytes {
                        Some(b) if b.len() == 4 =>
                            alloc::format!("{:02x} {:02x} {:02x} {:02x}", b[0], b[1], b[2], b[3]),
                        _ => alloc::format!("(unreadable)"),
                    }
                );
            }
            mapped as u32
        }
        None => 0,
    }
}

/// Write a u32 value to a shared DLIB page.
/// arg1 = dll_base_vaddr (lower 32 bits), arg2 = offset, arg3 = value.
/// Used by compositor to write theme field to uisys shared RO pages.
pub fn sys_set_dll_u32(dll_base_lo: u32, offset: u32, value: u32) -> u32 {
    let dll_base = dll_base_lo as u64;
    if crate::task::dll::set_dll_u32(dll_base, offset as u64, value) {
        0
    } else {
        (-22i32) as u32 // EINVAL
    }
}

#[cfg(target_arch = "x86_64")]
fn graphics_trial(arg: u64) -> u32 {
    use crate::{drivers::module::graphics_trial, syscall::handlers::authorization};
    let Some(req) = copy_user_bytes(arg, 12, 12) else { return (-14i32) as u32; };
    let at = [req[0], req[1], req[2]];
    let number = u64::from_le_bytes(req[4..12].try_into().unwrap());
    // 3 and 4: at every start, on and off. 5: what the next start will do.
    if matches!(req[3], 3..=5) {
        if number != 0 || (req[3] != 3 && at != [0; 3]) {
            return (-22i32) as u32;
        }
        if req[3] == 5 {
            let (at, state) = match graphics_trial::always() {
                Ok(Some(found)) => found,
                Ok(None) => return 0,
                Err(code) => return code as u32,
            };
            let mut out = [0; 12];
            out[..3].copy_from_slice(&at);
            return if copy_to_user_bytes(arg, &out, 12) { state as u32 + 1 } else { (-14i32) as u32 };
        }
        let on = req[3] == 3;
        let action = if on { authorization::INSTALL_DRIVER } else { authorization::REMOVE_DRIVER };
        if !authorization::driver_change(action, "i915-Always") {
            return (-13i32) as u32;
        }
        let result = graphics_trial::set_always(on.then_some(at));
        authorization::spend(action);
        return result.err().unwrap_or(0) as u32;
    }
    let (action, cancel) = match req[3] {
        0 if number == 0 && at == [0; 3] => {
            let (at, state, number) = match graphics_trial::status() {
                Ok(Some(fields)) => fields,
                Ok(None) => return 0,
                Err(code) => return code as u32,
            };
            let mut out = [0; 12];
            out[..3].copy_from_slice(&at);
            out[3] = state;
            out[4..].copy_from_slice(&number.to_le_bytes());
            return if copy_to_user_bytes(arg, &out, 12) { state as u32 } else { (-14i32) as u32 };
        }
        1 if number == 0 => (authorization::INSTALL_DRIVER, None),
        2 if number != 0 => (authorization::REMOVE_DRIVER, Some(number)),
        _ => return (-22i32) as u32,
    };
    let subject = alloc::format!("i915-Test-{:02x}-{:02x}-{}-{:016x}", at[0], at[1], at[2], number);
    if !authorization::driver_change(action, &subject) { return (-13i32) as u32; }
    let result = graphics_trial::change(at, cancel);
    authorization::spend(action);
    result.err().unwrap_or(0) as u32
}
