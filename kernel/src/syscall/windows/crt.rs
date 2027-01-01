//! wxe CRT / Win32 helper services.
//!
//! These back the C runtime and the higher-level Win32 surface that cmd.exe
//! relies on: a process-local heap, UTF-16 <-> UTF-8 console I/O, environment
//! and directory queries, a minimal wide `printf`, and `mem*`. They return
//! their result directly in RAX (not an NTSTATUS) and are dispatched from
//! `super::dispatch`. Being a child module, this file can use the parent's
//! private helpers directly.

use super::small_heap;
use super::{
    align_up, current_process_pd, dos_path_to_native, is_syscall_error, map_fd_handle,
    read_user_cstr_owned, read_user_u16, read_user_u64, read_user_utf16_z, stack_arg,
    write_u16_raw, write_u32_raw, write_user_u32, INVALID_HANDLE_VALUE,
    MAX_NT_IO_COPY, MAX_WXE_STRING, PAGE_SIZE, STD_ERROR_HANDLE, STD_INPUT_HANDLE,
    STD_OUTPUT_HANDLE, WXE_DRIVE_C_ROOT, WXE_PROCESSES, WXE_PROCESS_BLOCK_BASE,
};
use crate::syscall::SyscallRegs;
use alloc::string::String;
use alloc::vec::Vec;

const WXE_HEAP_MAX_BLOCK: u64 = 0x4000_0000; // 1 GiB sanity cap

/// Large blocks own entire mappings. Smaller allocations share pages with
/// slots of the same size. Ownership and lengths stay in the process pool.
pub(super) fn wxe_heap_alloc(size: u64) -> u64 {
    let req = if size == 0 { 1 } else { size };
    if req > WXE_HEAP_MAX_BLOCK {
        return 0;
    }
    if req <= small_heap::MAX {
        if let Some(ptr) = small_heap::take(req, None) {
            // Reused slots must provide the same zeroing as a fresh mapping.
            if !crate::syscall::handlers::helpers::is_user_range_writable(ptr, req) {
                wxe_heap_free(ptr);
                return 0;
            }
            unsafe { core::ptr::write_bytes(ptr as *mut u8, 0, req as usize) };
            return ptr;
        }
    }
    let total = align_up(req, PAGE_SIZE);
    let base = crate::syscall::handlers::map_data(total, !is_pe32());
    if base == u64::MAX || base == 0 {
        return 0;
    }
    if req <= small_heap::MAX {
        if let Some(ptr) = small_heap::take(req, Some(base)) {
            return ptr;
        }
        unmap(base, total);
        return 0;
    }
    if !small_heap::track_large(base, req) {
        unmap(base, total);
        return 0;
    }
    base
}

fn unmap(base: u64, total: u64) {
    if is_pe32() {
        if base <= u32::MAX as u64
            && crate::syscall::handlers::sys_munmap(base as u32, total as u32) == 0
        {
            // Reuse temporary workspaces before advancing through PE32
            // address space and interleaving them with long-lived records.
            if let Some(pd) = crate::task::scheduler::current_thread_page_directory() {
                crate::memory::vma::reconsider_low_gap(pd, base as u32);
            }
        }
    } else {
        let _ = crate::syscall::handlers::sys_munmap_u64(base, total);
    }
}

pub(super) fn wxe_heap_free(ptr: u64) -> u64 {
    if ptr == 0 {
        return 1;
    }
    match small_heap::release(ptr) {
        Some(Some((base, bytes))) => unmap(base, bytes),
        Some(None) => {}
        None => return 0,
    }
    1
}

pub(super) fn wxe_heap_realloc(ptr: u64, size: u64) -> u64 {
    if ptr == 0 {
        return wxe_heap_alloc(size);
    }
    let old_size = wxe_heap_size(ptr);
    if old_size == 0 {
        return 0;
    }
    let new_ptr = wxe_heap_alloc(size);
    if new_ptr == 0 {
        return 0;
    }
    let copy = core::cmp::min(old_size, size) as usize;
    if copy > 0
        && crate::syscall::handlers::helpers::is_user_range_accessible(ptr, copy as u64)
        && crate::syscall::handlers::helpers::is_user_range_accessible(new_ptr, copy as u64)
    {
        unsafe {
            core::ptr::copy_nonoverlapping(ptr as *const u8, new_ptr as *mut u8, copy);
        }
    }
    wxe_heap_free(ptr);
    new_ptr
}

pub(super) fn wxe_heap_size(ptr: u64) -> u64 {
    small_heap::size(ptr).unwrap_or(0)
}

/// WriteConsoleW: convert `count` UTF-16 units to UTF-8 and write to the fd.
pub(super) fn wxe_console_write_w(handle: u64, buffer: u64, count_chars: u64, written_ptr: u64) -> u64 {
    let Some(fd) = map_fd_handle(handle) else {
        return 0;
    };
    let count = (count_chars as usize).min(1 << 20);
    let mut units = Vec::with_capacity(count.min(4096));
    for i in 0..count {
        match read_user_u16(buffer + (i as u64) * 2) {
            Some(u) => units.push(u),
            None => break,
        }
    }
    let text = String::from_utf16_lossy(&units);
    crate::syscall::handlers::write_fd_kernel(fd, text.as_bytes());
    if written_ptr != 0 {
        let _ = write_user_u32(written_ptr, count as u32);
    }
    1
}

/// WriteConsoleA / raw byte write to the console fd.
pub(super) fn wxe_console_write_a(handle: u64, buffer: u64, count_bytes: u64, written_ptr: u64) -> u64 {
    let Some(fd) = map_fd_handle(handle) else {
        return 0;
    };
    let count = (count_bytes as usize).min(1 << 20);
    let Some(bytes) = crate::syscall::handlers::helpers::copy_user_bytes(buffer, count, count.max(1))
    else {
        return 0;
    };
    crate::syscall::handlers::write_fd_kernel(fd, &bytes);
    if written_ptr != 0 {
        let _ = write_user_u32(written_ptr, count as u32);
    }
    1
}

/// ReadConsoleW: one line of UTF-8 input as UTF-16. The terminal ends it with
/// LF, the program gets CR LF. What does not fit comes with the next call.
pub(super) fn wxe_console_read_w(handle: u64, buffer: u64, count_chars: u64, read_ptr: u64) -> u64 {
    // Lines have an echo again after the program has read single keys.
    super::console::keys(false);
    let Some(fd) = map_fd_handle(handle) else {
        return 0;
    };
    let count = count_chars as u32 as usize;
    let mut units = 0usize;
    let mut unreadable = false;
    // False once the buffer is full. The unit then comes with the next call.
    let mut put = |unit: u16| {
        if units == count {
            console_rest(unit);
            return false;
        }
        let stored = write_user_u16(buffer + units as u64 * 2, unit);
        unreadable |= !stored;
        units += usize::from(stored);
        stored
    };
    let mut ended = count == 0;
    let mut room = count;
    let read = super::console_events::Read::begin();
    if !ended {
        let rest = console_rest(0);
        if rest != 0 {
            ended = !put(rest) || rest == 10 || count == 1;
            room -= 1;
        }
    }
    let mut character: Vec<u8> = Vec::new();
    let mut one = [0u8; 1];
    while !ended {
        let n = crate::syscall::handlers::read_fd_kernel(fd, &mut one, true);
        if n == 0 {
            if crate::task::scheduler::user_retirement_requested() {
                return 0;
            }
            if read.aborted() {
                units = 0;
                break;
            }
            crate::syscall::handlers::sys_sleep(5);
            continue;
        }
        // The buffer is one byte: anything other than 1 is an error / EAGAIN
        // sentinel (e.g. u32::MAX), not a real read.
        if n != 1 {
            break;
        }
        match one[0] {
            b'\r' => continue,
            b'\n' => {
                let _ = put(13) && put(10);
                break;
            }
            byte => character.push(byte),
        }
        let text = match core::str::from_utf8(&character) {
            Ok(text) => text.chars().next(),
            Err(error) if error.error_len().is_none() && character.len() < 4 => continue,
            Err(_) => None,
        };
        let mut pair = [0u16; 2];
        for unit in text.unwrap_or('\u{fffd}').encode_utf16(&mut pair) {
            ended |= !put(*unit);
            room = room.saturating_sub(1);
        }
        character.clear();
        ended |= room == 0;
    }
    if unreadable {
        return 0;
    }
    if read_ptr != 0 {
        let _ = write_user_u32(read_ptr, units as u32);
    }
    1
}

/// What the last line still owes, or 0. Stores the new state.
fn console_rest(now: u16) -> u16 {
    let Some(pd) = current_process_pd() else { return 0 };
    let mut processes = WXE_PROCESSES.lock();
    processes.iter_mut().find(|p| p.pd == pd).map_or(0, |p| core::mem::replace(&mut p.console_rest, now))
}

/// The terminal behind a descriptor.
pub(super) fn console_input_id(fd: u32) -> Option<u32> {
    match crate::task::scheduler::current_fd_get(fd)?.kind {
        crate::fs::fd_table::FdKind::PtySlave { pty_id } => Some(pty_id),
        _ => None,
    }
}

fn console_error(code: u32) -> u64 {
    write_user_u32(super::last_error_address(), code);
    0
}

// Standard streams can be redirected. Only the terminal variants participate
// in the console API. A null handle must not alias native descriptor zero.
fn console_stream(handle: u64) -> Option<(usize, Option<u32>)> {
    use crate::fs::fd_table::FdKind;
    // PE32 programs pass the numbers in 32 bits.
    let slot = match handle as u32 as i32 as u64 {
        _ if handle >> 32 != 0 && handle >> 31 != 0x1_FFFF_FFFF => return None,
        STD_INPUT_HANDLE => 0,
        STD_OUTPUT_HANDLE => 1,
        STD_ERROR_HANDLE => 2,
        _ => return opened_console(handle),
    };
    let pty = match crate::task::scheduler::current_fd_get(slot)?.kind {
        FdKind::Tty if super::files::redirected(slot) => return None,
        FdKind::Tty => None,
        FdKind::PtySlave { pty_id } if !crate::ipc::pty::is_terminal(pty_id) => return None,
        FdKind::PtySlave { pty_id } => Some(pty_id),
        _ => return None,
    };
    Some((usize::from(slot != 0), pty))
}

/// A handle that open_console() returned, or a copy of a standard handle.
fn opened_console(handle: u64) -> Option<(usize, Option<u32>)> {
    use crate::fs::fd_table::FdKind;
    let fd = u32::try_from(handle).ok().filter(|fd| *fd > 2)?;
    let pty = match crate::task::scheduler::current_fd_get(fd)?.kind {
        FdKind::PtySlave { pty_id } => Some(pty_id),
        FdKind::Tty => None,
        _ => return None,
    };
    let pd = current_process_pd()?;
    let input = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)?.console_inputs.contains(&fd);
    if pty.is_none() && super::files::redirected(u32::from(!input)) {
        return None;
    }
    Some((usize::from(!input), pty))
}

/// DuplicateHandle made `copy` of `handle`. It reads if the original does.
pub(super) fn console_copied(handle: u64, copy: u32) {
    let (Some(fd), Some(pd)) = (map_fd_handle(handle), current_process_pd()) else { return };
    if let Some(process) = WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd) {
        let input = fd == 0 || process.console_inputs.contains(&fd);
        note_input(&mut process.console_inputs, copy, input);
    }
}

/// The number may have belonged to another console handle before.
fn note_input(inputs: &mut Vec<u32>, fd: u32, input: bool) {
    inputs.retain(|&other| other != fd);
    if input {
        inputs.push(fd);
    }
}

/// CONIN$ and CONOUT$ lead to the console even if the standard streams are
/// redirected. Without a terminal it is a hidden one, as for a program that
/// was started without a window.
pub(super) fn open_console(input: bool) -> Option<u64> {
    let standard = if input { STD_INPUT_HANDLE } else { STD_OUTPUT_HANDLE };
    let stream = console_stream(standard);
    // Closing this constant has no effect. PE32 programs have the descriptors
    // themselves as standard handles, so they get another one to close.
    let pe32 = crate::task::scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    if stream.is_some() && !pe32 {
        return Some(standard);
    }
    let pd = current_process_pd()?;
    let pty_id = stream.and_then(|(_, pty)| pty).or_else(|| super::console::own_pty(pd))
        .unwrap_or_else(crate::task::scheduler::current_thread_pty_id);
    let fd = crate::task::scheduler::current_fd_alloc(crate::fs::fd_table::FdKind::PtySlave { pty_id })?;
    let mut processes = WXE_PROCESSES.lock();
    if let Some(process) = processes.iter_mut().find(|p| p.pd == pd) {
        note_input(&mut process.console_inputs, fd, input);
    }
    Some(fd as u64)
}

fn console_result(ptr: u64, value: u32) -> u64 {
    if ptr != 0 && write_user_u32(ptr, value) { 1 } else { console_error(87) }
}

pub(super) fn console_get_mode(handle: u64, ptr: u64) -> u64 {
    let Some((index, _)) = console_stream(handle) else { return console_error(6) };
    let Some(pd) = current_process_pd() else { return console_error(6) };
    let mode = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)
        .map(|p| p.console_modes[index]);
    match mode {
        Some(value) => console_result(ptr, value),
        None => console_error(6),
    }
}

pub(super) fn console_set_mode(handle: u64, mode: u64) -> u64 {
    let Some((index, _)) = console_stream(handle) else { return console_error(6) };
    let mode = mode as u32;
    let mask = if index == 0 { 0x3ff } else { 0x1f };
    // Echo requires line input. stdout and stderr share one screen buffer.
    if mode & !mask != 0 || (index == 0 && mode & 6 == 4) {
        return console_error(87);
    }
    let Some(pd) = current_process_pd() else { return console_error(6) };
    let mut processes = WXE_PROCESSES.lock();
    let process = processes.iter_mut().find(|p| p.pd == pd).map(|process| {
        process.console_modes[index] = mode;
        process.identity.map_or(0, |(pid, _)| pid)
    });
    drop(processes);
    if let Some(pid) = process {
        if index == 0 {
            crate::ipc::pty::windows_keys(pid, !super::console_events::processed(mode));
        }
        return 1;
    }
    console_error(6)
}

pub(super) fn console_input_events(handle: u64, ptr: u64) -> u64 {
    let Some((0, pty)) = console_stream(handle) else { return console_error(6) };
    // The WXE terminal currently exposes a byte queue, not INPUT_RECORDs.
    let available = match pty {
        Some(id) => crate::ipc::pty::bytes_available(id),
        None => crate::ipc::pipe::bytes_available(crate::task::scheduler::current_thread_stdin_pipe()),
    };
    console_result(ptr, available)
}

pub(super) fn wxe_get_console_screen_info(handle: u64, info_ptr: u64) -> u64 {
    let Some((1, pty)) = console_stream(handle) else { return console_error(6) };
    let (rows, cols) = pty.and_then(crate::ipc::pty::get_winsize)
        .filter(|&(r, c)| r > 0 && c > 0).unwrap_or((25, 80));
    let fields = [cols, rows, 0, 0, 7, 0, 0, cols - 1, rows - 1, cols, rows];
    let mut bytes = [0u8; 22];
    for (dst, field) in bytes.chunks_exact_mut(2).zip(fields) {
        dst.copy_from_slice(&field.to_le_bytes());
    }
    if info_ptr == 0 || !crate::syscall::handlers::helpers::copy_to_user_bytes(info_ptr, &bytes, bytes.len()) {
        return console_error(87);
    }
    1
}

/// GetStartupInfoW: size and requested window state, everything else is zero.
/// Returns that state plus 0x100, or 0 without one. A NULL pointer only asks.
pub(super) fn wxe_get_startup_info_w(ptr: u64) -> u64 {
    const STARTUPINFOW_SIZE: u64 = 104;
    let show = current_process_pd()
        .and_then(|pd| WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)?.startup_show);
    let state = show.map_or(0, |show| 0x100 | show as u64);
    if ptr == 0 {
        return state;
    }
    if !crate::syscall::handlers::helpers::is_user_range_accessible(ptr, STARTUPINFOW_SIZE)
    {
        return 0;
    }
    unsafe {
        core::ptr::write_bytes(ptr as *mut u8, 0, STARTUPINFOW_SIZE as usize);
        write_u32_raw(ptr, 0, STARTUPINFOW_SIZE as u32); // cb
        if let Some(show) = show {
            write_u32_raw(ptr, 60, 1); // dwFlags: STARTF_USESHOWWINDOW
            write_u32_raw(ptr, 64, show as u32); // wShowWindow
        }
    }
    state
}

// Reserved PE32 TEB word shared with msi_schedule.h. This is only an
// environment overlay for hosted actions. It must never confer privileges.
pub(super) const TEMP_SCOPE: u64 = 0x81c;
pub(super) const MACHINE_TEMP: u32 = 0x544d5031;
pub(super) fn machine_temp() -> bool {
    is_pe32() && super::current_process_teb_base().checked_add(TEMP_SCOPE)
        .and_then(super::read_user_u32) == Some(MACHINE_TEMP)
}

pub(super) fn environment_value(pd: u64, key: &str) -> Option<String> {
    if matches!(key, "TMP" | "TEMP") && machine_temp() {
        let table = WXE_PROCESSES.lock();
        let scope = &table.iter().find(|p| p.pd == pd)?.execution_temp;
        return if key == "TMP" { scope.tmp.clone() } else { scope.temp.clone() };
    }
    crate::task::env::get(pd, key)
}

/// GetEnvironmentVariableW. Returns the character count (excluding the NUL) on
/// success, or 0 if the variable is not set.
pub(super) fn wxe_get_env_var_w(name_ptr: u64, buf_ptr: u64, size_chars: u64) -> u64 {
    let Some(name) = read_user_utf16_z(name_ptr, MAX_WXE_STRING) else {
        return 0;
    };
    let Some(pd) = current_process_pd() else {
        return 0;
    };
    // Only the Windows environment store folds ASCII case. The PEB and
    // CRT vectors retain the spelling supplied at process creation.
    let Some(value) = environment_value(pd, &name.to_ascii_uppercase()) else {
        // GLib distinguishes an unset variable from an empty string via
        // GetLastError, even when both cases return zero.
        write_user_u32(super::last_error_address(), 203); // ERROR_ENVVAR_NOT_FOUND
        return 0;
    };
    let needed = value.encode_utf16().count();
    if needed == 0 {
        write_user_u32(super::last_error_address(), 0);
    }
    if buf_ptr == 0 || (size_chars as usize) <= needed {
        // Caller is probing for the required size (including NUL).
        return (needed + 1) as u64;
    }
    let written = write_user_wide(buf_ptr, &value, size_chars as usize);
    written as u64
}

/// SetEnvironmentVariableW. value_ptr == 0 removes the variable.
pub(super) fn wxe_set_env_var_w(name_ptr: u64, value_ptr: u64) -> u64 {
    let Some(name) = read_user_utf16_z(name_ptr, MAX_WXE_STRING) else {
        return 0;
    };
    let Some(pd) = current_process_pd() else {
        return 0;
    };
    let name = name.to_ascii_uppercase();
    if matches!(name.as_str(), "TMP" | "TEMP") && machine_temp() {
        let value = if value_ptr == 0 {
            None
        } else {
            let Some(text) = read_user_utf16_z(value_ptr, MAX_WXE_STRING) else { return 0 };
            Some(text)
        };
        let mut table = WXE_PROCESSES.lock();
        let Some(process) = table.iter_mut().find(|p| p.pd == pd) else { return 0 };
        let scope = &mut process.execution_temp;
        if name == "TMP" {
            scope.tmp = value;
        } else {
            scope.temp = value;
        }
    } else if value_ptr == 0 {
        crate::task::env::unset(pd, &name);
    } else {
        let Some(value) = read_user_utf16_z(value_ptr, super::MAX_VARIABLE) else {
            write_user_u32(super::last_error_address(), 87);
            return 0;
        };
        crate::task::env::set(pd, &name, &value);
    }
    1
}

/// GetModuleFileNameA/W. MinGW libraries locate their data relative to
/// their own DLL. A null handle designates the executable.
pub(super) fn module_filename(module: u64, buf: u64, size: usize, wide: bool) -> u64 {
    current_process_pd().map_or(0, |pd| module_filename_of(pd, module, buf, size, wide))
}

/// Path of a module of the process with address space `pd`, 0 its program.
pub(super) fn module_filename_of(pd: u64, module: u64, buf: u64, size: usize, wide: bool) -> u64 {
    if buf == 0 || size == 0 {
        return 0;
    }
    let path = {
        let table = WXE_PROCESSES.lock();
        let Some(proc) = table.iter().find(|p| p.pd == pd) else {
            return 0;
        };
        if module == 0 || module == proc.main_image_base {
            proc.image_path.clone()
        } else if let Some(dll) = proc.modules.iter().find(|m| m.base == module) {
            dll.path.clone()
        } else {
            return 0;
        }
    };
    let units: Vec<u16> = path.encode_utf16().collect();
    let (mut bytes, width) = if wide {
        (
            units
                .iter()
                .flat_map(|u| u.to_le_bytes())
                .collect::<Vec<_>>(),
            2,
        )
    } else {
        let Some((bytes, _)) = super::codepage::encode(0, &units, false, b'?') else {
            return 0;
        };
        (bytes, 1)
    };
    let len = bytes.len() / width;
    bytes.truncate((size - 1) * width);
    bytes.resize(bytes.len() + width, 0);
    if !crate::syscall::handlers::helpers::copy_to_user_bytes(buf, &bytes, bytes.len()) {
        return 0;
    }
    if len >= size {
        super::write_user_u32(super::last_error_address(), 122); // ERROR_INSUFFICIENT_BUFFER
    }
    len.min(size) as u64
}

/// CommandLineToArgvW returns one LocalFree-able allocation containing
/// both the pointer array and the writable UTF-16 strings.
pub(super) fn command_line_argv(ptr: u64, argc: u64) -> u64 {
    let Some(command) = super::read_command_line(ptr, true) else {
        return 0;
    };
    let mut args = crate::task::loader::split_windows_command_line(&command);
    if command.is_empty() {
        let Some(pd) = current_process_pd() else {
            return 0;
        };
        let table = WXE_PROCESSES.lock();
        let Some(proc) = table.iter().find(|p| p.pd == pd) else {
            return 0;
        };
        args.push(proc.image_path.clone());
    } else if command.starts_with([' ', '\t']) {
        args.insert(0, String::new());
    }
    let width = if is_pe32() { 4 } else { 8 };
    let mut bytes = alloc::vec![0u8; (args.len() + 1) * width];
    for (i, arg) in args.iter().enumerate() {
        let offset = bytes.len() as u64;
        bytes[width * i..width * (i+1)].copy_from_slice(&offset.to_le_bytes()[..width]);
        for unit in arg.encode_utf16().chain(core::iter::once(0)) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
    }
    let base = wxe_heap_alloc(bytes.len() as u64);
    if base == 0 {
        return 0;
    }
    for offset in bytes.chunks_exact_mut(width).take(args.len()) {
        let mut relative = [0u8; 8];
        relative[..width].copy_from_slice(offset);
        let addr = base + u64::from_le_bytes(relative);
        offset.copy_from_slice(&addr.to_le_bytes()[..width]);
    }
    if !crate::syscall::handlers::helpers::copy_to_user_bytes(base, &bytes, bytes.len())
        || !write_user_u32(argc, args.len() as u32)
    {
        wxe_heap_free(base);
        return 0;
    }
    base
}

/// Copies the current variables as a double-terminated block and returns
/// the bytes it needs, which may exceed the capacity in the low half of
/// `request`. The top bit asks for UTF-8 instead of UTF-16. Variables from
/// the startup block keep the spelling used there.
pub(super) fn environment_block(dst: u64, request: u64) -> u64 {
    let Some(pd) = current_process_pd() else {
        return 0;
    };
    let raw = super::variables_of(pd);
    let names = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd).map_or(0, |p| p.environment_w);
    let spelled = super::child_environment(names).unwrap_or_default();
    let mut out = Vec::new();
    let ansi = request & 0x8000_0000 != 0;
    let mut put = |text: &str| {
        if ansi {
            out.extend_from_slice(text.as_bytes());
            out.push(0);
        } else {
            out.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
    };
    let entries = core::str::from_utf8(&raw).unwrap_or("");
    for entry in entries.split_terminator('\0') {
        let name = entry.find('=').unwrap_or(entry.len());
        match spelled.iter().filter_map(|s| s.get(..name).filter(|_| s[name..].starts_with('=')))
            .find(|s| s.eq_ignore_ascii_case(&entry[..name]))
        {
            Some(original) => put(&alloc::format!("{original}{}", &entry[name..])),
            None => put(entry),
        }
    }
    if entries.is_empty() {
        put("");
    }
    put("");
    if (request & 0x7fff_ffff) as usize >= out.len()
        && !crate::syscall::handlers::helpers::copy_to_user_bytes(dst, &out, out.len())
    {
        return 0;
    }
    out.len() as u64
}

/// USERENV builds a fresh environment rather than inheriting the process.
/// Scan UTF-16 directly to preserve unknown references and unpaired units.
/// Both input and expanded output are bounded, including the terminator.
pub(super) fn expand_profile(src: u64, dst: u64, cap: u32, profile: bool) -> Result<u64, u32> {
    const LIMIT: usize = 32768;
    if src == 0 || dst == 0 {
        return Err(87);
    }
    let bytes = super::files::terminated(src, LIMIT * 2, true).ok_or(87u32)?;
    let units: Vec<u16> = bytes[..bytes.len() - 2].chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    let env = crate::task::loader::windows_profile_environment(is_pe32(), profile.then(crate::task::loader::windows_own_profile).as_deref());
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < units.len() {
        let start = pos;
        pos += 1;
        let mut replacement = None;
        if units[start] == b'%' as u16 {
            if let Some(len) = units[pos..].iter().position(|&c| c == b'%' as u16) {
                let key = &units[pos..pos + len];
                replacement = env.iter().filter_map(|s| s.split_once('=')).find_map(|(name, value)| {
                    (key.len() == name.len() && key.iter().zip(name.bytes()).all(|(&c, b)| {
                        c < 128 && (c as u8).eq_ignore_ascii_case(&b)
                    })).then_some(value)
                });
                pos += len + 1;
            }
        }
        if let Some(value) = replacement {
            out.extend(value.encode_utf16());
        } else {
            out.extend_from_slice(&units[start..pos]);
        }
        if out.len() >= LIMIT {
            return Err(206);
        }
    }
    if cap as usize <= out.len() {
        return Err(122);
    }
    out.push(0);
    let result: Vec<u8> = out.into_iter().flat_map(u16::to_le_bytes).collect();
    if !crate::syscall::handlers::helpers::copy_to_user_bytes(dst, &result, result.len()) {
        return Err(998);
    }
    Ok(1)
}

/// ExpandEnvironmentStringsW: expand `%VAR%` references using the process env.
pub(super) fn wxe_expand_env_w(src_ptr: u64, dst_ptr: u64, size_chars: u64) -> u64 {
    let Some(src) = read_user_utf16_z(src_ptr, MAX_WXE_STRING) else {
        return 0;
    };
    let pd = current_process_pd().unwrap_or(0);
    let mut out = String::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                if name.is_empty() {
                    out.push('%');
                } else if let Some(val) = environment_value(pd, &name.to_ascii_uppercase()) {
                    out.push_str(&val);
                } else {
                    out.push('%');
                    out.push_str(&name);
                    out.push('%');
                }
                i += end + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    let needed = out.encode_utf16().count() + 1;
    if dst_ptr == 0 || (size_chars as usize) < needed {
        return needed as u64;
    }
    let _ = write_user_wide(dst_ptr, &out, size_chars as usize);
    needed as u64
}

pub(super) fn path_name(path: u64, size: u32, buf: u64, part: u64, existing: bool) -> Option<u64> {
    let path = read_user_utf16_z(path, MAX_WXE_STRING)?;
    if let Some(resolved) = share_path(&path) {
        // No network provider answers for a share.
        let local = resolved.starts_with(r"\\?\") || resolved.starts_with(r"\\.\");
        if existing && (!local || crate::fs::vfs::stat(&dos_path_to_native(&path)?).is_err()) {
            return None;
        }
        return write_path_name(&resolved, size, buf, part);
    }
    let native = if existing { dos_path_to_native(&path)? } else { super::dos_path_as_written(&path)? };
    if existing {
        crate::fs::vfs::stat(&native).ok()?;
    }
    // Native pickers return guest-absolute paths. Mapping those onto C:
    // redirects subsequent CreateFileW calls to an unrelated directory.
    let (mut resolved, separator) = if path.starts_with('/') {
        (native, '/')
    } else {
        (native_to_dos_path(&native), '\\')
    };
    // A separator at the end says that the name is a directory.
    if path.ends_with(['/', '\\']) && !resolved.ends_with(separator) {
        resolved.push(separator);
    }
    write_path_name(&resolved, size, buf, part)
}

// \\server\share names no drive. The server and the share are its root, for
// a device it is \\.\ or \\?\.
fn share_path(path: &str) -> Option<String> {
    let separator = |c: char| c == '\\' || c == '/';
    let rest = path.strip_prefix(separator)?.strip_prefix(separator)?;
    let host = rest.split(separator).next()?;
    if path.starts_with("//") || host.is_empty() {
        return None; // a native name
    }
    let root = if matches!(host, "?" | ".") { 1 } else { 2 };
    let mut parts: Vec<&str> = Vec::new();
    parts.push(host);
    for part in rest.split(separator).skip(1) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > root {
                    parts.pop();
                }
            }
            name => parts.push(name),
        }
    }
    let mut resolved = String::from("\\");
    for part in &parts {
        resolved.push('\\');
        resolved.push_str(part);
    }
    if rest.ends_with(separator) {
        resolved.push('\\');
    }
    Some(resolved)
}

fn write_path_name(resolved: &str, size: u32, buf: u64, part: u64) -> Option<u64> {
    let len = resolved.encode_utf16().count();
    if size as usize <= len {
        return Some(len as u64 + 1);
    }
    if write_user_wide(buf, resolved, size as usize) != len {
        return None;
    }
    if part != 0 {
        let suffix = resolved.rsplit(['/', '\\']).next()?;
        let offset = len - suffix.encode_utf16().count();
        let start = if suffix.is_empty() { 0 } else { buf.checked_add(2 * offset as u64)? };
        if !super::write_user_u64(part, start) {
            return None;
        }
    }
    Some(len as u64)
}

/// GetCurrentDirectoryW: report the current directory as a DOS path.
pub(super) fn wxe_get_current_dir_w(size_chars: u64, buf_ptr: u64) -> u64 {
    let mut cwd_buf = [0u8; 512];
    let len = crate::task::scheduler::current_thread_cwd(&mut cwd_buf);
    let native = core::str::from_utf8(&cwd_buf[..len]).unwrap_or(WXE_DRIVE_C_ROOT);
    let dos = native_to_dos_path(native);
    let needed = dos.encode_utf16().count() + 1;
    if buf_ptr == 0 || (size_chars as usize) < needed {
        return needed as u64;
    }
    write_user_wide(buf_ptr, &dos, size_chars as usize) as u64
}

/// SetCurrentDirectoryW.
pub(super) fn wxe_set_current_dir_w(path_ptr: u64) -> u64 {
    let Some(path) = read_user_utf16_z(path_ptr, MAX_WXE_STRING) else {
        return 0;
    };
    let Some(native) = dos_path_to_native(&path) else {
        return 0;
    };
    if native.len() >= crate::task::thread::CWD_ROOM || crate::fs::vfs::stat(&native).is_err() {
        return 0;
    }
    let tid = crate::task::scheduler::current_tid();
    crate::task::scheduler::set_thread_cwd(tid, &native);
    1
}

/// memcpy / memmove backend. Returns `dst` (the C return value). `overlap`
/// selects the overlap-safe copy used by memmove.
pub(super) fn wxe_memcpy(dst: u64, src: u64, n: u64, overlap: bool) -> u64 {
    let len = n as usize;
    if len > 0
        && crate::syscall::handlers::helpers::is_user_range_accessible(dst, n)
        && crate::syscall::handlers::helpers::is_user_range_accessible(src, n)
    {
        unsafe {
            if overlap {
                core::ptr::copy(src as *const u8, dst as *mut u8, len);
            } else {
                core::ptr::copy_nonoverlapping(src as *const u8, dst as *mut u8, len);
            }
        }
    }
    dst
}

/// memset backend. Returns `dst`.
pub(super) fn wxe_memset(dst: u64, value: u64, n: u64) -> u64 {
    let len = n as usize;
    if len > 0 && crate::syscall::handlers::helpers::is_user_range_accessible(dst, n) {
        unsafe {
            core::ptr::write_bytes(dst as *mut u8, value as u8, len);
        }
    }
    dst
}

/// memcmp backend. Returns the C comparison result sign-extended into RAX.
pub(super) fn wxe_memcmp(a: u64, b: u64, n: u64) -> u64 {
    let len = n as usize;
    if len == 0
        || !crate::syscall::handlers::helpers::is_user_range_accessible(a, n)
        || !crate::syscall::handlers::helpers::is_user_range_accessible(b, n)
    {
        return 0;
    }
    let sa = unsafe { core::slice::from_raw_parts(a as *const u8, len) };
    let sb = unsafe { core::slice::from_raw_parts(b as *const u8, len) };
    for i in 0..len {
        if sa[i] != sb[i] {
            return (sa[i] as i32 - sb[i] as i32) as i64 as u64;
        }
    }
    0
}

/// The three streams have pseudo-handles. Regular files share the OS descriptor.
pub(super) fn wxe_osf_handle(fd: u64) -> u64 {
    match fd as u32 {
        0 => STD_INPUT_HANDLE,
        1 => STD_OUTPUT_HANDLE,
        2 => STD_ERROR_HANDLE,
        n if super::files::regular_file(n).is_some() => n as u64,
        _ => INVALID_HANDLE_VALUE,
    }
}

/// __stdio_common_vswprintf: minimal wide printf into a user buffer.
///
/// Follows the MSVC contract that matters for buffer safety: on a size query
/// (count == 0) it returns the would-be length; when the result fits it writes
/// `result + NUL` and returns the length; when it does NOT fit it truncates,
/// writes `count-1 + NUL`, and returns -1 so the caller grows its buffer and
/// retries (instead of indexing past the end and smashing the stack canary).
pub(super) fn wxe_vswprintf(
    regs: &SyscallRegs,
    _options: u64,
    buffer: u64,
    count: u64,
    format: u64,
) -> u64 {
    let valist = stack_arg(regs, 6).unwrap_or(0);
    let Some(fmt) = read_user_utf16_z(format, 8192) else {
        return u64::MAX;
    };
    let formatted = format_crt(&fmt, valist, true);
    let wide: Vec<u16> = formatted.encode_utf16().collect();
    let total = wide.len();
    let cap = count as usize;

    if buffer == 0 || cap == 0 {
        // Size query: report the required length (excluding the terminator).
        return total as u64;
    }

    let truncated = total >= cap;
    let n = if truncated { cap - 1 } else { total };
    let mut bytes = Vec::with_capacity(n * 2 + 2);
    for &u in &wide[..n] {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    bytes.extend_from_slice(&[0u8, 0u8]);
    crate::syscall::handlers::helpers::copy_to_user_bytes(buffer, &bytes, bytes.len());

    if truncated {
        (-1i64) as u64
    } else {
        total as u64
    }
}

/// __stdio_common_vfprintf(options, stream, format, locale, args).
pub(super) fn vfprintf(regs: &SyscallRegs, stream: u64, format: u64) -> Option<u64> {
    let fd = output_stream(stream)?;
    let fmt = read_user_cstr_owned(format, 65536)?;
    let text = format_crt(&fmt, stack_arg(regs, 5)?, false);
    let len = crate::syscall::handlers::write_fd_kernel(fd, text.as_bytes());
    (len as usize == text.len()).then_some(len as u64)
}

/// Tiny printf-style formatter for the CRT. Reads varargs as 8-byte
/// slots from `valist`. Handles the conversions cmd.exe actually emits.
fn format_crt(fmt: &str, valist: u64, wide: bool) -> String {
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut argi = 0usize;
    let mut next = |argi: &mut usize| -> u64 {
        let v = if valist != 0 {
            valist.checked_add((*argi as u64) * 8).and_then(read_user_u64).unwrap_or(0)
        } else {
            0
        };
        *argi += 1;
        v
    };
    // Bound guest-controlled field widths, precisions and total output.
    const MAX_FIELD: usize = 65536;
    while i < chars.len() && out.len() < MAX_FIELD {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if chars.get(i) == Some(&'%') {
            out.push('%');
            i += 1;
            continue;
        }
        // flags
        let (mut left, mut zero, mut plus, mut space, mut alt) = (false, false, false, false, false);
        loop {
            match chars.get(i) {
                Some('-') => left = true,
                Some('0') => zero = true,
                Some('+') => plus = true,
                Some(' ') => space = true,
                Some('#') => alt = true,
                _ => break,
            }
            i += 1;
        }
        // width
        let mut width = 0usize;
        let mut have_width = false;
        if chars.get(i) == Some(&'*') {
            let signed = next(&mut argi) as i32;
            left |= signed < 0;
            width = (signed.unsigned_abs() as usize).min(MAX_FIELD);
            have_width = true;
            i += 1;
        } else {
            while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
                width = (width * 10 + d as usize).min(MAX_FIELD);
                have_width = true;
                i += 1;
            }
        }
        // precision
        let mut prec: Option<usize> = None;
        if chars.get(i) == Some(&'.') {
            i += 1;
            let mut p = 0usize;
            if chars.get(i) == Some(&'*') {
                p = (next(&mut argi) as i32 as usize).min(MAX_FIELD);
                i += 1;
            } else {
                while let Some(d) = chars.get(i).and_then(|c| c.to_digit(10)) {
                    p = (p * 10 + d as usize).min(MAX_FIELD);
                    i += 1;
                }
            }
            prec = Some(p);
        }
        // length modifiers (Win64: 'l' is 32-bit, 'll'/'I64'/'z' are 64-bit)
        let mut len64 = false;
        let mut narrow = !wide;
        loop {
            match chars.get(i) {
                Some('l') => {
                    narrow = false;
                    if chars.get(i + 1) == Some(&'l') {
                        len64 = true;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                Some('h') => {
                    narrow = true;
                    i += 1;
                    if chars.get(i) == Some(&'h') {
                        i += 1;
                    }
                }
                Some('w') => {
                    narrow = false;
                    i += 1;
                },
                Some('I') => {
                    if chars.get(i + 1) == Some(&'6') && chars.get(i + 2) == Some(&'4') {
                        len64 = true;
                        i += 3;
                    } else if chars.get(i + 1) == Some(&'3') && chars.get(i + 2) == Some(&'2') {
                        i += 3;
                    } else {
                        len64 = true;
                        i += 1;
                    }
                }
                Some('z') | Some('t') | Some('j') => {
                    len64 = true;
                    i += 1;
                }
                Some('L') => i += 1,
                _ => break,
            }
        }
        let Some(&conv) = chars.get(i) else { break };
        i += 1;
        let mut field = String::new();
        let mut numeric = false;
        match conv {
            'd' | 'i' => {
                numeric = true;
                let raw = next(&mut argi);
                let v = if len64 {
                    raw as i64
                } else {
                    raw as u32 as i32 as i64
                };
                if v < 0 {
                    field.push('-');
                } else if plus {
                    field.push('+');
                } else if space {
                    field.push(' ');
                }
                field.push_str(&alloc::format!("{}", v.unsigned_abs()));
            }
            'u' => {
                numeric = true;
                let raw = next(&mut argi);
                let v = if len64 { raw } else { raw as u32 as u64 };
                field = alloc::format!("{}", v);
            }
            'o' => {
                numeric = true;
                let raw = next(&mut argi);
                let v = if len64 { raw } else { raw as u32 as u64 };
                field = alloc::format!("{:o}", v);
            }
            'x' => {
                numeric = true;
                let raw = next(&mut argi);
                let v = if len64 { raw } else { raw as u32 as u64 };
                field = alloc::format!("{:x}", v);
                if alt && v != 0 {
                    field = alloc::format!("0x{}", field);
                }
            }
            'X' => {
                numeric = true;
                let raw = next(&mut argi);
                let v = if len64 { raw } else { raw as u32 as u64 };
                field = alloc::format!("{:X}", v);
                if alt && v != 0 {
                    field = alloc::format!("0X{}", field);
                }
            }
            'p' => {
                let raw = next(&mut argi);
                field = alloc::format!("{:016X}", raw);
            }
            'c' => {
                let raw = next(&mut argi);
                if narrow {
                    field.push((raw as u8) as char);
                } else if let Some(ch) = char::from_u32((raw as u16) as u32) {
                    field.push(ch);
                }
            }
            's' => {
                let ptr = next(&mut argi);
                let s = if narrow {
                    read_user_cstr_owned(ptr, 65536).unwrap_or_default()
                } else {
                    read_user_utf16_z(ptr, 65536).unwrap_or_default()
                };
                field = match prec {
                    Some(p) => s.chars().take(p).collect(),
                    None => s,
                };
            }
            'S' => {
                let ptr = next(&mut argi);
                let s = if wide {
                    read_user_cstr_owned(ptr, 65536).unwrap_or_default()
                } else {
                    read_user_utf16_z(ptr, 65536).unwrap_or_default()
                };
                field = match prec {
                    Some(p) => s.chars().take(p).collect(),
                    None => s,
                };
            }
            other => {
                field.push('%');
                field.push(other);
            }
        }
        let field_len = field.chars().count();
        if have_width && field_len < width {
            let pad = width - field_len;
            if left {
                out.push_str(&field);
                for _ in 0..pad {
                    out.push(' ');
                }
            } else if zero && numeric && prec.is_none() {
                // Zero-pad after any sign character.
                let mut chs = field.chars();
                let sign = matches!(field.chars().next(), Some('+') | Some('-') | Some(' '));
                if sign {
                    if let Some(s) = chs.next() {
                        out.push(s);
                    }
                }
                for _ in 0..pad {
                    out.push('0');
                }
                out.push_str(chs.as_str());
            } else {
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str(&field);
            }
        } else {
            out.push_str(&field);
        }
    }
    out
}

/// Write a NUL-terminated UTF-16 string into a user buffer of `max_units` wide
/// characters. Returns the number of units written excluding the terminator.
pub(super) fn write_user_wide(ptr: u64, value: &str, max_units: usize) -> usize {
    if ptr == 0 || max_units == 0 {
        return 0;
    }
    let mut bytes = Vec::new();
    let mut units = 0usize;
    for u in value.encode_utf16() {
        if units + 1 >= max_units {
            break;
        }
        bytes.extend_from_slice(&u.to_le_bytes());
        units += 1;
    }
    bytes.extend_from_slice(&[0u8, 0u8]);
    if crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &bytes, bytes.len()) {
        units
    } else {
        0
    }
}

fn write_user_u16(ptr: u64, value: u16) -> bool {
    crate::syscall::handlers::helpers::copy_to_user_bytes(ptr, &value.to_le_bytes(), 2)
}

/// The one name that a path of anyOS has for Windows programs, see `places`.
pub(crate) fn native_to_dos_path(native: &str) -> String {
    let rest = super::places::shown(native).replace('/', "\\");
    alloc::format!("C:{}", if rest.is_empty() { "\\" } else { &rest })
}

// __iob_func() returns an array of the legacy x64 MSVCRT FILE structures.
fn output_stream(stream: u64) -> Option<u32> {
    match stream.checked_sub(WXE_PROCESS_BLOCK_BASE + 0x7080)? {
        48 => Some(1),
        96 => Some(2),
        _ => None,
    }
}

pub(super) fn fwrite(ptr: u64, size: u64, count: u64, stream: u64) -> u64 {
    let Some(fd) = output_stream(stream) else {
        return 0;
    };
    let Some(bytes) = size
        .checked_mul(count)
        .filter(|n| (1..=MAX_NT_IO_COPY as u64).contains(n))
    else {
        return 0;
    };
    let n = crate::syscall::handlers::sys_write(fd, ptr, bytes as u32);
    if is_syscall_error(n) {
        0
    } else {
        n as u64 / size
    }
}

pub(super) fn fputc(byte: u8, stream: u64) -> u64 {
    if let Some(fd) = output_stream(stream) {
        if crate::syscall::handlers::write_fd_kernel(fd, &[byte]) == 1 {
            return byte as u64;
        }
    }
    u32::MAX as u64
}

pub(super) fn is_pe32() -> bool {
    crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386
}
