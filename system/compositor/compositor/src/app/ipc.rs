//! Compositor IPC command handling.

use anyos_std::ipc;

use anyos_std::Vec;

use crate::config;
use crate::desktop::{self, AppIpcTarget};
use crate::ipc_protocol;
use crate::render::{acquire_lock, desktop_ref, release_lock, signal_render};

/// Apply a palette without writing preferences during login or logout.
pub(super) fn apply_theme(new_theme: u32) {
    let old_theme = unsafe { core::ptr::read_volatile(0x0400_000C as *const u32) };
    if new_theme == old_theme {
        return;
    }
    desktop::set_theme(new_theme);
    acquire_lock();
    unsafe { desktop_ref() }.on_theme_change();
    release_lock();
    emit_to_registered_apps(&[ipc_protocol::EVT_THEME_CHANGED, new_theme, old_theme, 0, 0]);
    signal_render();
}

pub(crate) fn emit_to_target(target: AppIpcTarget, event: &[u32; 5]) {
    ipc::evt_chan_emit_to(target.channel_id, target.sub_id, event);
}

pub(crate) fn emit_to_registered_apps(event: &[u32; 5]) {
    let targets = {
        acquire_lock();
        let desktop = unsafe { desktop_ref() };
        let mut out = Vec::with_capacity(desktop.app_subs.len());
        for &(_, target) in &desktop.app_subs {
            out.push(target);
        }
        release_lock();
        out
    };
    for target in targets {
        emit_to_target(target, event);
    }
}

/// Keep the exported scale and scaled desktop geometry in sync under
/// the render lock. Only notify clients after releasing that lock.
pub(super) fn update_scale(requested: u32) -> Option<[u32; 5]> {
    if !(100..=300).contains(&requested) {
        return None;
    }
    let old = desktop::theme::read_scale_factor();
    let scale = ((requested + 12) / 25) * 25;
    if old == scale {
        return None;
    }
    super::bootstrap::RETRY_SCALE.store(false, core::sync::atomic::Ordering::Release);
    desktop::theme::set_scale_factor(scale);
    Some([ipc_protocol::EVT_SCALE_CHANGED, scale, old, 0, 0])
}

/// Apply a scale without writing preferences during login.
pub(super) fn apply_scale(requested: u32, expected: Option<u32>) -> Option<u32> {
    acquire_lock();
    let event = if expected.is_some_and(|old| old != desktop::theme::read_scale_factor()) {
        None
    } else {
        update_scale(requested)
    };
    if event.is_some() {
        unsafe { desktop_ref() }.handle_scale_change();
    }
    release_lock();
    let event = event?;
    emit_to_registered_apps(&event);
    signal_render();
    Some(event[1])
}

pub(crate) fn handle_ipc_commands(
    compositor_channel: u32,
    compositor_sub: u32,
    ipc_buf: &mut [u32; 5],
) -> bool {
    let mut ipc_gpu_cmds = Vec::new();
    let mut cmds = [[0u32; 5]; 64];
    let mut cmd_count = 0usize;
    for i in 0..cmds.len() {
        if !ipc::evt_chan_poll(compositor_channel, compositor_sub, ipc_buf) {
            break;
        }
        cmds[i] = *ipc_buf;
        cmd_count += 1;
    }
    if cmd_count == 0 {
        return false;
    }

    let mut responses: Vec<(Option<AppIpcTarget>, [u32; 5])> = Vec::new();

    let mut i = 0;
    while i < cmd_count {
        let cmd = cmds[i];
        let command = ipc_protocol::command(&cmd);
        if !(0x1000..0x2000).contains(&command) {
            i += 1;
            continue;
        }

        match command {
            ipc_protocol::CMD_CREATE_WINDOW => {
                let app_tid = cmd[1];
                let wh = cmd[2];
                let width = wh >> 16;
                let height = wh & 0xFFFF;
                let xy = cmd[3];
                let raw_x = (xy >> 16) as u16;
                let raw_y = (xy & 0xFFFF) as u16;
                let shm_id = cmd[4];
                let flags = cmd[0] >> 16;

                let valid = {
                    acquire_lock();
                    let desktop = unsafe { desktop_ref() };
                    let ok = shm_id != 0 && desktop.validate_window_surface(width, height, flags);
                    release_lock();
                    ok
                };

                if valid {
                    let shm_addr = ipc::shm_map(shm_id);
                    if shm_addr != 0 {
                        let borderless = flags & desktop::WIN_FLAG_BORDERLESS != 0;
                        let full_h = if borderless {
                            height
                        } else {
                            height + desktop::title_bar_height()
                        };

                        let mut pre_pixels = alloc::vec![0u32; (width * full_h) as usize];

                        if !borderless {
                            desktop::pre_render_chrome_ex(
                                &mut pre_pixels,
                                width,
                                full_h,
                                "Window",
                                true,
                                flags,
                            );
                            crate::desktop::window::copy_shm_to_pixels(
                                &mut pre_pixels,
                                width,
                                desktop::title_bar_height(),
                                shm_addr as *const u32,
                                width,
                                height,
                            );
                        }

                        acquire_lock();
                        let desktop = unsafe { desktop_ref() };
                        let win_id = desktop.create_ipc_window_fast(
                            app_tid,
                            width,
                            height,
                            flags,
                            shm_id,
                            shm_addr as *mut u32,
                            pre_pixels,
                            raw_x,
                            raw_y,
                        );
                        let target = desktop.get_ipc_target_for_tid(app_tid);
                        release_lock();

                        responses.push((
                            target,
                            [
                                ipc_protocol::RESP_WINDOW_CREATED,
                                win_id,
                                shm_id,
                                app_tid,
                                0,
                            ],
                        ));
                    }
                }
                i += 1;
            }
            ipc_protocol::CMD_RESIZE_SHM => {
                let new_shm_id = cmd[2];
                let shm_addr = if new_shm_id > 0 {
                    ipc::shm_map(new_shm_id)
                } else {
                    0
                };
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                let retired = desktop.handle_resize_shm_pre_mapped(&cmd, shm_addr as usize);
                release_lock();
                // Unmapping may require waiting for a remote TLB flush.
                // Neither the render thread nor input should be blocked by it.
                if let Some(shm_id) = retired {
                    ipc::shm_unmap(shm_id);
                }
                i += 1;
            }
            ipc_protocol::CMD_REFRESH_INPUT => {
                config::refresh_input_settings();
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                desktop.compositor.glass.refresh_ui_hints();
                desktop.refresh_cursor_size();
                release_lock();
                signal_render();
                i += 1;
            }
            ipc_protocol::CMD_REFRESH_LANGUAGE => {
                let lang = libconf_schema::profile("compositor").read_string("language");
                super::management::apply_language(lang.as_deref());
                signal_render();
                i += 1;
            }
            ipc_protocol::CMD_REFRESH_GRAPHICS_CARD => {
                super::management::apply_graphics_card();
                i += 1;
            }
            ipc_protocol::CMD_REFRESH_MOTION => {
                let mode = libconf_schema::profile("compositor")
                    .read_i64("motion_mode").unwrap_or(0).clamp(0, 2) as u32;
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                desktop.frame_budget.set_mode(mode);
                desktop.compositor.glass.set_motion(desktop.frame_budget.controls_enabled());
                release_lock();
                signal_render();
                i += 1;
            }
            ipc_protocol::CMD_SET_FONT_SMOOTHING => {
                let new_mode = cmd[1].min(2);
                let old_mode = desktop::theme::read_font_smoothing();
                if new_mode != old_mode {
                    desktop::set_font_smoothing(new_mode);
                    config::save_font_smoothing(new_mode);
                    emit_to_registered_apps(&[
                        ipc_protocol::EVT_FONT_SMOOTHING_CHANGED,
                        new_mode,
                        0,
                        0,
                        0,
                    ]);
                    acquire_lock();
                    let desktop = unsafe { desktop_ref() };
                    desktop.compositor.damage_all();
                    release_lock();
                    signal_render();
                }
                i += 1;
            }
            ipc_protocol::CMD_SET_THEME => {
                let new_theme = cmd[1].min(1);
                apply_theme(new_theme);
                config::save_theme(new_theme);
                i += 1;
            }
            ipc_protocol::CMD_SET_SCALE => {
                // An explicit choice also wins when it matches the boot default.
                if (100..=300).contains(&cmd[1]) {
                    super::bootstrap::RETRY_SCALE.store(false, core::sync::atomic::Ordering::Release);
                }
                if let Some(scale) = apply_scale(cmd[1], None) {
                    config::save_scale_factor(scale);
                }
                i += 1;
            }
            ipc_protocol::CMD_RELOAD_SHORTCUTS => {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                desktop.shortcuts = config::read_shortcuts();
                release_lock();
                i += 1;
            }
            ipc_protocol::CMD_LIST_WINDOW_TIDS => {
                let requester_tid = cmd[1];
                let mut tids: Vec<u32> = Vec::new();
                {
                    acquire_lock();
                    let desktop = unsafe { desktop_ref() };
                    for win in &desktop.windows {
                        if win.listed_in_dock() && !tids.contains(&win.owner_tid) {
                            tids.push(win.owner_tid);
                        }
                    }
                    release_lock();
                }
                let target = {
                    acquire_lock();
                    let desktop = unsafe { desktop_ref() };
                    let t = desktop.get_ipc_target_for_tid(requester_tid);
                    release_lock();
                    t
                };
                for &tid in &tids {
                    let entry = [ipc_protocol::EVT_WINDOW_LIST_ENTRY, tid, 0, 0, 0];
                    if let Some(target) = target {
                        emit_to_target(target, &entry);
                    }
                }
                let end = [
                    ipc_protocol::EVT_WINDOW_LIST_END,
                    tids.len() as u32,
                    0,
                    0,
                    0,
                ];
                if let Some(target) = target {
                    emit_to_target(target, &end);
                }
                i += 1;
            }
            _ => {
                acquire_lock();
                let desktop = unsafe { desktop_ref() };
                while i < cmd_count {
                    let c = cmds[i];
                    let command = ipc_protocol::command(&c);
                    if !(0x1000..0x2000).contains(&command) {
                        i += 1;
                        continue;
                    }
                    match command {
                        ipc_protocol::CMD_CREATE_WINDOW
                        | ipc_protocol::CMD_RESIZE_SHM
                        | ipc_protocol::CMD_LIST_WINDOW_TIDS
                        | ipc_protocol::CMD_SET_THEME
                        | ipc_protocol::CMD_REFRESH_INPUT
                        | ipc_protocol::CMD_REFRESH_MOTION
                        | ipc_protocol::CMD_REFRESH_GRAPHICS_CARD
                        | ipc_protocol::CMD_REFRESH_LANGUAGE
                        | ipc_protocol::CMD_SET_FONT_SMOOTHING
                        | ipc_protocol::CMD_SET_SCALE => break,
                        _ => {}
                    }
                    if let Some(resp) = desktop.run_command(&c) {
                        responses.push(resp);
                    }
                    i += 1;
                }
                desktop.compositor.drain_gpu_cmds(&mut ipc_gpu_cmds);
                release_lock();
                crate::compositor::Compositor::submit_cmds(&ipc_gpu_cmds);
            }
        }
    }

    for (target_sub, response) in &responses {
        if let Some(target) = target_sub {
            emit_to_target(*target, response);
        }

        let (tid, id, created) = match response[0] {
            ipc_protocol::RESP_WINDOW_CREATED => (response[3], response[1], true),
            ipc_protocol::RESP_WINDOW_DESTROYED => (response[2], response[1], false),
            ipc_protocol::CMD_SET_TASK_VISIBILITY => (response[1], response[2], false),
            _ => continue,
        };
        // Account for show/hide commands received in the same IPC batch.
        // Destroying the last listed window must remove its Dock entry even
        // when an unlisted utility surface still belongs to the same process.
        acquire_lock();
        let desktop = unsafe { desktop_ref() };
        let mut listed = desktop.windows.iter().filter(|w| w.owner_tid == tid && w.listed_in_dock());
        let remaining = listed.next().map(|w| w.id);
        let announced = remaining == Some(id) || listed.any(|w| w.id == id);
        release_lock();
        if announced {
            emit_to_registered_apps(&[ipc_protocol::EVT_WINDOW_OPENED, tid, id, 0, 0]);
        } else if !created && remaining.is_none() {
            emit_to_registered_apps(&[ipc_protocol::EVT_WINDOW_CLOSED, tid, 0, 0, 0]);
        }
    }
    true
}
