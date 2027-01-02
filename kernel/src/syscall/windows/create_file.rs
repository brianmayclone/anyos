// SPDX-License-Identifier: MIT
//! CreateFile for Windows programs.
use super::*;

/// A new handle goes to child processes only if the program asked for that.
pub(super) fn wxe_create_file(regs: &SyscallRegs, name_ptr: u64, desired_access: u64, wide: bool) -> u64 {
    // 32-bit programs pass no attributes here, see open_file in runtime.c.
    let inherit = match security::attributes(regs.r9) {
        Ok((_, inherit)) => inherit,
        Err(error) => {
            write_user_u32(last_error_address(), error);
            return INVALID_HANDLE_VALUE;
        }
    };
    let handle = open_for_program(regs, name_ptr, desired_access, wide);
    if handle != INVALID_HANDLE_VALUE {
        #[cfg(target_arch = "x86_64")]
        if handles::inheritance_flags(handle, 2, !inherit as u64).is_some() {
            return handle;
        }
        if let Some(fd) = map_fd_handle(handle).filter(|&fd| fd > 2) {
            crate::task::scheduler::current_fd_set_cloexec(fd, !inherit);
        }
    }
    handle
}

fn open_for_program(regs: &SyscallRegs, name_ptr: u64, desired_access: u64, wide: bool) -> u64 {
    let Some(name) = read_wxe_string(name_ptr, wide) else {
        return INVALID_HANDLE_VALUE;
    };
    // Win64 arguments occupy eight-byte slots, but dwCreationDisposition
    // is a DWORD. The compiler may leave the upper half of the slot stale.
    let Some(creation) = stack_arg(regs, 5).map(|n| n as u32 as u64) else {
        return INVALID_HANDLE_VALUE;
    };
    if !(CREATE_NEW..=TRUNCATE_EXISTING).contains(&creation) {
        return INVALID_HANDLE_VALUE;
    }
    let overlapped = stack_arg(regs, 6).unwrap_or(0) & 0x4000_0000 != 0;
    // FILE_FLAG_DELETE_ON_CLOSE asks for DELETE access by itself.
    let temporary = stack_arg(regs, 6).unwrap_or(0) & 0x0400_0000 != 0;
    let desired_access = if temporary { desired_access | DELETE_ACCESS } else { desired_access };
    if mailslot::local(&name) {
        let flags = stack_arg(regs, 6).unwrap_or(0) as u32;
        return mailslot::client(&name, desired_access as u32, creation, flags).unwrap_or_else(|error| {
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        });
    }
    if named_pipe::local(&name) {
        let opened = pipe_files::open(&name, creation).unwrap_or_else(|| {
            named_pipe::client(&name, desired_access as u32, creation, stack_arg(regs, 6).unwrap_or(0) as u32)
        });
        return opened.unwrap_or_else(|error| {
            named_pipe::refused(&name, error);
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        });
    }
    // The attributes that belong to a new file from the start.
    let marks = stack_arg(regs, 6).unwrap_or(0) as u32 & 0x27;
    // Nobody could remove a new read-only file that is to go with its handle.
    let stuck = temporary && marks & 1 != 0 && creation != OPEN_EXISTING && creation != TRUNCATE_EXISTING
        && files::file_attributes(name_ptr, wide).is_err();
    if stuck || creation == CREATE_ALWAYS && files::would_unhide(name_ptr, marks, wide) {
        trace::answered("open", &name, 5);
        write_user_u32(last_error_address(), 5); // ERROR_ACCESS_DENIED
        return INVALID_HANDLE_VALUE;
    }
    // FILE_FLAG_OPEN_REPARSE_POINT addresses a link instead of its target.
    let link = if creation == OPEN_EXISTING && stack_arg(regs, 6).unwrap_or(0) & 0x0020_0000 != 0 {
        files::open_reparse_point(&name, desired_access, regs.r8 as u32)
    } else {
        None
    };
    let opened = match link {
        Some(link) => link.map(|handle| (handle, FILE_OPENED)),
        None => open_wxe_file_handle(&name, desired_access, creation, regs.r8 as u32, overlapped),
    };
    // A folder opens only with FILE_FLAG_BACKUP_SEMANTICS.
    let opened = opened.and_then(|(handle, info)| {
        if stack_arg(regs, 6).unwrap_or(0) & 0x0200_0000 == 0 && files::is_folder(handle) {
            nt_close(handle);
            return Err(STATUS_ACCESS_DENIED);
        }
        Ok((handle, info))
    });
    match opened {
        Ok((handle, info)) => {
            // Only for a new file. This handle keeps the access it was opened with.
            if info == FILE_CREATED && marks & 7 != 0 {
                if let Err(error) = files::set_attributes(name_ptr, marks, wide) {
                    trace::answered("attributes of the new", &name, error);
                }
            }
            if temporary && !sharing::delete_on_close(handle) {
                trace::answered("open", &name, 5);
                write_user_u32(last_error_address(), 5); // ERROR_ACCESS_DENIED
                return INVALID_HANDLE_VALUE;
            }
            if matches!(creation, CREATE_ALWAYS | OPEN_ALWAYS) {
                write_user_u32(last_error_address(), if info == FILE_CREATED { 0 } else { 183 });
            }
            trace::answered("open", &name, 0);
            handle
        }
        Err(status) => {
            let error = match status {
                STATUS_OBJECT_NAME_INVALID => 123,
                STATUS_OBJECT_NAME_NOT_FOUND => 2,
                STATUS_OBJECT_PATH_NOT_FOUND => 3,
                STATUS_OBJECT_NAME_COLLISION => 80,
                sharing::VIOLATION => 32,
                STATUS_USER_MAPPED_FILE => 1224,
                STATUS_INVALID_PARAMETER => 87,
                STATUS_NO_MEMORY => 8,
                _ => 5,
            };
            trace::answered("open", &name, error);
            write_user_u32(last_error_address(), error);
            INVALID_HANDLE_VALUE
        }
    }
}
