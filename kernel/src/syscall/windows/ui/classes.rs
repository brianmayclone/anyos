//! Window classes of a program: registration, queries and what a window takes over from its class.

use super::*;

/// RegisterClass and RegisterClassEx place lpfnWndProc and lpszClassName at
/// the same offsets on Win64. Keep the names, not pointers into guest data.
pub(in crate::syscall::windows) struct Class {
    pub(super) name: String,
    pub(super) procedure: u64,
    pub(super) instance: u64,
    pub(super) global: bool,
}

pub(super) fn register(pd: u64, arg: u64, wide: bool) -> Option<u64> {
    let global = read_user_u32(arg.checked_add(4)?)? & 0x4000 != 0; // CS_GLOBALCLASS
    let procedure = read_user_u64(arg.checked_add(8)?)?;
    let instance = read_user_u64(arg.checked_add(24)?)?;
    let name = read_wxe_string(read_user_u64(arg.checked_add(64)?)?, wide)?;
    if name.is_empty() || name.len() > 255 || !helpers::is_user_range_accessible(procedure, 1) {
        return None;
    }
    let mut table = WXE_PROCESSES.lock();
    let classes = &mut table.iter_mut().find(|p| p.pd == pd)?.classes;
    // Each DLL owns its local class namespace. A global class has one
    // process-wide slot and can be shadowed by a module-local class.
    if classes.iter().any(|c| c.procedure != 0 && c.global == global
        && (global || c.instance == instance) && c.name.eq_ignore_ascii_case(&name)) {
        return None;
    }
    if let Some(index) = classes.iter().position(|c| c.procedure == 0) {
        classes[index] = Class { name, procedure, instance, global };
        return Some(0xc000 + index as u64);
    }
    if classes.len() >= 128 {
        return None;
    }
    classes.push(Class { name, procedure, instance, global });
    Some(0xc000 + classes.len() as u64 - 1)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum ClassUse { Create, Query, Unregister }

// Keep atoms stable when a different class is removed. Resolve the name
// before locking the process table, then check live owners while locked.
pub(super) fn class_info(pd: u64, key: u64, wide: bool, instance: u64, usage: ClassUse) -> Result<(u64, u64), u32> {
    let name = if key > 0xffff {
        Some(read_wxe_string(key, wide).ok_or(87u32)?)
    } else {
        None
    };
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
    let index = match name {
        Some(name) => {
            let named = |c: &Class| c.procedure != 0 && c.name.eq_ignore_ascii_case(&name);
            let local = |owner| process.classes.iter().position(|c| named(c) && !c.global && c.instance == owner);
            // CreateWindowEx can omit the executable instance. Keep an
            // explicitly NULL registration usable, then try the executable
            // before a global fallback. Without an instance to compare, a
            // DLL's local class matches last. An explicit instance never
            // borrows the class of another module.
            local(instance)
                .or_else(|| if instance == 0 && usage == ClassUse::Create {
                    local(process.main_image_base)
                } else {
                    None
                })
                .or_else(|| process.classes.iter().position(|c| named(c) && c.global))
                .or_else(|| if instance == 0 && usage == ClassUse::Create {
                    process.classes.iter().position(named)
                } else {
                    None
                })
                .ok_or(1411u32)?
        }
        None => key.checked_sub(0xc000).ok_or(1411u32)? as usize,
    };
    let class = process.classes.get_mut(index).ok_or(1411u32)?;
    if class.procedure == 0 {
        return Err(1411);
    }
    let atom = 0xc000 + index as u64;
    let procedure = class.procedure;
    if usage == ClassUse::Unregister {
        if class.instance != instance {
            return Err(1411); // ERROR_CLASS_DOES_NOT_EXIST for this module
        }
        if process.ui.windows.iter().any(|w| w.class_atom == atom && !w.close_sent && w.quit.is_none())
            || process.ui.children.iter().any(|c| c.atom == atom)
            || process.helper_windows.iter().flatten().any(|h| h.class_atom == atom)
        {
            return Err(1412); // ERROR_CLASS_HAS_WINDOWS
        }
        class.name.clear();
        class.procedure = 0;
        class.instance = 0;
    }
    Ok((atom, procedure))
}

// Read-only metadata belongs to the process. A registered child inherits
// the root's DPI context, but uses its own class and A/W procedure.
pub(super) fn window_metadata(pd: u64, hwnd: u64) -> Option<(u64, u64)> {
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    if hwnd >= HELPER_BASE {
        return process.helper_windows.get((hwnd - HELPER_BASE) as usize)?
            .map(|w| (w.dpi_context, w.class_atom));
    }
    let desktop = &process.ui;
    let child = desktop.children.iter().find(|c| c.hwnd as u64 == hwnd);
    let root = desktop.windows.iter().find(|w| {
        !w.close_sent && w.quit.is_none()
            && (u64::from(w.shm) == hwnd || child.is_some_and(|c| c.owner == w.owner && c.hwnd.wrapping_sub(w.control_base) < CONTROL_LIMIT))
    })?;
    Some((awareness_context(root.dpi_policy), child.map_or(root.class_atom, |c| c.atom)))
}
