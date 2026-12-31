//! Windows of programs: created from their shared memory, and what they present.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use crate::compositor::{Rect, corners};
use crate::desktop::Desktop;
use crate::desktop::window::{
    EVENT_RESIZE, WIN_FLAG_BORDERLESS, WIN_FLAG_DESKTOP, WIN_FLAG_DPI_AWARE, WIN_FLAG_NO_ACTIVATE,
    WIN_FLAG_SCALE_CONTENT, WIN_FLAG_SHADOW, WindowInfo, title_bar_height,
};

impl Desktop {
    /// Create a window backed by a shared memory region.
    /// `raw_x` / `raw_y`: pixel coordinates, or `CW_USEDEFAULT` (0xFFFF) for auto-placement.
    pub fn create_ipc_window(
        &mut self,
        app_tid: u32,
        content_w: u32,
        content_h: u32,
        flags: u32,
        shm_id: u32,
        shm_ptr: *mut u32,
        raw_x: u16,
        raw_y: u16,
    ) -> u32 {
        let id = self.next_window_id;
        self.next_window_id += 1;

        let borderless = flags & WIN_FLAG_BORDERLESS != 0;
        let full_h = if borderless {
            content_h
        } else {
            content_h + title_bar_height()
        };

        let (x, y, startup_resize) = self.initial_window_bounds(app_tid, raw_x, raw_y, content_w, full_h, flags);

        let layer_id = self.compositor.add_layer(x, y, content_w, full_h, false);

        let force_shadow = flags & WIN_FLAG_SHADOW != 0;
        if !borderless || force_shadow {
            if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
                layer.rounded_frame = !borderless;
                layer.has_shadow = true;
            }
        }

        // DPI-aware windows render at physical resolution — no compositor upscaling.
        if flags & WIN_FLAG_DPI_AWARE != 0 {
            if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
                layer.dpi_aware = true;
            }
        }

        let win = WindowInfo {
            id,
            layer_id,
            pending_title: Vec::new(),
            commands: Vec::new(),
            command_generation: 0,
            startup_resize,
            title: String::from("Window"),
            x,
            y,
            content_width: content_w,
            content_height: content_h,
            flags,
            owner_tid: app_tid,
            events: VecDeque::with_capacity(32),
            focused: false,
            minimized_at: None,
            saved_bounds: None,
            least: (0, 0),
            maximized: false,
            shm_id,
            shm_ptr,
            shm_width: content_w,
            shm_height: content_h,
            needs_frame_ack: false,
            modal_owner: 0,
            owner_usable: false,
            disabled: false,
            embedded: None,
            surface: None,
            fullscreen: false,
            fullscreen_capable: false,
            keeps_escape: false,
            saved_bounds_fs: None,
            snapped: false,
            home: None,
            saved_flags_fs: 0,
            shortcut_slot: 0,
        };

        self.windows.push(win);
        self.hide_new_window(app_tid, id);
        self.assign_fkey_slot(id);
        self.focus_window(id);

        id
    }

    /// Create a VRAM-direct window (app renders directly to off-screen VRAM).
    /// Returns `Some([RESP_VRAM_WINDOW_CREATED, win_id, stride_pixels, tid, surface_va])`
    /// on success, or `None` if VRAM allocation fails.
    pub fn create_vram_window(
        &mut self,
        app_tid: u32,
        content_w: u32,
        content_h: u32,
        flags: u32,
        raw_x: u16,
        raw_y: u16,
    ) -> Option<[u32; 5]> {
        let (x, y) =
            self.resolve_initial_window_position(raw_x, raw_y, content_w, content_h, false);

        // VRAM windows are always borderless + opaque (no title bar chrome)
        let layer_id = self.compositor.add_vram_layer(x, y, content_w, content_h)?;

        // Get the VRAM allocation info for mapping
        let stride_pixels = self.compositor.fb_pitch / 4;
        let alloc_info = self.compositor.vram_allocator.as_ref()?.get(layer_id)?;
        let map_offset = alloc_info.offset;
        let map_size = alloc_info.size;

        // Map VRAM into the app's address space via kernel syscall.
        // Returns the user VA where the surface is mapped (e.g. 0x18000000).
        let surface_va = anyos_std::ipc::vram_map(app_tid, map_offset, map_size);
        if surface_va == 0 || surface_va == u32::MAX {
            // VRAM mapping failed — remove the layer and free allocation
            self.compositor.remove_layer(layer_id);
            return None;
        }

        let force_shadow = flags & WIN_FLAG_SHADOW != 0;
        if force_shadow {
            if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
                layer.has_shadow = true;
            }
        }

        let id = self.next_window_id;
        self.next_window_id += 1;

        let win = WindowInfo {
            id,
            layer_id,
            pending_title: Vec::new(),
            commands: Vec::new(),
            command_generation: 0,
            startup_resize: None,
            title: String::from("Window"),
            x,
            y,
            content_width: content_w,
            content_height: content_h,
            flags: flags | WIN_FLAG_BORDERLESS, // VRAM windows are always borderless
            owner_tid: app_tid,
            events: VecDeque::with_capacity(32),
            focused: false,
            minimized_at: None,
            saved_bounds: None,
            least: (0, 0),
            maximized: false,
            shm_id: 0,
            shm_ptr: core::ptr::null_mut(),
            shm_width: content_w,
            shm_height: content_h,
            needs_frame_ack: false,
            modal_owner: 0,
            owner_usable: false,
            disabled: false,
            embedded: None,
            surface: None,
            fullscreen: false,
            fullscreen_capable: false,
            keeps_escape: false,
            saved_bounds_fs: None,
            snapped: false,
            home: None,
            saved_flags_fs: 0,
            shortcut_slot: 0,
        };

        self.windows.push(win);
        self.hide_new_window(app_tid, id);
        self.assign_fkey_slot(id);
        self.focus_window(id);

        Some([
            crate::ipc_protocol::RESP_VRAM_WINDOW_CREATED,
            id,
            stride_pixels,
            app_tid,
            surface_va,
        ])
    }

    /// Create an IPC window using pre-rendered pixels (fast path).
    pub fn create_ipc_window_fast(
        &mut self,
        app_tid: u32,
        content_w: u32,
        content_h: u32,
        flags: u32,
        shm_id: u32,
        shm_ptr: *mut u32,
        pre_pixels: Vec<u32>,
        raw_x: u16,
        raw_y: u16,
    ) -> u32 {
        let id = self.next_window_id;
        self.next_window_id += 1;

        let borderless = flags & WIN_FLAG_BORDERLESS != 0;
        let full_h = if borderless {
            content_h
        } else {
            content_h + title_bar_height()
        };

        let (x, y, startup_resize) = self.initial_window_bounds(app_tid, raw_x, raw_y, content_w, full_h, flags);

        let layer_id = self
            .compositor
            .add_layer_with_pixels(x, y, content_w, full_h, false, pre_pixels);

        let force_shadow = flags & WIN_FLAG_SHADOW != 0;
        if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
            // Hide the layer until the first CMD_PRESENT arrives with real pixels.
            // This prevents a transparent / garbage frame from being composited
            // before the app has rendered anything (fixes intermittent missing dock).
            layer.visible = false;

            if !borderless || force_shadow {
                layer.rounded_frame = !borderless;
                layer.has_shadow = true;
            }

            // DPI-aware windows render at physical resolution — no compositor upscaling.
            if flags & WIN_FLAG_DPI_AWARE != 0 {
                layer.dpi_aware = true;
            }
        }

        let win = WindowInfo {
            id,
            layer_id,
            pending_title: Vec::new(),
            commands: Vec::new(),
            command_generation: 0,
            startup_resize,
            title: String::from("Window"),
            x,
            y,
            content_width: content_w,
            content_height: content_h,
            flags,
            owner_tid: app_tid,
            events: VecDeque::with_capacity(32),
            focused: false,
            minimized_at: None,
            saved_bounds: None,
            least: (0, 0),
            maximized: false,
            shm_id,
            shm_ptr,
            shm_width: content_w,
            shm_height: content_h,
            needs_frame_ack: false,
            modal_owner: 0,
            owner_usable: false,
            disabled: false,
            embedded: None,
            surface: None,
            fullscreen: false,
            fullscreen_capable: false,
            keeps_escape: false,
            saved_bounds_fs: None,
            snapped: false,
            home: None,
            saved_flags_fs: 0,
            shortcut_slot: 0,
        };

        if flags & WIN_FLAG_DESKTOP != 0 {
            self.windows.insert(0, win);
            self.compositor.above_wallpaper(layer_id, self.bg_layer_id);
        } else {
            self.windows.push(win);
            self.assign_fkey_slot(id);
            if flags & WIN_FLAG_NO_ACTIVATE == 0 {
                self.focus_window_no_render(id);
            }
        }
        self.hide_new_window(app_tid, id);
        // Emit each window event in one write. Formatting directly to stdout
        // allows concurrent kernel traces to split a field between writes.
        let event = alloc::format!(
            "compositor: create_window tid={} win={} size={}x{} flags={:#x}\n",
            app_tid, id, content_w, content_h, flags
        );
        anyos_std::fs::write(1, event.as_bytes());

        id
    }

    /// Copy SHM content into the window layer's content area.
    /// For VRAM-direct windows (shm_ptr is null), just marks the layer dirty.
    /// If `dirty_rect` is Some, only copies that region from SHM (partial present).
    pub fn present_ipc_window(
        &mut self,
        window_id: u32,
        dirty_rect: Option<crate::compositor::Rect>,
    ) {
        let win_idx = match self.windows.iter().position(|w| w.id == window_id) {
            Some(i) => i,
            None => return,
        };

        // Mark for frame ACK — render thread will send EVT_FRAME_ACK after compositing
        self.windows[win_idx].needs_frame_ack = true;
        // The client owns the SHM stride. Let its existing resize protocol
        // commit the new dimensions when it has a matching replacement buffer.
        if let Some((w, h)) = self.windows[win_idx].startup_resize.take() {
            self.push_event(window_id, [EVENT_RESIZE, w, h, 0, 0]);
        }

        let layer_id = self.windows[win_idx].layer_id;

        // Make the layer visible on its first CMD_PRESENT regardless of path.
        // The layer starts hidden (visible=false) to avoid compositing transparent
        // pixels before the app renders its first frame.  Any CMD_PRESENT call is
        // the app saying "I have real pixels" — honour that immediately so the
        // window is never stuck invisible (e.g. in verbose mode where the first
        // present_rect might be clipped to zero by a race in the dirty-rect path).
        let was_hidden = if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
            let hidden = !layer.visible;
            layer.visible = true;
            hidden
        } else {
            false
        };

        // VRAM-direct windows: no pixel copy needed, just mark dirty + damage
        if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
            if layer.is_vram {
                let bounds = layer.damage_bounds();
                self.compositor.mark_layer_dirty(layer_id);
                self.compositor.add_damage(bounds);
                return;
            }
        }

        let shm_ptr = self.windows[win_idx].shm_ptr;
        if shm_ptr.is_null() {
            // Window not ready for pixel copy, but if it just became visible
            // we still need damage so the render thread composites it.
            if was_hidden {
                if let Some(layer) = self.compositor.get_layer(layer_id) {
                    self.compositor.add_damage(layer.damage_bounds());
                }
            }
            return;
        }

        let cw = self.windows[win_idx].content_width;
        let ch = self.windows[win_idx].content_height;
        let borderless = self.windows[win_idx].is_borderless();
        let content_y = if borderless { 0 } else { title_bar_height() };
        // A borderless window with a shadow is a card. Its shadow is round.
        let rounded = borderless && self.windows[win_idx].flags & WIN_FLAG_SHADOW != 0;
        let radius = if borderless && !rounded { 0 } else { self.windows[win_idx].corner_radius() };
        let scale_content = self.windows[win_idx].flags & WIN_FLAG_SCALE_CONTENT != 0;

        let shm_w = self.windows[win_idx].shm_width;
        let shm_h = self.windows[win_idx].shm_height;
        if shm_w == 0 || shm_h == 0 {
            return;
        }

        let needs_scale = scale_content && (shm_w != cw || shm_h != ch);
        // Initial presentation needs all chrome and pixels. A scaled source
        // rectangle cannot be copied one-to-one into destination space.
        let mut dirty_rect = if was_hidden || needs_scale { None } else { dirty_rect };

        // Compute copy bounds — either the dirty rect or the full content area
        let (mut copy_x, mut copy_y, mut copy_w, mut copy_h) = if let Some(ref dr) = dirty_rect {
            let rx = (dr.x.max(0) as u32).min(shm_w);
            let ry = (dr.y.max(0) as u32).min(shm_h);
            let rw = dr
                .width
                .min(shm_w.saturating_sub(rx))
                .min(cw.saturating_sub(rx));
            let rh = dr
                .height
                .min(shm_h.saturating_sub(ry))
                .min(ch.saturating_sub(ry));
            if rw == 0 || rh == 0 {
                return;
            }
            (rx, ry, rw, rh)
        } else {
            (0, 0, shm_w.min(cw), shm_h.min(ch))
        };

        // Make the layer visible on its first CMD_PRESENT.
        // It starts hidden (visible=false) to avoid compositing transparent pixels
        // before the app has rendered its first frame.
        if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
            layer.visible = true;
        }

        if was_hidden {
            self.open_layer(win_idx);
            let event = alloc::format!(
                "compositor: first_present tid={} win={} size={}x{}\n",
                self.windows[win_idx].owner_tid,
                window_id,
                self.windows[win_idx].content_width,
                self.windows[win_idx].content_height
            );
            anyos_std::fs::write(1, event.as_bytes());
        }

        if let Some(pixels) = self.compositor.layer_pixels(layer_id) {
            let stride = cw;
            let src_count = (shm_w * shm_h) as usize;
            let src_slice = unsafe { core::slice::from_raw_parts(shm_ptr, src_count) };

            // The owned layer is the last presented frame. For large one-to-one
            // canvas updates trim unchanged rows and columns before copying.
            // Preserve first-frame, scaled and explicitly narrow updates.
            if !was_hidden && !needs_scale && copy_x == 0 && copy_w == stride
                && stride == shm_w && copy_h.saturating_mul(stride) >= 4096
            {
                let start = (copy_y * stride) as usize;
                let dst = ((content_y + copy_y) * stride) as usize;
                let len = (copy_h * stride) as usize;
                if let Some(old) = pixels.get(dst..dst + len) {
                    let Some(delta) = corners::changed(
                        old, &src_slice[start..start + len], stride, ch, copy_y, radius,
                    ) else {
                        // The render thread still owes the client a frame ACK.
                        return;
                    };
                    copy_x = delta.x as u32;
                    copy_y += delta.y as u32;
                    copy_w = delta.width;
                    copy_h = delta.height;
                    dirty_rect = Some(Rect::new(copy_x as i32, copy_y as i32, copy_w, copy_h));
                }
            }

            if needs_scale && dirty_rect.is_none() {
                // Scaled path using fixed-point stepping (no per-pixel division)
                let x_step = ((shm_w as u32) << 16) / cw.max(1);
                let y_step = ((shm_h as u32) << 16) / ch.max(1);
                let mut src_y_fp: u32 = 0;

                for dst_row in 0..ch {
                    let src_y = (src_y_fp >> 16).min(shm_h - 1);
                    let src_row_off = (src_y * shm_w) as usize;
                    let dst_off = ((content_y + dst_row) * stride) as usize;
                    let mut src_x_fp: u32 = 0;

                    for dst_col in 0..cw {
                        let src_x = (src_x_fp >> 16).min(shm_w - 1) as usize;
                        pixels[dst_off + dst_col as usize] = src_slice[src_row_off + src_x];
                        src_x_fp += x_step;
                    }

                    src_y_fp += y_step;
                }
            } else if copy_x == 0 && copy_w == stride && stride == shm_w {
                // A full-width update is contiguous even for a vertical slice.
                let start = (copy_y * stride) as usize;
                let dst = ((content_y + copy_y) * stride) as usize;
                let len = (copy_h * stride) as usize;
                if let Some(rows) = pixels.get_mut(dst..dst + len) {
                    rows.copy_from_slice(&src_slice[start..start + len]);
                }
            } else {
                // Non-scaled path with dirty rect support
                for row in 0..copy_h {
                    let src_off = ((copy_y + row) * shm_w + copy_x) as usize;
                    let dst_off = ((content_y + copy_y + row) * stride + copy_x) as usize;
                    let w = copy_w as usize;
                    let safe_w = w.min(src_slice.len().saturating_sub(src_off))
                        .min(pixels.len().saturating_sub(dst_off));
                    if safe_w > 0 {
                        pixels[dst_off..dst_off + safe_w]
                            .copy_from_slice(&src_slice[src_off..src_off + safe_w]);
                    }
                }
            }
            if radius != 0 {
                let area = if needs_scale {
                    Rect::new(0, 0, cw, ch)
                } else {
                    Rect::new(copy_x as i32, copy_y as i32, copy_w, copy_h)
                };
                if let Some(content) = pixels.get_mut((content_y * stride) as usize..) {
                    corners::bottom(content, stride, ch, radius, area);
                    if rounded {
                        corners::top(content, stride, ch, radius, area);
                    }
                }
            }
        }

        // A partial present affects the background of filters above this
        // window. Its own cached backdrop is independent of its contents.
        if dirty_rect.is_some() {
            if let Some(layer) = self.compositor.get_layer(layer_id) {
                let screen_rect = Rect::new(
                    layer.x + copy_x as i32,
                    layer.y + content_y as i32 + copy_y as i32,
                    copy_w,
                    copy_h,
                );
                self.compositor.add_layer_damage(layer_id, screen_rect);
            }
        } else {
            self.compositor.mark_layer_dirty(layer_id);
        }
    }
}
