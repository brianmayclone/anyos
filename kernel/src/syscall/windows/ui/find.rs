// SPDX-License-Identifier: MIT
//! Process-local USER32 enumeration. Never acquire a second thread's
//! synchronous surface slot or hold the process lock across a host request.
use super::*;

struct Filter {
    class: u64,
    name: Option<String>,
    title: Option<String>,
}

impl Filter {
    fn class_matches(&self, p: &WxeProcessState, candidate: u64) -> bool {
        match &self.name {
            Some(name) => candidate
                .checked_sub(0xc000)
                .and_then(|i| p.classes.get(i as usize))
                .is_some_and(|c| c.procedure != 0 && c.name.eq_ignore_ascii_case(name)),
            None => self.class == 0 || self.class == candidate,
        }
    }

    fn title_matches(&self, text: &str) -> bool {
        self.title.as_ref().is_none_or(|filter| {
            text.chars()
                .flat_map(char::to_lowercase)
                .eq(filter.chars().flat_map(char::to_lowercase))
        })
    }

    fn child_matches(&self, pd: u64, surface: &Surface, hwnd: u32) -> Option<bool> {
        if self.class != 0 {
            let kind = request(surface, hwnd, CONTROL_KIND, &[], "")?;
            let matched = if kind == CUSTOM_CHILD {
                let table = WXE_PROCESSES.lock();
                let p = table.iter().find(|p| p.pd == pd)?;
                p.ui.children
                    .iter()
                    .find(|child| child.hwnd == hwnd)
                    .is_some_and(|child| self.class_matches(p, child.atom))
            } else {
                self.name.as_deref().is_some_and(|name| {
                    let expected = match kind {
                        BUTTON => "button",
                        EDIT => "edit",
                        STATIC => "static",
                        STATUS => "msctls_statusbar32",
                        REBAR => "rebarwindow32",
                        COMBO => "comboboxex32",
                        RICHEDIT => {
                            return ["richedit20a", "richedit20w", "richedit50w"]
                                .iter()
                                .any(|s| name.eq_ignore_ascii_case(s))
                        }
                        PROGRESS => "msctls_progress32",
                        SYSLINK => "syslink",
                        TAB_CONTROL => "systabcontrol32",
                        LIST_VIEW => "syslistview32",
                        TOOLTIP => "tooltips_class32",
                        _ => return false,
                    };
                    name.eq_ignore_ascii_case(expected)
                })
            };
            if !matched {
                return Some(false);
            }
        }
        if self.title.is_none() {
            return Some(true);
        }
        if request(surface, hwnd, GET_TEXT_W, &[], "")? == 0 {
            return Some(false);
        }
        let mut bytes = alloc::vec![0; TEXT_CAP];
        Some(self.title_matches(surface.command.read_text(&mut bytes)?))
    }

    fn child(&self, pd: u64, parent: u64, after: u64) -> Option<u64> {
        let (w, ..) = snapshot(pd, parent)?;
        if w.host == 0
            || w.close_sent
            || w.quit.is_some()
            || (parent != w.shm as u64
                && parent.wrapping_sub(w.control_base as u64) >= CONTROL_LIMIT as u64)
            || !helpers::is_user_range_accessible(w.address, PIXELS as u64)
        {
            return None;
        }
        let surface = unsafe { &*(w.address as *const Surface) };
        let mut current = request(surface, parent as u32, TOP_WINDOW, &[5], "")?;
        let mut ready = after == 0;
        // Bound traversal even if the UI changes during enumeration.
        for _ in 0..CONTROL_LIMIT {
            if current.wrapping_sub(w.control_base) >= CONTROL_LIMIT {
                break;
            }
            if ready && self.child_matches(pd, surface, current)? {
                return Some(current as u64);
            }
            ready |= current as u64 == after;
            current = request(surface, current, RELATED_WINDOW, &[2], "")?;
        }
        None
    }
}

pub(super) fn window(
    pd: u64,
    parent: u64,
    after: u64,
    class: u64,
    title: u64,
    wide: bool,
    extended: bool,
) -> Option<u64> {
    let filter = Filter {
        class,
        name: if class > 0xffff {
            Some(read_wxe_string(class, wide)?)
        } else {
            None
        },
        title: if title == 0 {
            None
        } else {
            Some(read_control_text(title, wide)?)
        },
    };
    let messages = parent == (-3i64) as u64 || parent == (-3i32) as u32 as u64;
    if parent > 1 && !messages {
        return filter.child(pd, parent, after);
    }
    let table = WXE_PROCESSES.lock();
    let p = table.iter().find(|p| p.pd == pd)?;
    let mut ready = after == 0;
    let mut matches = |handle: u64, atom: u64| {
        if !ready {
            ready = handle == after;
            return false;
        }
        filter.class_matches(p, atom)
            && (filter.title.is_none()
                || p.ui
                    .captions
                    .iter()
                    .any(|(h, caption)| *h == handle && filter.title_matches(caption)))
    };
    if !messages {
        for w in p.ui.windows.iter().rev() {
            if !w.close_sent && w.quit.is_none() && matches(w.shm as u64, w.class_atom) {
                return Some(w.shm as u64);
            }
        }
    }
    // Both NULL handles in FindWindowEx include message-only windows.
    for (i, slot) in p.helper_windows.iter().enumerate().rev() {
        let handle = HELPER_BASE + i as u64;
        if slot.is_some_and(|w| {
            let visible = if w.popup {
                !messages
            } else {
                messages || (extended && parent == 0 && after == 0)
            };
            visible && matches(handle, w.class_atom)
        }) {
            return Some(handle);
        }
    }
    None
}
