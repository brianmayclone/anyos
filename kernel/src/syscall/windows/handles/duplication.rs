// SPDX-License-Identifier: MIT
//! DuplicateHandle, within a process and between two.
use super::*;

/// The process behind a handle that may duplicate handles, by its own state.
#[cfg(target_arch = "x86_64")]
fn duplicating(handle: u64) -> Result<(u32, Arc<Life>), u32> {
    if handle == NT_CURRENT_PROCESS {
        return current_identity().ok_or(6);
    }
    match lookup(handle) {
        Some(Object::Process { access, pid, status }) if access & PROCESS_DUP_HANDLE != 0 => Ok((pid, status)),
        Some(Object::Process { .. }) => Err(5),
        _ => Err(6),
    }
}

/// Reduce a copied handle to the requested rights. A copy never gains any.
fn restrict(object: &mut Object, desired: u32) -> Result<(), u32> {
    let (access, wanted) = match object {
        Object::Process { access, .. } => (access, process_access(desired & (PROCESS_ALL | 0xf000_0000)).ok_or(87u32)?),
        #[cfg(target_arch = "x86_64")]
        Object::Section(_, access) => (access, Kind::Section.copied(desired)),
        Object::Thread { access, .. } => (access, Kind::Thread.copied(desired)),
        Object::Mutex { access, .. } => (access, Kind::Mutex.copied(desired)),
        Object::Event { access, .. } => (access, Kind::Event.copied(desired)),
        Object::Semaphore { access, .. } => (access, Kind::Semaphore.copied(desired)),
        _ => return Err(50),
    };
    if wanted & !*access != 0 {
        return Err(5);
    }
    *access = wanted | (*access & DURING_CALL);
    Ok(())
}

/// Tag of the handles in the table of a process, see `base`.
#[cfg(target_arch = "x86_64")]
fn tag_of(process: &WxeProcessState) -> u64 {
    if process.pe32_imports.is_some() { BASE32 } else { BASE64 }
}

/// DuplicateHandle with another process as the source or target. Each of the
/// two can be a PE32 or a PE32+ process.
#[cfg(target_arch = "x86_64")]
fn duplicate_between(
    src: u64, handle: u64, dst: u64, out: u64, desired: u32, inherit: bool, flags: u32,
) -> Result<(), u32> {
    if flags & !3 != 0 {
        return Err(87);
    }
    let from = duplicating(src)?;
    // Without a target, DUPLICATE_CLOSE_SOURCE only closes the handle.
    let to = if dst == 0 && flags & 1 != 0 { None } else { Some(duplicating(dst)?) };
    let find = |table: &[WxeProcessState], status: &Arc<Life>| {
        table.iter().position(|p| Arc::ptr_eq(&p.handles.status, status))
    };
    let resources = |(pid, status): &(u32, Arc<Life>)| {
        let pd = {
            let table = WXE_PROCESSES.lock();
            find(&table, status).map(|i| table[i].pd)
        }.ok_or(5u32)?;
        let (files, caps) = crate::task::scheduler::windows_resources(*pid, pd).ok_or(5u32)?;
        Ok::<_, u32>((pd, files, caps))
    };
    let descriptor = u32::try_from(handle).ok()
        .filter(|&n| (3..crate::fs::fd_table::MAX_WINDOWS_FDS as u32).contains(&n));
    if let Some(fd) = descriptor {
        // Files and pipes travel from the caller to the target.
        let to = to.as_ref().filter(|_| src == NT_CURRENT_PROCESS).ok_or(50u32)?;
        if let Some(granted) = pipe_handles::grants(fd, desired) {
            let send = || {
                if !granted && flags & 2 == 0 {
                    return Err(5);
                }
                let (pd, files, caps) = resources(to)?;
                if caps & crate::task::capabilities::CAP_PIPE == 0 {
                    return Err(5);
                }
                pipe_handles::send(fd, inherit, pd, &to.1, &files)
            };
            let result = send();
            // The source closes even if the copy fails, as documented.
            if flags & 1 != 0 {
                sharing::close(fd);
            }
            let copy = result?;
            return if out == 0 || write_user_u64(out, u64::from(copy)) { Ok(()) } else { Err(998) };
        }
        if inherit {
            return Err(50);
        }
        let (pd, files, caps) = resources(to)?;
        if caps & crate::task::capabilities::CAP_FILESYSTEM == 0 {
            return Err(5);
        }
        let desired = (flags & 2 == 0).then_some(desired);
        let copy = sharing::send_file(fd, flags & 1 != 0, desired, pd, &to.1, &files)?;
        return if out == 0 || write_user_u64(out, u64::from(copy)) { Ok(()) } else { Err(998) };
    }
    let mut object = match handle {
        NT_CURRENT_PROCESS => Some(Object::Process { access: PROCESS_ALL, pid: from.0, status: from.1.clone() }),
        NT_CURRENT_THREAD => return Err(50),
        _ => None,
    };
    let index = slot_index(handle);
    if object.is_none() && index.is_none() {
        return Err(6);
    }
    let caps = match &to {
        Some(to) => resources(to)?.2,
        None => 0,
    };
    // Never copy to user space or drop a last reference under WXE_PROCESSES.
    let mut transfer = || -> Result<(u64, Option<Slot>), u32> {
        let mut table = WXE_PROCESSES.lock();
        let source = find(&table, &from.1).ok_or(5u32)?;
        if let Some(index) = index {
            let slot = table[source].handles.slots.get(index).and_then(Option::as_ref).ok_or(6u32)?;
            if let Object::Pipe(end) = &slot.object {
                // A completion port belongs to the runtime of its process.
                if to.is_some() && table[source].handles.pipe_ports.iter()
                    .any(|(pipe, _)| pipe.as_ptr() == Arc::as_ptr(end))
                {
                    return Err(50);
                }
            }
            object = Some(slot.object.clone());
        }
        let mut copy = object.take().ok_or(6u32)?;
        let mut id = 0;
        let mut result = Ok(());
        if let Some(to) = &to {
            use crate::task::capabilities::{CAP_PIPE, CAP_SHM};
            let target = find(&table, &to.1).ok_or(5u32)?;
            result = match &copy {
                Object::Pipe(_) | Object::Mailslot(_) if caps & CAP_PIPE == 0 => Err(5),
                Object::Section(..) if caps & CAP_SHM == 0 => Err(5),
                // Process-local objects still honor DUPLICATE_CLOSE_SOURCE below.
                Object::VenusMemory { .. } | Object::NamedDirectory { .. } => Err(50),
                _ => Ok(()),
            };
            if result.is_ok() && flags & 2 == 0 { result = restrict(&mut copy, desired); }
            if result.is_ok() {
                match insert(&mut table[target].handles.slots, Slot { object: copy, inherit: Some(inherit) }, MAX_SLOTS) {
                    Some(i) => id = slot_handle(tag_of(&table[target]), i),
                    None => result = Err(4),
                }
            }
        }
        // The source closes even if the copy fails, as documented.
        let removed = index.filter(|_| flags & 1 != 0)
            .and_then(|i| table[source].handles.slots[i].take());
        drop(table);
        if let Err(error) = result {
            drop(removed);
            return Err(error);
        }
        Ok((id, removed))
    };
    let (id, _removed) = transfer()?;
    if to.is_none() || out == 0 || write_user_u64(out, id) { Ok(()) } else { Err(998) }
}

pub(in crate::syscall::windows) fn duplicate(regs: &SyscallRegs, src: u64, obj: u64, dst: u64, out: u64) -> u64 {
    // The PE32 gate zero-extends its 32-bit pseudo-handles.
    let pseudo = |h: u64| match h {
        0xffff_ffff | 0xffff_fffe if base() == BASE32 => h as i32 as i64 as u64,
        _ => h,
    };
    // OpenProcess on the caller itself is as good as its pseudo handle.
    let own = |h: u64| match lookup(h) {
        Some(Object::Process { access, status, .. }) if h != NT_CURRENT_PROCESS && access & PROCESS_DUP_HANDLE != 0
            && current_identity().is_some_and(|(_, me)| Arc::ptr_eq(&me, &status)) => NT_CURRENT_PROCESS,
        _ => h,
    };
    let (src, obj, dst) = (own(pseudo(src)), pseudo(obj), own(pseudo(dst)));
    let Some(flags) = stack_arg(regs, 7).map(|v| v as u32) else {
        return 0;
    };
    if src != NT_CURRENT_PROCESS || dst != NT_CURRENT_PROCESS {
        #[cfg(target_arch = "x86_64")]
        {
            let (Some(desired), Some(inherit)) = (stack_arg(regs, 5), stack_arg(regs, 6)) else { return fail(87) };
            return match duplicate_between(src, obj, dst, out, desired as u32, inherit as u32 != 0, flags) {
                Ok(()) => 1,
                Err(error) => fail(error),
            };
        }
        #[cfg(not(target_arch = "x86_64"))]
        return fail(duplicating(src).and_then(|_| duplicating(dst)).err().unwrap_or(50));
    }
    if let Some(fd) = map_fd_handle(obj).filter(|fd| sharing::duplicable(*fd)) {
        // Files and anonymous pipes keep their rights. DUPLICATE_CLOSE_SOURCE
        // closes the source even if the copy fails.
        let Some(inherit) = stack_arg(regs, 6).map(|v| v as u32 != 0) else { return fail(87) };
        let result = if flags & !3 != 0 { Err(87) }
            else if flags & 2 != 0 { sharing::duplicate_file(fd, inherit, None) }
            else {
                stack_arg(regs, 5).ok_or(87u32)
                    .and_then(|desired| sharing::duplicate_file(fd, inherit, Some(desired as u32)))
            };
        if let Ok(copy) = result {
            crt::console_copied(obj, copy);
        }
        if flags & 1 != 0 && fd > 2 {
            sharing::close(fd);
        }
        let copy = match result {
            Ok(copy) => copy,
            Err(error) => return fail(error),
        };
        if !write_user_u64(out, copy as u64) {
            sharing::close(copy);
            return fail(998);
        }
        return 1;
    }
    let mut copy = match obj {
        NT_CURRENT_THREAD => Object::Thread {
            tid: crate::task::scheduler::current_tid(),
            access: Kind::Thread.all(),
            #[cfg(target_arch = "x86_64")]
            worker: threads::current(),
        },
        NT_CURRENT_PROCESS => {
            let Some((pid, status)) = current_identity() else { return fail(6) };
            let access = PROCESS_ALL;
            Object::Process { access, pid, status }
        }
        _ => match lookup(obj) {
            Some(object) => object,
            None => return fail(6),
        },
    };
    if flags & 1 != 0 {
        close(obj);
    }
    let mut inheritance = None;
    if let Object::Process { access, .. } = &mut copy {
        let Some(inherit) = stack_arg(regs, 6).map(|v| v as u32) else { return fail(87) };
        if flags & !3 != 0 {
            return fail(50);
        }
        inheritance = Some(inherit != 0);
        if flags & 2 == 0 {
            let Some(desired) = stack_arg(regs, 5).and_then(|n| process_access(n as u32)) else {
                return fail(5);
            };
            if desired & !*access != 0 {
                return fail(5);
            }
            *access = desired | (*access & DURING_CALL);
        }
    }
    #[cfg(target_arch = "x86_64")]
    if matches!(copy, Object::VenusMemory { .. } | Object::NamedDirectory { .. })
        && (flags & !1 != 2 || stack_arg(regs, 6).map(|v| v as u32) != Some(0))
    {
        return fail(50);
    }
    // Mailslot handles keep the access granted when opened.
    if matches!(copy, Object::Mailslot(_)) && flags & !1 != 2 { return fail(50); }
    let restricted = match &mut copy {
        #[cfg(target_arch = "x86_64")]
        Object::Section(_, access) => Some((access, Kind::Section)),
        Object::Thread { access, .. } => Some((access, Kind::Thread)),
        Object::Mutex { access, .. } => Some((access, Kind::Mutex)),
        Object::Event { access, .. } => Some((access, Kind::Event)),
        Object::Semaphore { access, .. } => Some((access, Kind::Semaphore)),
        _ => None,
    };
    if let Some((access, kind)) = restricted {
        if flags & !3 != 0 {
            return fail(87);
        }
        let Some(inherit) = stack_arg(regs, 6) else { return fail(87) };
        // Children retain the object and the reduced access mask.
        inheritance = Some(inherit as u32 != 0);
        if flags & 2 == 0 { // DUPLICATE_SAME_ACCESS
            let Some(desired) = stack_arg(regs, 5).map(|n| kind.copied(n as u32)) else {
                return fail(87);
            };
            if desired & !*access != 0 {
                return fail(5); // Never upgrade the source handle.
            }
            *access = desired;
        }
    }
    if inheritance.is_none() {
        inheritance = Some(stack_arg(regs, 6).is_some_and(|v| v as u32 != 0));
    }
    let handle = open_slot(copy, inheritance);
    if handle == 0 || !write_user_u64(out, handle) {
        close(handle);
        return 0;
    }
    1
}

/// Importing a Win32 binary semaphore takes an independent reference with
/// permission to wait and signal. Reject unrelated and reduced-rights handles.
pub(in crate::syscall::windows) fn duplicate_binary_semaphore(handle: u64) -> u64 {
    let Some(Object::Semaphore { count, max: 1, access }) = lookup(handle) else {
        return 0;
    };
    let required = SYNCHRONIZE | SEMAPHORE_MODIFY_STATE;
    if access & required != required {
        return 0;
    }
    open(Object::Semaphore { count, max: 1, access: required })
}
