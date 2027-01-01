//! Menus, pictures and clipboard contents that programs hand over in shared
//! memory. The program learns when the desktop has read it.

use alloc::vec::Vec;

use super::{AppIpcTarget, Desktop};
use crate::ipc_protocol as proto;
use crate::menu::MenuBarDef;

impl Desktop {
    /// The answer to a program that named the thread it wants it for.
    pub(super) fn has_read(&self, shm_id: u32, app_tid: u32) -> Option<(Option<AppIpcTarget>, [u32; 5])> {
        let target = self.get_ipc_target_for_tid(app_tid)?;
        Some((Some(target), [proto::RESP_SHM_READ, shm_id, 0, app_tid, 0]))
    }

    pub(super) fn take_menu(&mut self, window_id: u32, shm_id: u32, app_tid: u32) {
        if shm_id == 0 {
            anyos_std::println!("[ipc] SET_MENU rejected: shm_id=0 for win={}", window_id);
            return;
        }
        let size = anyos_std::ipc::shm_size(shm_id);
        let transfer = anyos_std::ipc::shm_map_transfer(shm_id, app_tid, size);
        // Legacy menus can also come from a helper thread. Only accept
        // keyboard requests in a transfer from the owner of the window.
        let shm_addr = if transfer == 0 { anyos_std::ipc::shm_map(shm_id) } else { transfer };
        if shm_addr == 0 {
            anyos_std::println!("[ipc] SET_MENU shm_map failed");
            return;
        }
        let bytes = (size as usize).min(crate::menu::MENU_BYTES);
        let data = unsafe { core::slice::from_raw_parts(shm_addr as *const u8, bytes) };
        let request = MenuBarDef::parse_request(data);
        anyos_std::ipc::shm_unmap(shm_id);
        let Some((def, key)) = request else {
            anyos_std::println!("[ipc] SET_MENU rejected: win={}", window_id);
            return;
        };
        let window = self.windows.iter().find(|w| w.id == window_id);
        let (title, owner) = window.map_or(("App", 0), |w| (w.title.as_str(), w.owner_tid));
        if key.is_some() && (transfer == 0 || owner == 0 || owner != app_tid) {
            return;
        }
        let enabled = window.is_some_and(|w| !w.disabled && w.minimized_at.is_none());
        let program = self.program_names.of_owner(owner);
        let supplied = def.menus.len();
        self.menu_bar.set_menu(window_id, def, program, title);
        self.menu_bar.refresh_open(window_id, &mut self.compositor);
        self.redraw_menu_of(window_id);

        // A focus change in transit must not open another window's menu.
        let Some(index) = key else { return };
        if !enabled || !self.menubar_effective_visible() || self.menu_bar.dialog
            || self.menu_bar.active_window_id != Some(window_id)
            || self.focused_window != Some(window_id) || self.blocked_by_dialog(window_id)
        {
            return;
        }
        if index == u32::MAX {
            self.activate_menubar_keyboard();
        } else if let Some(active) = self.menu_bar.active_def() {
            // set_menu prepends the program menu only when needed.
            let offset = usize::from(active.menus.len() > supplied);
            self.open_menu_with_keys(index as usize + offset);
        }
    }

    pub(super) fn take_clipboard(&mut self, shm_id: u32, len: usize, format: u32) {
        // Format 2 = HTML companion of the current text (up to 16 MiB).
        let is_html = format == proto::CLIPBOARD_FORMAT_HTML;
        use anyos_std::ui::{clipboard, window::CLIPBOARD_TEXT};
        let max = match format {
            CLIPBOARD_TEXT | clipboard::SECRET => clipboard::TEXT_BYTES,
            proto::CLIPBOARD_FORMAT_HTML => 16 * 1024 * 1024,
            _ => clipboard::URI_BYTES,
        };
        if shm_id == 0 || len == 0 || len > max || len > anyos_std::ipc::shm_size(shm_id) as usize {
            anyos_std::println!("[clipboard] SET rejected: len={}", len);
            return;
        }
        let shm_addr = anyos_std::ipc::shm_map(shm_id);
        if shm_addr == 0 {
            anyos_std::println!("[clipboard] SET shm_map failed");
            return;
        }
        let data = unsafe { core::slice::from_raw_parts(shm_addr as *const u8, len) };
        if is_html {
            self.clipboard_html = data.to_vec();
        } else {
            self.clipboard_data = data.to_vec();
            self.clipboard_format = format;
            // A new text invalidates the companion of the old one.
            self.clipboard_html = Vec::new();
        }
        anyos_std::ipc::shm_unmap(shm_id);
        self.clipboard_sequence = anyos_std::process::publish_clipboard_change();
    }

    pub(super) fn take_wallpaper(&mut self, shm_id: u32) {
        if shm_id == 0 {
            anyos_std::println!("[ipc] SET_WALLPAPER rejected: shm_id=0");
            return;
        }
        let shm_addr = anyos_std::ipc::shm_map(shm_id);
        if shm_addr == 0 {
            anyos_std::println!("[ipc] SET_WALLPAPER shm_map failed");
            return;
        }
        let data = unsafe { core::slice::from_raw_parts(shm_addr as *const u8, 256) };
        let path_len = data.iter().position(|&b| b == 0).unwrap_or(256);
        if path_len < self.wallpaper_path.len() {
            if let Ok(path) = core::str::from_utf8(&data[..path_len]) {
                if path.starts_with('/') {
                    crate::app::disk::new_wallpaper(path.into());
                }
            }
        }
        anyos_std::ipc::shm_unmap(shm_id);
    }
}
