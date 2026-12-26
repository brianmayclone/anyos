//! IPC command handling — processes app commands and drains window events.

use alloc::string::String;
use alloc::vec::Vec;

use crate::compositor::Rect;
use crate::ipc_protocol as proto;
use proto::title_actions::{ActionPage, CMD_SET_TITLE_ACTIONS, EVT_TITLE_ACTION};
use crate::menu::MenuBarDef;

#[path = "../../../shared/src/window_previews.rs"]
mod window_previews;
use super::window::*;
use super::{AppIpcTarget, Desktop};

// ── Desktop IPC Methods ────────────────────────────────────────────────────

impl Desktop {
    fn set_window_title(&mut self, window_id: u32, title: String) {
        let Some(win) = self.windows.iter_mut().find(|w| w.id == window_id) else { return };
        let old = core::mem::replace(&mut win.title, title.clone());
        self.render_titlebar(window_id);
        if self.menu_bar.rename_app(window_id, &old, &title) {
            self.redraw_menu_of(window_id);
        }
    }

    fn redraw_menu_of(&mut self, window_id: u32) {
        if let Some(focused) = self.focused_window {
            // The first menu of a window that is already in front.
            self.update_menu_window(focused);
        }
        if self.menu_bar.active_window_id == Some(window_id) {
            self.draw_menubar();
            self.compositor
                .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
        }
    }

    fn owns_window(&self, owner_tid: u32, window_id: u32) -> bool {
        owner_tid != 0
            && self
                .windows
                .iter()
                .any(|w| w.id == window_id && w.owner_tid == owner_tid)
    }

    /// Forward all queued window events to apps via the event channel.
    /// Returns `(target, event)` pairs.
    pub fn drain_ipc_events(&mut self) -> Vec<(Option<AppIpcTarget>, [u32; 5])> {
        let mut out = Vec::new();
        for win in &mut self.windows {
            if win.owner_tid == 0 {
                continue;
            }
            let target_sub = self
                .app_subs
                .iter()
                .find(|(t, _)| *t == win.owner_tid)
                .map(|(_, target)| *target);

            while let Some(evt) = win.events.pop_front() {
                let ipc_type = match evt[0] {
                    EVENT_KEY_DOWN => proto::EVT_KEY_DOWN,
                    EVENT_KEY_UP => proto::EVT_KEY_UP,
                    EVENT_MOUSE_DOWN => proto::EVT_MOUSE_DOWN,
                    EVENT_MOUSE_UP => proto::EVT_MOUSE_UP,
                    EVENT_MOUSE_SCROLL => proto::EVT_MOUSE_SCROLL,
                    EVENT_RESIZE => proto::EVT_RESIZE,
                    EVENT_WINDOW_CLOSE => proto::EVT_WINDOW_CLOSE,
                    EVENT_MENU_ITEM => proto::EVT_MENU_ITEM,
                    EVENT_STATUS_ICON_CLICK => proto::EVT_STATUS_ICON_CLICK,
                    EVENT_STATUS_ICON_SECONDARY => proto::EVT_STATUS_ICON_SECONDARY,
                    EVENT_MOUSE_MOVE => proto::EVT_MOUSE_MOVE,
                    EVENT_FOCUS_LOST => proto::EVT_FOCUS_LOST,
                    EVENT_FOCUS_GAINED => proto::EVT_FOCUS_GAINED,
                    EVENT_FULLSCREEN_ENTER => proto::EVT_FULLSCREEN_ENTER,
                    EVENT_FULLSCREEN_EXIT => proto::EVT_FULLSCREEN_EXIT,
                    EVENT_DRAG_ENTER => proto::EVT_DRAG_ENTER,
                    EVENT_DRAG_OVER => proto::EVT_DRAG_OVER,
                    EVENT_DRAG_LEAVE => proto::EVT_DRAG_LEAVE,
                    EVENT_DROP => proto::EVT_DROP,
                    EVENT_DRAG_FEEDBACK => proto::EVT_DRAG_FEEDBACK,
                    EVENT_DRAG_END => proto::EVT_DRAG_END,
                    EVENT_TITLE_ACTION => EVT_TITLE_ACTION,
                    EVENT_WINDOW_MOVED => proto::EVT_WINDOW_MOVED,
                    EVENT_WINDOW_MAXIMIZED => proto::EVT_WINDOW_MAXIMIZED,
                    _ => continue,
                };
                out.push((target_sub, [ipc_type, win.id, evt[1], evt[2], evt[3]]));
            }
        }
        // Drain tray events for windowless apps
        out.extend(self.tray_ipc_events.drain(..));
        out
    }

    /// Look up the reply-channel target for an app by TID.
    pub fn get_ipc_target_for_tid(&self, tid: u32) -> Option<AppIpcTarget> {
        self.app_subs
            .iter()
            .find(|(t, _)| *t == tid)
            .map(|(_, target)| *target)
    }

    /// Process an IPC command from an app.
    pub fn handle_ipc_command(
        &mut self,
        cmd: &[u32; 5],
    ) -> Option<(Option<AppIpcTarget>, [u32; 5])> {
        match cmd[0] {
            proto::CMD_CREATE_WINDOW => {
                let app_tid = cmd[1];
                let wh = cmd[2];
                let width = wh >> 16;
                let height = wh & 0xFFFF;
                let xy = cmd[3];
                let raw_x = (xy >> 16) as u16;
                let raw_y = (xy & 0xFFFF) as u16;
                let shm_id_and_flags = cmd[4];
                let shm_id = shm_id_and_flags >> 16;
                let flags = shm_id_and_flags & 0xFFFF;

                if shm_id == 0 || !self.validate_window_surface(width, height, flags) {
                    anyos_std::println!(
                        "[ipc] CREATE_WINDOW rejected: shm={} w={} h={}",
                        shm_id,
                        width,
                        height
                    );
                    return None;
                }

                let shm_addr = anyos_std::ipc::shm_map(shm_id);
                if shm_addr == 0 {
                    anyos_std::println!("[ipc] CREATE_WINDOW shm_map failed for shm_id={}", shm_id);
                    return None;
                }

                let win_id = self.create_ipc_window(
                    app_tid,
                    width,
                    height,
                    flags,
                    shm_id,
                    shm_addr as *mut u32,
                    raw_x,
                    raw_y,
                );

                let target = self.get_ipc_target_for_tid(app_tid);
                Some((
                    target,
                    [proto::RESP_WINDOW_CREATED, win_id, shm_id, app_tid, 0],
                ))
            }
            proto::CMD_DESTROY_WINDOW => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] DESTROY_WINDOW rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                    let app_tid = self.windows[idx].owner_tid;
                    self.destroy_window(window_id);
                    let remaining = self
                        .windows
                        .iter()
                        .filter(|w| w.owner_tid == app_tid)
                        .count() as u32;
                    let target = self.get_ipc_target_for_tid(app_tid);
                    Some((
                        target,
                        [
                            proto::RESP_WINDOW_DESTROYED,
                            window_id,
                            app_tid,
                            remaining,
                            0,
                        ],
                    ))
                } else {
                    None
                }
            }
            proto::CMD_PRESENT => {
                let window_id = cmd[1];
                // Extract optional dirty rect from packed fields:
                // cmd[3] = (x << 16) | y, cmd[4] = (w << 16) | h
                // Both zero = full present (backward compatible)
                let dirty_rect = if cmd[3] != 0 || cmd[4] != 0 {
                    let x = (cmd[3] >> 16) as u32;
                    let y = (cmd[3] & 0xFFFF) as u32;
                    let w = (cmd[4] >> 16) as u32;
                    let h = (cmd[4] & 0xFFFF) as u32;
                    if w > 0 && h > 0 {
                        Some(Rect::new(x as i32, y as i32, w, h))
                    } else {
                        None
                    }
                } else {
                    None
                };
                self.present_ipc_window(window_id, dirty_rect);
                None
            }
            CMD_SET_TITLE_ACTIONS => {
                let [_, id, tid, shm, generation] = *cmd;
                if !self.owns_window(tid, id) {
                    return None;
                }
                let size = core::mem::size_of::<ActionPage>() as u32;
                let addr = anyos_std::ipc::shm_map_transfer(shm, tid, size);
                if addr == 0 {
                    return None;
                }
                let actions = unsafe { &*(addr as *const ActionPage) }.snapshot(generation);
                anyos_std::ipc::shm_unmap(shm);
                let actions = actions?;
                self.cancel_title_action(id);
                let win = self.windows.iter_mut().find(|w| w.id == id)?;
                win.commands = actions.into_iter().map(super::actions::Button::new).collect();
                win.command_generation = generation;
                self.render_titlebar(id);
                None
            }
            proto::CMD_TITLE_PART => {
                let window_id = cmd[1];
                let len = (cmd[2] >> 16) as usize;
                let offset = (cmd[2] & 0xffff) as usize;
                if offset >= len || len > 256 || offset % 8 != 0 {
                    return None;
                }
                let win = self.windows.iter_mut().find(|w| w.id == window_id)?;
                if offset == 0 {
                    win.pending_title.clear();
                }
                if offset != win.pending_title.len() {
                    win.pending_title.clear();
                    return None;
                }
                let mut bytes = [0u8; 8];
                bytes[..4].copy_from_slice(&cmd[3].to_le_bytes());
                bytes[4..].copy_from_slice(&cmd[4].to_le_bytes());
                win.pending_title.extend_from_slice(&bytes[..(len - offset).min(8)]);
                if win.pending_title.len() == len {
                    if let Ok(title) = core::str::from_utf8(&win.pending_title) {
                        if win.title != title {
                            let title = String::from(title);
                            self.set_window_title(window_id, title);
                        }
                    }
                }
                None
            }
            proto::CMD_SET_TITLE => {
                let window_id = cmd[1];
                let title_words = [cmd[2], cmd[3], cmd[4]];
                let title_bytes = proto::unpack_title(title_words);
                let len = title_bytes.iter().position(|&b| b == 0).unwrap_or(12);
                if let Ok(title) = core::str::from_utf8(&title_bytes[..len]) {
                    if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                        self.windows[idx].pending_title.clear();
                        if self.windows[idx].title == title {
                            return None;
                        }
                        self.set_window_title(window_id, String::from(title));
                    }
                }
                None
            }
            proto::CMD_MOVE_WINDOW => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                let x = cmd[3] as i32;
                let y = cmd[4] as i32;
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] MOVE_WINDOW rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                    let layer_id = self.windows[idx].layer_id;
                    self.windows[idx].x = x;
                    self.windows[idx].y = y;
                    self.compositor.move_layer(layer_id, x, y);
                }
                None
            }
            proto::CMD_SET_MENU => {
                let window_id = cmd[1];
                let shm_id = cmd[2];
                if shm_id == 0 {
                    anyos_std::println!("[ipc] SET_MENU rejected: shm_id=0 for win={}", window_id);
                    return None;
                }
                let shm_addr = anyos_std::ipc::shm_map(shm_id);
                if shm_addr == 0 {
                    anyos_std::println!("[ipc] SET_MENU shm_map failed for shm_id={}", shm_id);
                    return None;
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
                let owner_tid = self
                    .windows
                    .iter()
                    .find(|w| w.id == window_id)
                    .map(|w| w.owner_tid)
                    .unwrap_or(0);
                let target = self.get_ipc_target_for_tid(owner_tid);
                Some((target, [proto::RESP_MENU_SET, window_id, 0, owner_tid, 0]))
            }
            proto::CMD_ADD_STATUS_ICON => {
                let app_tid = cmd[1];
                let icon_id = cmd[2];
                let shm_id = cmd[3];
                let target = self.get_ipc_target_for_tid(app_tid);
                let reply = |accepted: bool| {
                    (cmd[4] & 1 != 0).then_some((
                        target,
                        [proto::RESP_STATUS_ICON, app_tid, icon_id, shm_id, accepted as u32],
                    ))
                };
                if shm_id == 0 {
                    anyos_std::println!("[ipc] ADD_STATUS_ICON rejected: shm_id=0 tid={}", app_tid);
                    return reply(false);
                }
                // Bits 8 to 15 hold the pixels per side. Without them it is 16.
                let side = match cmd[4] >> 8 & 0xFF {
                    0 => 16,
                    side => side,
                };
                if !(16..=64).contains(&side) || anyos_std::ipc::shm_size(shm_id) < side * side * 4 {
                    return reply(false);
                }
                let shm_addr = anyos_std::ipc::shm_map(shm_id);
                if shm_addr == 0 {
                    anyos_std::println!(
                        "[ipc] ADD_STATUS_ICON shm_map failed for shm_id={}",
                        shm_id
                    );
                    return reply(false);
                }
                let pixel_data =
                    unsafe { core::slice::from_raw_parts(shm_addr as *const u32, (side * side) as usize) };
                let accepted = self
                    .menu_bar
                    .add_status_icon(app_tid, icon_id, pixel_data, side, self.screen_width);
                if accepted {
                    self.draw_menubar();
                    self.compositor.add_damage(Rect::new(
                        0,
                        0,
                        self.screen_width,
                        menubar_height() + 1,
                    ));
                }
                anyos_std::ipc::shm_unmap(shm_id);
                reply(accepted)
            }
            proto::CMD_REMOVE_STATUS_ICON => {
                let app_tid = cmd[1];
                let icon_id = cmd[2];
                if self
                    .menu_bar
                    .remove_status_icon(app_tid, icon_id, self.screen_width)
                {
                    self.draw_menubar();
                    self.compositor.add_damage(Rect::new(
                        0,
                        0,
                        self.screen_width,
                        menubar_height() + 1,
                    ));
                }
                None
            }
            proto::CMD_UPDATE_MENU_ITEM => {
                let window_id = cmd[1];
                let item_id = cmd[2];
                let new_flags = cmd[3];
                if self
                    .menu_bar
                    .update_item_flags(window_id, item_id, new_flags)
                {
                    if self.menu_bar.active_window_id == Some(window_id) {
                        self.draw_menubar();
                        self.compositor.add_damage(Rect::new(
                            0,
                            0,
                            self.screen_width,
                            menubar_height() + 1,
                        ));
                    }
                    if let Some(ref dd) = self.menu_bar.open_dropdown {
                        if dd.owner_window_id == window_id {
                            self.menu_bar.render_dropdown(&mut self.compositor);
                        }
                    }
                }
                None
            }
            proto::CMD_SET_DOCK_AREA => {
                let dock_id = self.find_dock_window()?;
                if self.owns_window(cmd[1], dock_id) && cmd[2] <= 2 && cmd[3] <= 192 {
                    self.dock_area = (cmd[3] != 0).then_some((dock_id, cmd[2], cmd[3]));
                    self.publish_work_area();
                }
                None
            }
            window_previews::CMD_WINDOW_PREVIEWS => {
                // Pictures of other programs are for the Dock only.
                let dock_id = self.find_dock_window()?;
                if self.owns_window(cmd[1], dock_id) {
                    // The list is in order of use, and this request follows a click on the Dock.
                    let front = self.windows.iter().rev()
                        .find(|w| w.listed_in_dock() && w.minimized_at.is_none()
                            && w.owner_tid != cmd[1] && w.flags & WIN_FLAG_DESKTOP == 0)
                        .map_or(0, |w| w.owner_tid);
                    window_previews::answer(*cmd, front, |tid| {
                        let listed = || self.windows.iter().rev().filter(|w| w.owner_tid == tid && w.listed_in_dock());
                        let win = listed().find(|w| w.modal_owner == 0).or_else(|| listed().next())?;
                        let layer = self.compositor.get_layer(win.layer_id)?;
                        let pixels = if layer.is_vram { &[][..] } else { layer.pixel_slice() };
                        Some((win.title.as_str(), layer.width, layer.height, pixels))
                    });
                }
                None
            }
            proto::CMD_REGISTER_SUB => {
                let app_tid = cmd[1];
                let sub_id = cmd[2];
                let channel_id = cmd[3];
                let target = AppIpcTarget { channel_id, sub_id };
                if let Some(entry) = self.app_subs.iter_mut().find(|(t, _)| *t == app_tid) {
                    entry.1 = target;
                } else {
                    self.app_subs.push((app_tid, target));
                }
                None
            }
            proto::CMD_SET_TASK_FRAME => {
                let [_, tid, frame, show, traits] = *cmd;
                if tid == 0 || frame > 3 || show > 5 { return None; }
                let mut owned = self.windows.iter().enumerate().filter(|(_, w)| w.owner_tid == tid);
                let (index, window) = owned.next()?;
                if owned.next().is_some() || window.fullscreen { return None; }
                let id = window.id;
                if traits & proto::TASK_FRAME_TRAITS != 0 {
                    const MASK: u32 = WIN_FLAG_NOT_RESIZABLE | WIN_FLAG_NO_MINIMIZE
                        | WIN_FLAG_NO_MAXIMIZE | WIN_FLAG_ALPHA_HIT_TEST | WIN_FLAG_NO_FOCUS_ON_CLICK;
                    let win = &mut self.windows[index];
                    win.flags = win.flags & !MASK | traits & MASK;
                    // A bare popup has no shadow, as at its creation.
                    let shadow = traits & WIN_FLAG_ALPHA_HIT_TEST == 0 || win.flags & WIN_FLAG_SHADOW != 0;
                    let layer = win.layer_id;
                    if let Some(layer) = self.compositor.get_layer_mut(layer) {
                        layer.rounded_frame &= shadow;
                        layer.has_shadow = shadow;
                    }
                    if frame == 0 { self.render_window(id); }
                }
                if frame != 0 {
                    let win = &mut self.windows[index];
                    win.flags &= !WIN_FLAG_CLIENT_CAPTION;
                    if frame == 3 { win.flags |= WIN_FLAG_CLIENT_CAPTION; }
                    if frame >= 2 { win.flags |= WIN_FLAG_BORDERLESS; }
                    else { win.flags &= !WIN_FLAG_BORDERLESS; }
                    self.compositor.resize_layer(win.layer_id, win.content_width, win.full_height());
                    if win.maximized { self.fit_maximized(index); }
                    self.render_window(id);
                }
                if show == 5 {
                    self.restore_window(index);
                    self.raise_with_dialogs(id);
                    self.ensure_top_layers();
                    return None;
                }
                let win = &self.windows[index];
                if show == 3 {
                    if self.mouse_buttons & 1 != 0 && self.dragging.is_none() && self.resizing.is_none()
                        && win.flags & WIN_FLAG_NO_MOVE == 0 && !win.maximized
                        && self.topmost_window_hit(self.mouse_x,self.mouse_y,true).is_some_and(|(w,_)| w == id)
                    {
                        self.dragging = Some(DragState {
                            window_id: id, offset_x: self.mouse_x - win.x,
                            offset_y: self.mouse_y - win.y, moved: false,
                        });
                    }
                } else if (show == 4 || (show != 0 && win.maximized != (show == 2)))
                    && (show == 1 || (win.is_resizable() && win.flags & WIN_FLAG_NO_MAXIMIZE == 0))
                {
                    self.toggle_maximize(id);
                }
                None
            }
            proto::CMD_SET_MAXIMIZED => {
                let [_, id, tid, on, _] = *cmd;
                let win = self.windows.iter().find(|w| w.id == id && w.owner_tid == tid)?;
                let allowed = win.is_resizable() && win.flags & WIN_FLAG_NO_MAXIMIZE == 0;
                if win.maximized != (on != 0) && !win.fullscreen && (allowed || on == 0) {
                    self.toggle_maximize(id);
                }
                None
            }
            proto::CMD_SET_EMBEDDED => {
                self.set_embedded(cmd[1], cmd[2] != 0);
                None
            }
            proto::CMD_SET_HOST_OWNER => {
                self.set_host_owner(cmd[1], cmd[2], cmd[3] != 0);
                None
            }
            proto::CMD_SET_TASK_VISIBILITY => {
                let tid = cmd[1];
                if tid == 0 || cmd[2] > 1 {
                    return None;
                }
                // Hosts with several independent windows cannot be addressed
                // unambiguously by a single owner TID.
                let mut owned = self.windows.iter_mut().filter(|w| w.owner_tid == tid);
                let win = owned.next()?;
                if owned.next().is_some() || win.listed_in_dock() == (cmd[2] != 0) {
                    return None;
                }
                if cmd[2] != 0 {
                    win.flags &= !WIN_FLAG_SKIP_TASKBAR;
                } else {
                    win.flags |= WIN_FLAG_SKIP_TASKBAR;
                }
                let id = win.id;
                if cmd[2] != 0 {
                    self.assign_fkey_slot(id);
                } else {
                    self.release_fkey_slot(id);
                }
                self.render_titlebar(id);
                // Defer publishing until the render lock is released.
                Some((None, [proto::CMD_SET_TASK_VISIBILITY, tid, id, 0, 0]))
            }
            proto::CMD_FOCUS_BY_TID => {
                let owner_tid = cmd[1];
                if let Some(win_id) = self
                    .windows
                    .iter()
                    .find(|w| w.owner_tid == owner_tid)
                    .map(|w| w.id)
                {
                    if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                        self.restore_window(idx);
                    }
                    self.focus_window(win_id);
                }
                None
            }
            proto::CMD_HIDE_BY_TID => {
                let owner_tid = cmd[1];
                // Hide all windows of this TID (save bounds, move off-screen)
                for idx in 0..self.windows.len() {
                    if self.windows[idx].owner_tid == owner_tid && self.windows[idx].x >= 0 {
                        self.hide_window(idx);
                    }
                }
                // Focus next visible window
                if let Some(next_id) = self
                    .windows
                    .iter()
                    .rev()
                    .find(|w| w.owner_tid != owner_tid && w.x >= 0)
                    .map(|w| w.id)
                {
                    self.focus_window(next_id);
                }
                None
            }
            proto::CMD_MINIMIZE_WINDOW => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] MINIMIZE_WINDOW rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                self.minimize_window(window_id);
                None
            }
            proto::CMD_GLASS_POLICY => {
                self.compositor.request_glass_policy(cmd[1], cmd[2]);
                None
            }
            proto::CMD_SET_GLASS => {
                if self.owns_window(cmd[2], cmd[1]) {
                    if let Some(win) = self.windows.iter_mut().find(|win| win.id == cmd[1]) {
                        win.surface = self.compositor.request_glass(win.layer_id, cmd[3], cmd[4]);
                    }
                }
                None
            }
            proto::CMD_SET_BLUR_BEHIND => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                let radius = cmd[3];
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] SET_BLUR_BEHIND rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                    let layer_id = self.windows[idx].layer_id;
                    if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
                        layer.blur_behind = radius > 0;
                        layer.blur_radius = radius;
                        layer.blur_cache = None;
                        let bounds = layer.damage_bounds();
                        self.compositor.add_damage(bounds);
                    }
                }
                None
            }
            proto::CMD_DRAG_BEGIN => {
                let source_window_id = cmd[1];
                let format = cmd[2];
                let payload_shm_id = cmd[3];
                let packed = cmd[4];
                let payload_len = packed >> 8;
                let allowed_effects = packed & 0xFF;
                // Look up the legitimate source TID from the window record;
                // we don't trust caller-supplied TIDs.
                let source_tid = self
                    .windows
                    .iter()
                    .find(|w| w.id == source_window_id)
                    .map(|w| w.owner_tid)
                    .unwrap_or(0);
                if source_tid != 0 {
                    self.drag_begin(
                        source_tid,
                        source_window_id,
                        format,
                        payload_shm_id,
                        payload_len,
                        allowed_effects,
                    );
                }
                None
            }
            proto::CMD_DRAG_ACCEPT => {
                let target_window_id = cmd[1];
                let requested_effects = cmd[2];
                self.drag_accept(target_window_id, requested_effects);
                None
            }
            proto::CMD_DRAG_REJECT => {
                let target_window_id = cmd[1];
                self.drag_reject(target_window_id);
                None
            }
            proto::CMD_DRAG_CANCEL => {
                let source_window_id = cmd[1];
                let source_tid = self
                    .windows
                    .iter()
                    .find(|w| w.id == source_window_id)
                    .map(|w| w.owner_tid)
                    .unwrap_or(0);
                if source_tid != 0 {
                    self.drag_cancel(source_tid, source_window_id);
                }
                None
            }
            proto::CMD_DRAG_SET_IMAGE => {
                let source_window_id = cmd[1];
                let shm_id = cmd[2];
                let packed_size = cmd[3];
                let packed_hot = cmd[4];
                let w = packed_size >> 16;
                let h = packed_size & 0xFFFF;
                let hot_x = (packed_hot >> 16) as i32;
                let hot_y = (packed_hot & 0xFFFF) as i32;
                let source_tid = self
                    .windows
                    .iter()
                    .find(|w| w.id == source_window_id)
                    .map(|w| w.owner_tid)
                    .unwrap_or(0);
                if source_tid != 0 && shm_id != 0 {
                    self.drag_set_image(source_tid, source_window_id, shm_id, w, h, hot_x, hot_y);
                }
                None
            }
            proto::CMD_SET_CURSOR => {
                if self.focused_window != Some(cmd[1]) {
                    return None;
                }
                let shape = match cmd[2] {
                    1 => super::cursors::CursorShape::ResizeEW,
                    2 => super::cursors::CursorShape::ResizeNS,
                    3 => super::cursors::CursorShape::ResizeNWSE,
                    4 => super::cursors::CursorShape::ResizeNESW,
                    5 => super::cursors::CursorShape::Move,
                    6 => super::cursors::CursorShape::DragCopy,
                    7 => super::cursors::CursorShape::DragLink,
                    8 => super::cursors::CursorShape::DragNoDrop,
                    0xFE => super::cursors::CursorShape::Transparent,
                    0xFF => super::cursors::CursorShape::Hidden,
                    _ => super::cursors::CursorShape::Arrow,
                };
                // Track app-requested override so apply_mouse_move's
                // auto-cursor logic doesn't reset it on every motion event.
                // Arrow clears the override (app is back to default).
                self.app_cursor = if matches!(shape, super::cursors::CursorShape::Arrow) {
                    None
                } else {
                    Some(shape)
                };
                self.set_cursor_shape(shape);
                None
            }
            proto::CMD_CREATE_VRAM_WINDOW => {
                let app_tid = cmd[1];
                let wh = cmd[2];
                let width = wh >> 16;
                let height = wh & 0xFFFF;
                let xy = cmd[3];
                let raw_x = (xy >> 16) as u16;
                let raw_y = (xy & 0xFFFF) as u16;
                let flags = cmd[4];

                if !self.validate_window_surface(width, height, flags) {
                    return None;
                }

                // Try to allocate VRAM and create the window
                if let Some(result) =
                    self.create_vram_window(app_tid, width, height, flags, raw_x, raw_y)
                {
                    let target = self.get_ipc_target_for_tid(app_tid);
                    Some((target, result))
                } else {
                    // VRAM allocation failed — tell app to fall back to SHM
                    let target = self.get_ipc_target_for_tid(app_tid);
                    Some((target, [proto::RESP_VRAM_WINDOW_FAILED, 0, 0, app_tid, 0]))
                }
            }
            proto::CMD_SET_CLIPBOARD => {
                let shm_id = cmd[1];
                let len = cmd[2] as usize;
                let format = cmd[3];
                // Format 2 = HTML companion of the current text (up to 16 MiB).
                let is_html = format == proto::CLIPBOARD_FORMAT_HTML;
                let max = if is_html { 16 * 1024 * 1024 } else { 65536 };
                if shm_id == 0 || len == 0 || len > max {
                    anyos_std::println!("[clipboard] SET rejected: shm={} len={}", shm_id, len);
                    return None;
                }
                let shm_addr = anyos_std::ipc::shm_map(shm_id);
                if shm_addr == 0 {
                    anyos_std::println!("[clipboard] SET shm_map failed for shm_id={}", shm_id);
                    return None;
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
                None
            }
            proto::CMD_GET_CLIPBOARD => {
                // cmd[1] is ignored (legacy: was app-created shm_id, now unused)
                let _legacy_shm = cmd[1];
                let capacity = cmd[2] as usize;
                let requester_tid = cmd[3];
                let want_html = cmd[4] == proto::CLIPBOARD_FORMAT_HTML;
                let target = self.get_ipc_target_for_tid(requester_tid);

                let (src_ptr, src_len, src_format) = if want_html {
                    (self.clipboard_html.as_ptr(), self.clipboard_html.len(), proto::CLIPBOARD_FORMAT_HTML)
                } else {
                    (self.clipboard_data.as_ptr(), self.clipboard_data.len(), self.clipboard_format)
                };
                let copy_len = src_len.min(if capacity > 0 { capacity } else { 65536 });
                if copy_len == 0 {
                    return Some((
                        target,
                        [
                            proto::RESP_CLIPBOARD_DATA,
                            0,
                            0,
                            src_format,
                            requester_tid,
                        ],
                    ));
                }

                // Ensure compositor-owned clipboard SHM is large enough.
                let needed = copy_len as u32;
                if self.clipboard_shm_id == 0 || needed > self.clipboard_shm_cap {
                    // (Re)allocate: free old block if any.
                    if self.clipboard_shm_id != 0 {
                        anyos_std::ipc::shm_unmap(self.clipboard_shm_id);
                        anyos_std::ipc::shm_destroy(self.clipboard_shm_id);
                    }
                    let alloc_cap = needed.max(4096); // minimum 4 KiB
                    let id = anyos_std::ipc::shm_create(alloc_cap);
                    if id == 0 {
                        self.clipboard_shm_id = 0;
                        self.clipboard_shm_addr = 0;
                        self.clipboard_shm_cap = 0;
                        return Some((
                            target,
                            [proto::RESP_CLIPBOARD_DATA, 0, 0, 0, requester_tid],
                        ));
                    }
                    let addr = anyos_std::ipc::shm_map(id);
                    if addr == 0 {
                        anyos_std::ipc::shm_destroy(id);
                        self.clipboard_shm_id = 0;
                        self.clipboard_shm_addr = 0;
                        self.clipboard_shm_cap = 0;
                        return Some((
                            target,
                            [proto::RESP_CLIPBOARD_DATA, 0, 0, 0, requester_tid],
                        ));
                    }
                    self.clipboard_shm_id = id;
                    self.clipboard_shm_addr = addr;
                    self.clipboard_shm_cap = alloc_cap;
                }

                // Copy clipboard data into compositor-owned SHM.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        src_ptr,
                        self.clipboard_shm_addr as *mut u8,
                        copy_len,
                    );
                }
                // The companion reports its full length so the client can
                // size a buffer; text keeps the historical capped length.
                let reported = if want_html { src_len as u32 } else { copy_len as u32 };
                Some((
                    target,
                    [
                        proto::RESP_CLIPBOARD_DATA,
                        self.clipboard_shm_id,
                        reported,
                        src_format,
                        requester_tid,
                    ],
                ))
            }
            proto::CMD_SET_WALLPAPER => {
                let shm_id = cmd[1];
                if shm_id == 0 {
                    anyos_std::println!("[ipc] SET_WALLPAPER rejected: shm_id=0");
                    return None;
                }
                let shm_addr = anyos_std::ipc::shm_map(shm_id);
                if shm_addr == 0 {
                    anyos_std::println!("[ipc] SET_WALLPAPER shm_map failed for shm_id={}", shm_id);
                    return None;
                }
                let data = unsafe { core::slice::from_raw_parts(shm_addr as *const u8, 256) };
                let path_len = data.iter().position(|&b| b == 0).unwrap_or(256);
                if path_len < self.wallpaper_path.len() {
                    if let Ok(path) = core::str::from_utf8(&data[..path_len]) {
                        if path.starts_with('/') && self.load_wallpaper(path) {
                            self.wallpaper_path[..path_len].copy_from_slice(path.as_bytes());
                            self.wallpaper_path_len = path_len;
                            self.wallpaper_to_save = Some(alloc::string::String::from(path));
                            self.compositor.damage_all();
                        }
                    }
                }
                anyos_std::ipc::shm_unmap(shm_id);
                None
            }
            proto::CMD_SHOW_NOTIFICATION => {
                // Handled by notifyd daemon (subscribes to compositor channel directly)
                None
            }
            proto::CMD_DISMISS_NOTIFICATION => {
                // Handled by notifyd daemon
                None
            }
            proto::CMD_GET_WINDOW_POS => {
                let window_id = cmd[1];
                let requester_tid = cmd[2];
                if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                    let win = &self.windows[idx];
                    let content_x = win.x;
                    let content_y = if win.is_borderless() {
                        win.y
                    } else {
                        win.y + title_bar_height() as i32
                    };
                    let target = self.get_ipc_target_for_tid(requester_tid);
                    Some((
                        target,
                        [
                            proto::RESP_WINDOW_POS,
                            window_id,
                            content_x as u32,
                            content_y as u32,
                            requester_tid,
                        ],
                    ))
                } else {
                    let target = self.get_ipc_target_for_tid(requester_tid);
                    Some((
                        target,
                        [proto::RESP_WINDOW_POS, window_id, 0, 0, requester_tid],
                    ))
                }
            }
            proto::CMD_INJECT_KEY => {
                // vncd: relay keyboard input from VNC client into the focused window.
                // [CMD, scancode, char_val, is_down (1/0), modifiers]
                let scancode = cmd[1];
                let char_val = cmd[2];
                let is_down = cmd[3] != 0;
                let mods = cmd[4];
                self.inject_key_event(scancode, char_val, mods, is_down);
                None
            }
            proto::CMD_INJECT_POINTER => {
                // Relay pointer input from a privileged source (vncd / vdagent).
                // [CMD, x, y, buttons_mask, virtual_desktop_flag]
                //
                // virtual_desktop_flag = 0 (vncd legacy): x/y are scoped to the
                //   primary output; the legacy multi-monitor edge-guard applies.
                // virtual_desktop_flag = 1 (vdagent SPICE multi-monitor): x/y
                //   are already in the *virtual desktop* coordinate space (i.e.
                //   the SPICE display_id offset has been added in the agent).
                //   Bypasses the edge-guard so clicks on a secondary SPICE
                //   display reach that output instead of being snapped back
                //   to output 0.
                let x = cmd[1] as i32;
                let y = cmd[2] as i32;
                let buttons = cmd[3] as u8;
                let is_virtual = cmd[4] != 0;
                if is_virtual {
                    self.inject_pointer_event_virtual(x, y, buttons);
                } else {
                    self.inject_pointer_event(x, y, buttons);
                }
                None
            }
            proto::CMD_SET_MODAL_OWNER => {
                let modal_id = cmd[1];
                let owner_id = cmd[2];
                let owner_tid = cmd[3];
                if !self.owns_window(owner_tid, modal_id)
                    || (owner_id != 0 && !self.owns_window(owner_tid, owner_id))
                {
                    anyos_std::println!(
                        "[ipc] SET_MODAL_OWNER rejected: tid={} modal={} owner={}",
                        owner_tid,
                        modal_id,
                        owner_id
                    );
                    return None;
                }
                if let Some(idx) = self.windows.iter().position(|w| w.id == modal_id) {
                    self.windows[idx].modal_owner = owner_id;
                    self.windows[idx].owner_usable = cmd[4] & proto::OWNER_USABLE != 0;
                    if owner_id != 0 && self.windows[idx].owner_usable {
                        self.center_over(idx, owner_id);
                    }
                    // The key of the slot belongs to program windows.
                    if owner_id != 0 && self.windows[idx].shortcut_slot != 0 {
                        self.release_fkey_slot(modal_id);
                        self.render_titlebar(modal_id);
                    }
                    // The dialog moves directly above its owner.
                    self.raise_with_dialogs(modal_id);
                    self.ensure_top_layers();
                    // The owner opened after its dialog and took the keyboard.
                    if owner_id != 0 && self.focused_window == Some(owner_id) {
                        self.focus_window(modal_id);
                    }
                }
                None
            }

            // ── Fullscreen Commands ──────────────────────────────────────────
            proto::CMD_SET_FULLSCREEN_CAP => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                let auto_enter = cmd[3] & 1 != 0;
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] SET_FULLSCREEN_CAP rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                    self.windows[idx].fullscreen_capable = true;
                    self.windows[idx].keeps_escape = cmd[3] & 2 != 0;
                    self.windows[idx].flags |= WIN_FLAG_FULLSCREEN_CAPABLE;
                    if auto_enter && self.fullscreen_window.is_none() {
                        if let Some(resp) = self.enter_fullscreen(window_id, false) {
                            // Push as a window event so libanyui receives it as EVT_FULLSCREEN_ENTER
                            // resp = [RESP, win_id, (sw<<16)|sh, stride, fb_ptr]
                            self.push_event(
                                window_id,
                                [
                                    EVENT_FULLSCREEN_ENTER,
                                    resp[2], // (sw<<16)|sh
                                    resp[3], // stride
                                    resp[4], // fb_ptr
                                    0,
                                ],
                            );
                        }
                    }
                }
                None
            }
            proto::CMD_REQUEST_FULLSCREEN => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                let want_direct_fb = cmd[3] != 0;
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] REQUEST_FULLSCREEN rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
                    if !self.windows[idx].fullscreen_capable {
                        return None;
                    }
                    if let Some(resp) = self.enter_fullscreen(window_id, want_direct_fb) {
                        self.push_event(
                            window_id,
                            [
                                EVENT_FULLSCREEN_ENTER,
                                resp[2], // (sw<<16)|sh
                                resp[3], // stride
                                resp[4], // fb_ptr
                                0,
                            ],
                        );
                    }
                }
                None
            }
            proto::CMD_EXIT_FULLSCREEN => {
                let window_id = cmd[1];
                let owner_tid = cmd[2];
                if !self.owns_window(owner_tid, window_id) {
                    anyos_std::println!(
                        "[ipc] EXIT_FULLSCREEN rejected: tid={} win={}",
                        owner_tid,
                        window_id
                    );
                    return None;
                }
                if self.fullscreen_window == Some(window_id) {
                    let tid = self
                        .windows
                        .iter()
                        .find(|w| w.id == window_id)
                        .map(|w| w.owner_tid)
                        .unwrap_or(0);
                    self.exit_fullscreen();
                    let target = self.get_ipc_target_for_tid(tid);
                    Some((target, [proto::RESP_FULLSCREEN_EXITED, window_id, 0, 0, 0]))
                } else {
                    None
                }
            }
            proto::CMD_GET_CURSOR_POS => {
                let target = AppIpcTarget {
                    channel_id: cmd[2],
                    sub_id: cmd[1],
                };
                Some((
                    Some(target),
                    [
                        proto::EVT_CURSOR_POS,
                        self.mouse_x as u32,
                        self.mouse_y as u32,
                        0,
                        0,
                    ],
                ))
            }
            proto::CMD_FLUSH_DISPLAY => {
                // App has direct FB access and wants the GPU to refresh a region.
                // queue_gpu_update() enqueues a GPU_UPDATE command.
                // prepare_flush() issues sfence for any prior VRAM writes.
                // The command is submitted outside the lock by the management
                // thread via drain_gpu_cmds() + submit_cmds() — this prevents
                // ipc::gpu_command() from blocking while the spinlock is held.
                let x = cmd[1];
                let y = cmd[2];
                let w = cmd[3];
                let h = cmd[4];
                if w > 0 && h > 0 {
                    self.compositor.queue_gpu_update(x, y, w, h);
                    self.compositor.prepare_flush();
                }
                None
            }
            _ => None,
        }
    }

    // ── Pre-mapped IPC Handlers ────────────────────────────────────────

    /// Handle CMD_CREATE_WINDOW with a pre-mapped SHM address.
    pub fn handle_create_window_pre_mapped(
        &mut self,
        cmd: &[u32; 5],
        shm_addr: usize,
    ) -> Option<(Option<AppIpcTarget>, [u32; 5])> {
        let app_tid = cmd[1];
        let wh = cmd[2];
        let width = wh >> 16;
        let height = wh & 0xFFFF;
        let xy = cmd[3];
        let raw_x = (xy >> 16) as u16;
        let raw_y = (xy & 0xFFFF) as u16;
        let shm_id_and_flags = cmd[4];
        let shm_id = shm_id_and_flags >> 16;
        let flags = shm_id_and_flags & 0xFFFF;

        if shm_id == 0 || shm_addr == 0 || !self.validate_window_surface(width, height, flags) {
            return None;
        }

        let win_id = self.create_ipc_window(
            app_tid,
            width,
            height,
            flags,
            shm_id,
            shm_addr as *mut u32,
            raw_x,
            raw_y,
        );

        let target = self.get_ipc_target_for_tid(app_tid);
        Some((
            target,
            [proto::RESP_WINDOW_CREATED, win_id, shm_id, app_tid, 0],
        ))
    }

    // ── Fullscreen Implementation ──────────────────────────────────────

    /// Enter fullscreen mode for a window.
    /// Saves current bounds, sets window to screen size (borderless), hides menubar.
    /// Returns the RESP_FULLSCREEN_ENTERED response payload if successful.
    pub fn enter_fullscreen(&mut self, window_id: u32, _want_direct_fb: bool) -> Option<[u32; 5]> {
        // Already in fullscreen?
        if self.fullscreen_window.is_some() {
            return None;
        }

        let idx = self.windows.iter().position(|w| w.id == window_id)?;

        let sw = self.screen_width;
        let sh = self.screen_height;
        if self.focused_window != Some(window_id)
            || !self.validate_window_surface(sw, sh, self.windows[idx].flags | WIN_FLAG_BORDERLESS)
            || self.windows[idx].minimized_at.is_some()
            || self.windows[idx].shm_ptr.is_null()
        {
            return None;
        }
        self.finish_motion();

        // Save current bounds and flags
        let win = &mut self.windows[idx];
        win.saved_bounds_fs = Some((win.x, win.y, win.content_width, win.content_height));
        win.saved_flags_fs = win.flags;
        win.fullscreen = true;

        // Make borderless for fullscreen
        win.flags |= WIN_FLAG_BORDERLESS;

        // Set to screen size at position (0, 0)
        let layer_id = win.layer_id;
        win.x = 0;
        win.y = 0;
        win.content_width = sw;
        win.content_height = sh;

        // Resize layer to full screen
        self.compositor.move_layer(layer_id, 0, 0);
        self.compositor.resize_layer(layer_id, sw, sh);

        // Mark as the fullscreen window
        self.fullscreen_window = Some(window_id);

        self.apply_menubar_layer_visibility();

        // A shared surface is tightly packed. The physical display's pitch
        // may include padding. Pointer capture remains an explicit app choice.
        let stride = sw;

        // Damage entire screen for full recomposition
        self.compositor.damage_all();

        Some([
            proto::RESP_FULLSCREEN_ENTERED,
            window_id,
            (sw << 16) | (sh & 0xFFFF),
            stride,
            0, // fb_ptr = 0 → SHM compositing
        ])
    }

    /// Exit fullscreen mode, restoring the previous window state.
    pub fn exit_fullscreen(&mut self) {
        let window_id = match self.fullscreen_window.take() {
            Some(id) => id,
            None => return,
        };

        if let Some(idx) = self.windows.iter().position(|w| w.id == window_id) {
            let win = &mut self.windows[idx];

            win.fullscreen = false;

            // Restore saved bounds
            if let Some((sx, sy, sw, sh)) = win.saved_bounds_fs.take() {
                win.x = sx;
                win.y = sy;
                win.content_width = sw;
                win.content_height = sh;

                // Restore original flags (borderless state etc.)
                win.flags = win.saved_flags_fs;

                let layer_id = win.layer_id;
                let full_h = win.full_height();
                self.compositor.move_layer(layer_id, sx, sy);
                self.compositor.resize_layer(layer_id, sw, full_h);
            }

            // Re-render window chrome (title bar) if not borderless
            self.render_window(window_id);
        }

        self.apply_menubar_layer_visibility();

        self.app_cursor = None;
        // Restore cursor and clamp mouse position back to screen bounds
        self.set_cursor_shape(super::cursors::CursorShape::Arrow);
        self.mouse_x = self.mouse_x.clamp(0, self.screen_width as i32 - 1);
        self.mouse_y = self.mouse_y.clamp(0, self.screen_height as i32 - 1);
        self.compositor.move_hw_cursor(self.mouse_x, self.mouse_y);

        // Damage entire screen for full recomposition
        self.compositor.damage_all();
    }

    /// Return the mapping to release after dropping the desktop lock. A
    /// rejected resize must also retire its pre-mapped surface. Duplicate
    /// mappings refer to the same virtual address in this process.
    pub fn handle_resize_shm_pre_mapped(
        &mut self,
        cmd: &[u32; 5],
        new_shm_addr: usize,
    ) -> Option<u32> {
        let [_, window_id, new_shm_id, new_w, new_h] = *cmd;
        if new_shm_id == 0 || new_shm_addr == 0
            || self.windows.iter().any(|w| w.shm_id == new_shm_id)
        {
            return None;
        }
        let Some(idx) = self.windows.iter().position(|w| w.id == window_id) else {
            return Some(new_shm_id);
        };
        if !self.validate_window_surface(new_w, new_h, self.windows[idx].flags) {
            return Some(new_shm_id);
        }
        let win = &mut self.windows[idx];
        let before = Rect::new(win.x, win.y, win.content_width, win.full_height());
        let old_shm_id = win.shm_id;
        win.shm_id = new_shm_id;
        win.shm_ptr = new_shm_addr as *mut u32;
        win.shm_width = new_w;
        win.shm_height = new_h;
        win.content_width = new_w;
        win.content_height = new_h;
        self.compositor.resize_layer(win.layer_id, new_w, win.full_height());
        // resize_layer preserves the last completed frame. The replacement
        // mapping is still empty until the client sends CMD_PRESENT. Reading
        // it now blanks the content and acknowledges a frame never sent.
        self.render_titlebar(window_id);
        self.fit_after_growth(idx, before);
        self.fit_after_scale(idx);
        (old_shm_id != 0 && !self.windows.iter().any(|w| w.shm_id == old_shm_id))
            .then_some(old_shm_id)
    }
}
