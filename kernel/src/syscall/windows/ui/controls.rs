//! Native controls inside a window: creation, text, streams and position.

use super::*;

// Only registered children have a guest procedure. Their geometry and
// visibility are owned by the same native host as the built-in controls.
#[derive(Clone, Copy)]
pub(super) struct ChildClass {
    pub(super) hwnd: u32,
    pub(super) clipboard_seen: Option<u32>,
    pub(super) bounds: [i32; 4],
    pub(super) visible: bool,
    pub(super) staged_paint: bool,
    /// Frames carry premultiplied opacity (CHILD_LAYER 4).
    pub(super) pixel_alpha: bool,
    pub(super) owner: u32,
    pub(super) atom: u64,
    pub(super) procedure: u64,
    pub(super) creation: [u64; 10],
}

pub(super) fn control(pd: u64, s: WindowState, surface: &Surface, regs: &SyscallRegs, wide: bool) -> Option<u64> {
    let parent = u32::try_from(stack_arg(regs, 9)?).ok()?;
    let name = if regs.rdx <= 0xffff {
        String::new()
    } else {
        read_wxe_string(regs.rdx, wide)?.to_ascii_lowercase()
    };
    let class = match name.as_str() {
        "tooltips_class32" => TOOLTIP,
        _ if parent == 0 || regs.r9 & 0x40000000 == 0 => return None,
        "edit" => EDIT,
        // The library of a program that registers these classes itself wins
        // over the simple control of the desktop.
        "richedit20a" | "richedit20w" | "richedit50w"
            if class_info(pd, regs.rdx, wide, stack_arg(regs, 11)?, ClassUse::Create).is_err() => RICHEDIT,
        "combobox" => COMBO,
        // Animations of setup programs stay an empty area. Refusing the control
        // would fail the whole dialog.
        "static" | "sysanimate32" => STATIC,
        "button" => BUTTON,
        "msctls_progress32" => PROGRESS,
        "syslink" => SYSLINK,
        "systabcontrol32" => TAB_CONTROL,
        _ if parent == s.shm || (parent.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && desktop(pd, |d| d.children.iter().any(|c| {
                c.owner == s.owner && c.hwnd == parent
            })) == Some(true)) => CUSTOM_CHILD,
        // Frameworks also put the pages of a tab control inside of it, and
        // programs use an empty STATIC as the box around other windows.
        _ if parent.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && matches!(request(surface, parent, CONTROL_KIND, &[], ""), Some(TAB_CONTROL | STATIC)) => CUSTOM_CHILD,
        _ => return None,
    };
    if class == TOOLTIP {
        // Win32 tooltips are owned popups. The UI host attaches their text
        // to native controls instead of showing an empty top-level window.
        let owner = if parent == 0 { s.shm } else { parent };
        return Some(request(surface, owner, CREATE_CONTROL, &[TOOLTIP | CHILD_HIDDEN], "")? as u64);
    }
    let text = if regs.r8 == 0 {
        String::new()
    } else {
        read_control_text(regs.r8, wide)?
    };
    let animation = name == "sysanimate32";
    let text = if animation { String::new() } else { text };
    // The low style bits of an animation have another meaning.
    let style = regs.r9 as u32 & if animation { 0xffe0 } else { 0xffff };
    let mut flags = class | (style << 16);
    if regs.r9 & 0x0001_0000 != 0 {
        flags |= CHILD_TABSTOP;
    }
    if regs.r9 & 0x0002_0000 != 0 {
        flags |= CHILD_GROUP;
    }
    if regs.r9 & 0x0800_0000 != 0 {
        flags |= CHILD_DISABLED;
    }
    if regs.r9 & 0x1000_0000 == 0 {
        flags |= CHILD_HIDDEN;
    }
    let args = [
        flags,
        stack_arg(regs, 10)? as u32,
        stack_arg(regs, 5)? as u32,
        stack_arg(regs, 6)? as u32,
        stack_arg(regs, 7)? as u32,
        stack_arg(regs, 8)? as u32,
    ];
    if class != CUSTOM_CHILD {
        return Some(request(surface, parent, CREATE_CONTROL, &args, &text)? as u64);
    }
    let (atom, procedure) = class_info(pd, regs.rdx, wide, stack_arg(regs, 11)?, ClassUse::Create).ok()?;
    let creation = creation_data(regs, args[4], args[5])?;
    let hwnd = request(surface, parent, CREATE_CONTROL, &args, &text)?;
    if hwnd.wrapping_sub(s.control_base) >= CONTROL_LIMIT {
        return None;
    }
    // A native command may sleep. Recheck the class under the table lock
    // before pinning it, and never accept a duplicate or foreign HWND.
    let installed = {
        let mut table = WXE_PROCESSES.lock();
        let process = table.iter_mut().find(|p| p.pd == pd)?;
        if process.classes.get((atom - 0xc000) as usize).is_some_and(|c| c.procedure == procedure)
            && !process.ui.children.iter().any(|c| c.hwnd == hwnd)
        {
            let bounds = [0, 0, args[4] as i32, args[5] as i32];
            let visible = flags & CHILD_HIDDEN == 0;
            process.ui.children.push(ChildClass {
                hwnd, owner: s.owner, atom, procedure, creation, bounds, visible, staged_paint: false, clipboard_seen: None, pixel_alpha: false,
            });
            if visible {
                let _ = process.ui.damage.update(hwnd, bounds, None, false);
            }
            true
        } else {
            false
        }
    };
    if !installed {
        request(surface, hwnd, DESTROY, &[], "");
        return None;
    }
    Some(hwnd as u64)
}

pub(super) fn read_control_text(ptr: u64, wide: bool) -> Option<String> {
    if wide {
        read_user_utf16_z(ptr, TEXT_CAP + 1)
    } else {
        read_user_cstr_owned(ptr, TEXT_CAP + 1)
    }
}

/// Notify the host when a replacement fails before it reaches the control.
/// Only EDIT and RichEdit accept EDIT_LOAD_FAILED. Labels, window titles
/// and other non-document strings do not affect the save shortcut.
pub(super) fn set_control_text(surface: &Surface, target: u32, ptr: u64, wide: bool) -> Option<u64> {
    let text = if ptr == 0 {
        Some(String::new())
    } else {
        read_control_text(ptr, wide)
    };
    if let Some(text) = text.filter(|t| t.len() <= TEXT_CAP) {
        let result = request(surface, target, SET_TEXT_W, &[], &text)?;
        if result != 0 && target < 0x4000_0000 {
            desktop(current_process_pd()?, |d| {
                if let Some((_, caption)) = d.captions.iter_mut().find(|(h, _)| *h == target as u64) {
                    *caption = text;
                }
            });
        }
        return Some(result as u64);
    }
    request(surface, target, EDIT_LOAD_FAILED, &[], "");
    None
}

pub(super) fn window_text(
    surface: &Surface,
    target: u32,
    wide: bool,
    dest: Option<(u64, u32)>,
) -> Option<u64> {
    if request(surface, target, GET_TEXT_W, &[], "")? == 0 {
        return None;
    }
    command_text(surface, wide, dest)
}

pub(super) fn command_text(surface: &Surface, wide: bool, dest: Option<(u64, u32)>) -> Option<u64> {
    let mut storage = alloc::vec![0; TEXT_CAP];
    let value = surface.command.read_text(&mut storage)?;
    let Some((dst, cap)) = dest else {
        return Some(if wide {
            value.encode_utf16().count()
        } else {
            codepage::ansi_encode(&value, super::ansi_only()).len()
        } as u64);
    };
    if cap as i32 <= 0 {
        return None;
    }
    let limit = cap as usize - 1;
    let mut out = Vec::new();
    if wide {
        for u in value.encode_utf16().take(limit) {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
    } else {
        out = codepage::ansi_encode(&value, super::ansi_only());
        out.truncate(limit);
        out.push(0);
    }
    let len = out.len() / (1 + wide as usize) - 1;
    helpers::copy_to_user_bytes(dst, &out, 2 * (TEXT_CAP + 1)).then_some(len as u64)
}

/// RichEdit simple text streams. The generated user-mode DLL invokes
/// EDITSTREAM.pfnCallback and owns the temporary transfer buffer. Only
/// validated bytes cross into the kernel. Return units and byte length
/// separately, since even UTF-16 uses a byte count in the callback.
pub(super) fn stream(surface: &Surface, nr: u32, regs: &SyscallRegs) -> Option<u64> {
    let target = u32::try_from(regs.r10).ok()?;
    let unicode = match regs.rdx {
        1 => false, // SF_TEXT
        17 => true, // SF_TEXT | SF_UNICODE
        _ => return None,
    };
    if request(surface, target, CONTROL_KIND, &[], "")? != RICHEDIT {
        return None;
    }
    let size = usize::try_from(regs.r9).ok()?;
    let ptr = regs.r8;
    if nr == STREAM_IN {
        let data = if size == 0 {
            Vec::new()
        } else {
            helpers::copy_user_bytes(ptr, size, TEXT_CAP * 2)?
        };
        let text = if !unicode {
            codepage::decode(0, &data, true)?
        } else {
            if size % 2 != 0 {
                return None;
            }
            let units: Vec<_> = data
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).ok()?
        };
        if text.contains('\0')
            || text.len() >= TEXT_CAP
            || request(surface, target, SET_TEXT_W, &[], &text)? == 0
        {
            return None;
        }
        Some(text.encode_utf16().count() as u64)
    } else {
        if request(surface, target, GET_TEXT_W, &[], "")? == 0 {
            return None;
        }
        let mut storage = alloc::vec![0; TEXT_CAP];
        let value = surface.command.read_text(&mut storage)?;
        let units: Vec<_> = value.encode_utf16().collect();
        let data: Vec<u8> = if unicode {
            units.iter().copied().flat_map(u16::to_le_bytes).collect()
        } else {
            codepage::encode(0, &units, true, b'?')?.0
        };
        if !data.is_empty() && !helpers::copy_to_user_bytes(ptr, &data, size.min(TEXT_CAP * 2)) {
            return None;
        }
        Some(((units.len() as u64) << 32) | data.len() as u64)
    }
}

/// Whether a registered child and all registered windows around it are shown.
/// A window that is not gets no WM_PAINT, its damage waits until it is.
pub(super) fn child_shown(children: &[ChildClass], child: &ChildClass, host: bool, lent: u64, destination: bool) -> bool {
    let mut at = child;
    for _ in 0..CONTROL_LIMIT {
        if !at.visible {
            return false;
        }
        // A loan replaces the original ancestors of the lent subtree only.
        if at.hwnd as u64 == lent {
            return destination;
        }
        let parent = at.creation[3] as u32;
        let Some(up) = children.iter().find(|c| c.hwnd == parent) else { return host };
        at = up;
    }
    false
}

pub(super) fn child_bounds(surface: &Surface, target: u32, nr: u32) -> Option<[u32; 4]> {
    if let Some([x, y, w, h]) = surface.child_rect(target).filter(|_| surface.child_exact(target)) {
        if nr == GET_WINDOW_RECT {
            return Some([x, y, w, h]);
        }
        // Client coordinates start at zero. At fractional scale the span
        // rounded at the child origin may differ by one pixel from the
        // span rounded at zero, so let the native host measure that case.
        if surface.coordinate_scale.load(Ordering::Acquire) == 100 {
            return Some([0, 0, w, h]);
        }
    }
    if request(surface, target, nr, &[], "")? == 0 { return None; }
    let [x, y, w, h, ..] = surface.command.args();
    Some([x, y, w, h])
}
