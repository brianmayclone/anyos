//! Menus, pictures and clipboard contents that programs hand over in shared
//! memory. The program learns when the desktop has read it.

use alloc::{string::String, vec::Vec};

use super::{AppIpcTarget, Desktop};
use crate::ipc_protocol as proto;
use crate::menu::MenuBarDef;

impl Desktop {
    /// The answer to a program that named the thread it wants it for.
    pub(super) fn has_read(&self, shm_id: u32, app_tid: u32) -> Option<(Option<AppIpcTarget>, [u32; 5])> {
        let target = self.get_ipc_target_for_tid(app_tid)?;
        Some((Some(target), [proto::RESP_SHM_READ, shm_id, 0, app_tid, 0]))
    }

    pub(super) fn take_menu(&mut self, window_id: u32, shm_id: u32) {
        if shm_id == 0 {
            anyos_std::println!("[ipc] SET_MENU rejected: shm_id=0 for win={}", window_id);
            return;
        }
        let shm_addr = anyos_std::ipc::shm_map(shm_id);
        if shm_addr == 0 {
            anyos_std::println!("[ipc] SET_MENU shm_map failed");
            return;
        }
        let bytes = (anyos_std::ipc::shm_size(shm_id) as usize).min(crate::menu::MENU_BYTES);
        let data = unsafe { core::slice::from_raw_parts(shm_addr as *const u8, bytes) };
        if let Some(def) = MenuBarDef::parse(data) {
            let (title, owner) = self
                .windows
                .iter()
                .find(|w| w.id == window_id)
                .map_or(("App", 0), |w| (w.title.as_str(), w.owner_tid));
            let program = self.program_names.of_owner(owner);
            self.menu_bar.set_menu(window_id, def, program, title);
            self.menu_bar.refresh_open(window_id, &mut self.compositor);
            self.redraw_menu_of(window_id);
        } else {
            anyos_std::println!("[ipc] SET_MENU rejected: win={}", window_id);
        }
        anyos_std::ipc::shm_unmap(shm_id);
    }

    pub(super) fn take_clipboard(&mut self, shm_id: u32, len: usize, format: u32) {
        // Format 2 = HTML companion of the current text (up to 16 MiB).
        let is_html = format == proto::CLIPBOARD_FORMAT_HTML;
        let max = if is_html { 16 * 1024 * 1024 } else { 65536 };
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
        anyos_std::process::publish_clipboard_change();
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
                if path.starts_with('/') && self.load_wallpaper(path) {
                    self.wallpaper_path[..path_len].copy_from_slice(path.as_bytes());
                    self.wallpaper_path_len = path_len;
                    self.wallpaper_to_save = Some(String::from(path));
                    self.compositor.damage_all();
                }
            }
        }
        anyos_std::ipc::shm_unmap(shm_id);
    }
}
