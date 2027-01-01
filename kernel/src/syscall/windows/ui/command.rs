//! Requests about one window that its host answers: messages of controls, size, state and text.

use super::*;

pub(super) fn command(s: WindowState, surface: &Surface, nr: u32, regs: &SyscallRegs) -> Option<u64> {
    let target: u32 = regs.r10.try_into().ok()?;
    // SetFocus(NULL) releases focus on the same surface queried by GetFocus.
    if target == 0 && nr != SET_FOCUS {
        return None;
    }
    let (a, b, c) = (regs.rdx, regs.r8, regs.r9);
    if matches!(nr, GET_DLG_ITEM | SEND_W | SEND_A) {
        if let Some(reply) = surface.repeated_control_reply(s.shm, s.control_base, target, nr, [a, b, c]) {
            return Some(reply);
        }
    }
    let send =
        |op, args: &[u32], text: &str| request(surface, target, op, args, text).map(u64::from);
    match nr {
        WINDOW_CLASS_ATOM if target == s.shm => Some(s.class_atom),
        CONTROL_PIXELS if target.wrapping_sub(s.control_base) < CONTROL_LIMIT => {
            // Validate and transfer bounded strips, even for wide HiDPI controls.
            // No PE object or DC handle is ever dereferenced by the UI host.
            if !(1..=4096).contains(&a) || !(1..=4096).contains(&b) || a * b > 1024 * 1024 {
                return None;
            }
            let stride = a as usize * 4;
            let mut first = 0;
            while first < b as usize {
                let rows = (TEXT_CAP / stride).min(b as usize - first);
                let src = c.checked_add((first * stride) as u64)?;
                let pixels = helpers::copy_user_bytes(src, rows * stride, TEXT_CAP)?;
                let args = [a as u32, b as u32, first as u32, rows as u32];
                if request_bytes(surface, target, nr, &args, &pixels)? == 0 {
                    return None;
                }
                first += rows;
            }
            Some(1)
        }
        CHILD_SPRITES if (target == s.shm || target.wrapping_sub(s.control_base) < CONTROL_LIMIT)
            && regs.r10 == u64::from(target) && a <= SPRITE_LIMIT as u64 => {
            if a == 0 { return send(nr, &[0], ""); }
            let bytes = helpers::copy_user_bytes(b, a as usize * SPRITE_BYTES, TEXT_CAP)?;
            request_bytes(surface, target, nr, &[a as u32], &bytes).map(u64::from)
        }
        CHILD_LAYER if target == s.shm && regs.r10 == u64::from(target) && (1..=3).contains(&a) && c <= 255 => {
            // Full opacity without a color changes nothing.
            let mode = if a == 2 && c == 255 { 0 } else { a as u32 | (c as u32) << 8 };
            let (red, green, blue) = (b as u32 & 255, b as u32 >> 8 & 255, b as u32 >> 16 & 255);
            surface.layer_key.store(red << 16 | green << 8 | blue, Ordering::Relaxed);
            surface.layer_mode.store(mode, Ordering::Release);
            Some(1)
        }
        CHILD_LAYER if target.wrapping_sub(s.control_base) < CONTROL_LIMIT
            && regs.r10 == u64::from(target) && (1..=4).contains(&a) && c <= 255 => {
            send(nr, &[a as u32, b as u32, c as u32], "")
        }
        WINDOW_REGION if target == s.shm && regs.r10 == u64::from(target) => {
            // PE32 cannot pack two edges into one register. Bit 2 selects
            // a guest RECT. Operation 8 reads the last accepted shape.
            if a == 8 {
                let [l, t, r, bottom] = s.region?;
                return Some(copy_rect(b, l, t, r.wrapping_sub(l), bottom.wrapping_sub(t)));
            }
            if a > 7 { return None; }
            let edges = if a & 1 == 0 {
                [0; 4]
            } else if a & 4 != 0 {
                let bytes = helpers::copy_user_bytes(b, 16, 16)?;
                let mut rect = [0; 4];
                for (edge, chunk) in rect.iter_mut().zip(bytes.chunks_exact(4)) {
                    *edge = u32::from_le_bytes(chunk.try_into().ok()?);
                }
                rect
            } else {
                [b as u32, (b >> 32) as u32, c as u32, (c >> 32) as u32]
            };
            let [l, t, r, bottom] = if a & 1 != 0 { s.clip_region(surface, edges)? } else { edges };
            let result = send(nr, &[a as u32 & 3, l, t, r, bottom], "")?;
            if result != 0 {
                state(current_process_pd()?, s.shm, |w| w.region = (a & 1 != 0).then_some(edges))?;
            }
            Some(result)
        }
        WINDOW_PROGRESS if target == s.shm => {
            let state = a as u32;
            if !matches!(state, 0 | 1 | 2 | 4 | 8 | u32::MAX) || b > 1000 {
                return None;
            }
            send(nr, &[state, b as u32], "")
        }
        WINDOW_MENU if target == s.shm => {
            if a == 0 {
                return send(nr, &[0], "");
            }
            let bytes = helpers::copy_user_bytes(b, usize::try_from(a).ok()?, TEXT_CAP)?;
            request_bytes(surface, target, nr, &[a as u32], &bytes).map(u64::from)
        }
        WINDOW_ICON if target == s.shm => {
            if a == 0 && b == 0 && c == 0 {
                return send(nr, &[0, 0], "");
            }
            // Only transfer a complete, bounded ARGB surface. The HICON
            // itself is meaningful solely inside the caller's PE runtime.
            if !(1..=128).contains(&a) || !(1..=128).contains(&b) {
                return None;
            }
            let pixels = helpers::copy_user_bytes(c, (a * b * 4) as usize, TEXT_CAP)?;
            request_bytes(surface, target, nr, &[a as u32, b as u32], &pixels).map(u64::from)
        }
        GET_RECT | GET_WINDOW_RECT => {
            // The native child coordinates are relative to its root's client area.
            let [x, y, w, h] = child_bounds(surface, target, nr)?;
            let origin = if nr == GET_RECT { 0 } else { s.client_origin(surface) };
            Some(copy_rect(a, x.wrapping_add(origin as u32), y.wrapping_add((origin >> 32) as u32), w, h))
        }
        IS_VISIBLE => surface.child_visibility(target).map(u64::from).or_else(|| send(nr, &[], "")),
        SET_FOCUS | GET_PARENT | DESTROY | IS_ENABLED | WINDOW_DPI | BRING_TO_TOP => {
            send(nr, &[], "")
        }
        SHOW | GET_DLG_ITEM | ENABLE_WINDOW | FONT_SIZE => send(nr, &[a as u32], ""),
        NEXT_DLG_TAB => send(nr, &[a.try_into().ok()?, b as u32], ""),
        SET_POS | MOVE_WINDOW if target == s.shm => {
            let (x, y, w, h, flags) = if nr == SET_POS {
                (b, c, stack_arg(regs, 5)?, stack_arg(regs, 6)?, stack_arg(regs, 7)? as u32)
            } else {
                (a, b, c, stack_arg(regs, 5)?, 0)
            };
            // The PE dispatcher marks borderless popup layouts. A desktop
            // fullscreen transition also needs a full monitor-sized move.
            // A window that covers the monitor keeps what the call leaves out
            // (SWP_NOSIZE and SWP_NOMOVE), as with a change of the order only.
            let (x, y) = if s.fullscreen && flags & 2 != 0 { (0, 0) } else { (x, y) };
            let (w, h) = if s.fullscreen && flags & 1 != 0 { (s.width as u64, s.height as u64) } else { (w, h) };
            let complete = s.fullscreen || flags & 3 == 0;
            let fullscreen = flags & 0x8000_0000 != 0 && complete && x as u32 == 0 && y as u32 == 0
                && screen_size().is_some()
                && current_process_pd().is_some_and(|pd| fills_screen((w as u32, h as u32), display_for(pd, &s).size()));
            let (w, h) = if fullscreen {
                (w as u32, h as u32)
            } else if flags & 1 == 0 {
                // Windows cuts each side of windows that are no popups instead of
                // refusing them (ptMaxTrackSize).
                let style = surface.window_style.load(Ordering::Acquire);
                let framed = style & WS_THICKFRAME != 0 || style & 0xc000_0000 == 0;
                let limits = current_process_pd().map(|pd| display_for(pd, &s))
                    .filter(|m| framed && m.size().0 != 0 && m.size().1 != 0);
                if let Some(m) = limits {
                    let (w, h) = s.frame.client((w as u32).min(m.metric(59, m.dpi)), (h as u32).min(m.metric(60, m.dpi)));
                    // The client area below a system caption stays on the screen.
                    if s.frame.top != 0 { (w.min(m.size().0), h.min(m.size().1)) } else { (w, h) }
                } else {
                    s.frame.client(w as u32, h as u32)
                }
            } else {
                (s.width, s.height)
            };
            if surface_size(w.max(1), h.max(1))? > s.capacity {
                return None;
            }
            if send(SET_POS, &[x as u32, y as u32, w, h, flags, fullscreen as u32], "")? == 0 {
                return None;
            }
            // Preserve the saved windowed position during the transition.
            place_window(surface, x as u32, y as u32, flags | if fullscreen { 2 } else { 0 });
            state(current_process_pd()?, s.shm, |owner| {
                owner.fullscreen = fullscreen;
                owner.width = w;
                owner.height = h;
            })?;
            Some(1)
        }
        SET_POS => send(
            nr,
            &[
                b as u32,
                c as u32,
                stack_arg(regs, 5)? as u32,
                stack_arg(regs, 6)? as u32,
                stack_arg(regs, 7)? as u32,
            ],
            "",
        ),
        MOVE_WINDOW => send(
            SET_POS,
            &[a as u32, b as u32, c as u32, stack_arg(regs, 5)? as u32, 0],
            "",
        ),
        SET_TEXT_W | SET_TEXT_A => set_control_text(surface, target, a, nr == SET_TEXT_W),
        GET_TEXT_W | GET_TEXT_A => {
            window_text(surface, target, nr == GET_TEXT_W, Some((a, b as u32)))
        }
        TEXT_LENGTH_W | TEXT_LENGTH_A => window_text(surface, target, nr == TEXT_LENGTH_W, None),
        SEND_W | SEND_A => match a as u32 {
            0xc => set_control_text(surface, target, c, nr == SEND_W), // WM_SETTEXT
            0xd => window_text(surface, target, nr == SEND_W, Some((c, b as u32))),
            0xe => window_text(surface, target, nr == SEND_W, None),
            TTM_GETTOOLCOUNT if send(CONTROL_KIND, &[], "")? == TOOLTIP as u64 => {
                send(SEND_W, &[TTM_GETTOOLCOUNT], "")
            }
            TTM_ADDTOOLA | TTM_ADDTOOLW | TTM_DELTOOLA | TTM_DELTOOLW
            | TTM_UPDATETIPTEXTA | TTM_UPDATETIPTEXTW
                if send(CONTROL_KIND, &[], "")? == TOOLTIP as u64 => {
                let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
                // TOOLINFO version 1 ends after lpszText.
                if read_user_u32(c)? < (if compat { 40 } else { 56 }) {
                    return Some(0);
                }
                let ptr = |off| {
                    let field = c.checked_add(off)?;
                    if compat { read_user_u32(field).map(u64::from) } else { read_user_u64(field) }
                };
                let flags = read_user_u32(c.checked_add(4)?)?;
                let owner = u32::try_from(ptr(8)?).ok()?;
                let id = ptr(if compat { 12 } else { 16 })?;
                let message = a as u32;
                let mut text = String::new();
                if !matches!(message, TTM_DELTOOLA | TTM_DELTOOLW) {
                    let addr = ptr(if compat { 36 } else { 48 })?;
                    // Resource IDs and LPSTR_TEXTCALLBACK are not pointers.
                    if addr > 0xffff && addr != (if compat { u32::MAX as u64 } else { u64::MAX }) {
                        text = read_wxe_string(addr, matches!(message, TTM_ADDTOOLW | TTM_UPDATETIPTEXTW))?;
                    }
                }
                send(SEND_W, &[message, owner, id as u32, (id >> 32) as u32, flags], &text)
            }
            TCM_GETITEMRECT if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                if c == 0 || send(SEND_W, &[TCM_GETITEMRECT, b as u32], "")? == 0 {
                    return Some(0);
                }
                let [x, y, w, h, ..] = surface.command.args();
                Some(copy_rect(c, x, y, w, h))
            }
            // The area for a page below the tabs, or with b the other way round.
            TCM_ADJUSTRECT if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                const EDGE: i32 = 2;
                let side = |at: u64| read_user_u32(c.checked_add(at * 4)?).map(|v| v as i32);
                let (left, top, right, bottom) = (side(0)?, side(1)?, side(2)?, side(3)?);
                let tabs = if send(SEND_W, &[TCM_GETITEMRECT, 0], "")? == 0 { 0 } else { surface.command.args()[3] as i32 };
                let sign = if b == 0 { 1 } else { -1 };
                let (x, y) = (left.wrapping_add(sign * EDGE), top.wrapping_add(sign * (tabs + EDGE)));
                let (w, h) = (right.wrapping_sub(sign * EDGE).wrapping_sub(x), bottom.wrapping_sub(sign * EDGE).wrapping_sub(y));
                Some(copy_rect(c, x as u32, y as u32, w as u32, h as u32))
            }
            TCM_GETROWCOUNT | TCM_GETITEMCOUNT | TCM_DELETEITEM | TCM_DELETEALLITEMS | TCM_GETCURSEL
            | TCM_SETCURSEL if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                let value = send(SEND_W, &[a as u32, b as u32], "")?;
                Some(value as i32 as i64 as u64)
            }
            TCM_INSERTITEMA | TCM_INSERTITEMW | TCM_SETITEMA | TCM_SETITEMW
            | TCM_GETITEMA | TCM_GETITEMW if send(CONTROL_KIND, &[], "")? == TAB_CONTROL as u64 => {
                let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
                let ptr = |off| {
                    let field = c.checked_add(off)?;
                    if compat { read_user_u32(field).map(u64::from) } else { read_user_u64(field) }
                };
                let msg = a as u32;
                let wide = msg >= TCM_GETITEMW;
                let mask = read_user_u32(c)?;
                let text_field = if compat { 12 } else { 16 };
                let param_field = if compat { 24 } else { 32 };
                if matches!(msg, TCM_GETITEMA | TCM_GETITEMW) {
                    if send(SEND_W, &[TCM_GETITEMW, b as u32], "")? == 0 {
                        return Some(0);
                    }
                    if mask & 1 != 0 {
                        let cap = read_user_u32(c.checked_add(if compat { 16 } else { 24 })?)?;
                        command_text(surface, wide, Some((ptr(text_field)?, cap)))?;
                    }
                    if mask & 8 != 0 {
                        let [lo, hi, ..] = surface.command.args();
                        let dst = c.checked_add(param_field)?;
                        let ok = if compat { write_user_u32(dst, lo) } else {
                            write_user_u64(dst, lo as u64 | (hi as u64) << 32)
                        };
                        if !ok { return None; }
                    }
                    return Some(1);
                }
                let param = if mask & 8 != 0 { ptr(param_field)? } else { 0 };
                let text = if mask & 1 != 0 {
                    read_control_text(ptr(text_field)?, wide)?
                } else {
                    String::new()
                };
                let op = if matches!(msg, TCM_INSERTITEMA | TCM_INSERTITEMW) {
                    TCM_INSERTITEMW
                } else {
                    TCM_SETITEMW
                };
                let result = send(SEND_W, &[op, b as u32, mask, param as u32, (param >> 32) as u32], &text)?;
                Some(result as i32 as i64 as u64)
            }
            LM_GETIDEALHEIGHT if send(CONTROL_KIND, &[], "")? == SYSLINK as u64 => {
                let height = send(SEND_W, &[LM_GETIDEALHEIGHT, b as u32], "")?;
                if c != 0 && height != 0 {
                    let [width, height, ..] = surface.command.args();
                    if !write_user_u64(c, width as u64 | (height as u64) << 32) {
                        return None;
                    }
                }
                Some(height)
            }
            LM_GETITEM | LM_SETITEM if send(CONTROL_KIND, &[], "")? == SYSLINK as u64 => {
                let mask = read_user_u32(c)?;
                let index = read_user_u32(c.checked_add(4)?)?;
                if mask & 1 == 0 || mask & !15 != 0 {
                    return None;
                }
                if a as u32 == LM_SETITEM {
                    if mask != 3 {
                        return None;
                    }
                    let state = read_user_u32(c.checked_add(8)?)?;
                    let bits = read_user_u32(c.checked_add(12)?)?;
                    return send(SEND_W, &[LM_SETITEM, index, bits & 7, state], "");
                }
                if send(SEND_W, &[LM_GETITEM, index], "")? == 0 {
                    return None;
                }
                let mut buf = alloc::vec![0; LINK_TEXT_BYTES];
                let text = surface.command.read_bytes(&mut buf)?;
                if text.len() != LINK_TEXT_BYTES {
                    return None;
                }
                if mask & 2 != 0 {
                    let bits = read_user_u32(c.checked_add(12)?)?;
                    if !write_user_u32(c.checked_add(8)?, surface.command.args()[0] & bits) {
                        return None;
                    }
                }
                let id = c.checked_add(16)?;
                if mask & 4 != 0 && !helpers::copy_to_user_bytes(id, &text[..LINK_ID_BYTES], LINK_ID_BYTES) {
                    return None;
                }
                if mask & 8 != 0 && !helpers::copy_to_user_bytes(
                    id.checked_add(LINK_ID_BYTES as u64)?, &text[LINK_ID_BYTES..], LINK_TEXT_BYTES,
                ) {
                    return None;
                }
                Some(1)
            }
            // EM_GETTEXTLENGTHEX, GTL_DEFAULT and GTL_NUMCHARS in UTF-16.
            0x45f if send(CONTROL_KIND, &[], "")? == RICHEDIT as u64 => {
                if !matches!(read_user_u32(b)?, 0 | 8) || read_user_u32(b.checked_add(4)?)? != 1200
                {
                    return None;
                }
                window_text(surface, target, true, None)
            }
            0x437 if send(CONTROL_KIND, &[], "")? == RICHEDIT as u64 => {
                // EM_EXSETSEL uses two signed 32-bit positions on both ABIs.
                let start = read_user_u32(c)?;
                let end = read_user_u32(c.checked_add(4)?)?;
                send(SEND_W, &[0x437, start, end], "")
            }
            0xc2 if matches!(send(CONTROL_KIND, &[], "")? as u32, EDIT | RICHEDIT) => {
                // EM_REPLACESEL. Marshal text only after checking the class.
                let text = read_control_text(c, nr == SEND_W)?;
                send(SEND_W, &[0xc2, b as u32], &text)
            }
            0xb0 => {
                // EM_GETSEL
                let result = send(SEND_W, &[0xb0], "")?;
                let [start, end, ..] = surface.command.args();
                if b != 0 {
                    write_user_u32(b, start);
                }
                if c != 0 {
                    write_user_u32(c, end);
                }
                Some(result)
            }
            // Class-specific messages share the WM_USER namespace. Validate
            // the target before interpreting lParam as a pointer.
            0x404 | 0x405 if send(CONTROL_KIND, &[], "")? == PROGRESS as u64 => {
                // PBM_SETSTEP and PBM_STEPIT take only scalar arguments.
                send(SEND_W, &[a as u32, b as u32, 0], "")
            }
            msg @ (CB_ADDSTRING | CB_DELETESTRING | CB_GETCOUNT | CB_GETCURSEL | CB_GETLBTEXT
            | CB_GETLBTEXTLEN | CB_INSERTSTRING | CB_RESETCONTENT | CB_FINDSTRING | CB_SELECTSTRING
            | CB_SETCURSEL | CB_GETITEMDATA | CB_SETITEMDATA | CB_FINDSTRINGEXACT) => {
                combo::message(surface, target, msg, b, c, nr == SEND_W)
            }
            0x43a if send(CONTROL_KIND, &[], "")? == RICHEDIT as u64 => {
                // EM_GETCHARFORMAT. The plain editor exposes one family/size.
                if read_user_u32(c)? < 92 {
                    return None;
                }
                let mut format = [0; 88];
                let mask = 0xa0000000u32; // CFM_FACE | CFM_SIZE
                format[0..4].copy_from_slice(&mask.to_le_bytes());
                format[8..12].copy_from_slice(&210u32.to_le_bytes());
                for (dst, unit) in format[22..]
                    .chunks_exact_mut(2)
                    .zip("Inter".encode_utf16())
                {
                    dst.copy_from_slice(&unit.to_le_bytes());
                }
                helpers::copy_to_user_bytes(c.checked_add(4)?, &format, 88).then_some(mask as u64)
            }
            // Only transfer integer parameters for the supported messages.
            0xf0 | 0xf1 | 0xf2 | 0xf3 | 0x401 | 0x402 | 0x403 | 0x409 |
            0x410 | 0x41b | 0x423 | 0x406 | 0x407 | 0xb1 | 0xb8 | 0xb9 | 0xbb | 0xc5
            | 0xc9 | 0xcc => send(SEND_W, &[a as u32, b as u32, c as u32], ""),
            _ => None,
        },
        _ => None,
    }
}
