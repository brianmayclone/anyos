//! Desktop manager — coordinates window management, menubar, wallpaper, cursor, and input.

mod actions;
mod lock;
mod authorization;
mod embedding;
mod title_layout;
pub mod cursors;
pub mod drag;
pub(crate) mod farewell;
pub mod drawing;
pub mod input;
mod handed_over;
pub mod ipc;
mod minipng;
mod motion;
mod power;
mod program_names;
mod quick_search;
mod transitions;
pub mod theme;
pub mod volume_hud;
mod stacking;
pub mod window;
mod work_area;

// Re-export public API used by main.rs and other crates
pub use cursors::CursorShape;
pub use theme::{set_font_smoothing, set_theme};
pub use window::{menubar_height, pre_render_chrome_ex, title_bar_height, WIN_FLAG_BORDERLESS};

use alloc::vec;
use alloc::vec::Vec;

use crate::compositor::{Compositor, Rect};
use crate::menu::{types::clock_width, MenuBar};

use theme::*;
use window::*;

#[derive(Clone, Copy)]
pub(crate) struct AppIpcTarget {
    pub channel_id: u32,
    pub sub_id: u32,
}

const MAX_WINDOW_DIM: u32 = 8192;
const MAX_WINDOW_PIXELS: u64 = 16 * 1024 * 1024;

// ── Helpers ─────────────────────────────────────────────────────────────────

pub(crate) fn read_file_bounded(path: &str, max_size: usize) -> Option<Vec<u8>> {
    use anyos_std::fs;

    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }

    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if data.len() >= max_size {
            let mut extra = [0u8; 1];
            let n = fs::read(fd, &mut extra);
            fs::close(fd);
            return if n == 0 { Some(data) } else { None };
        }

        let remaining = max_size - data.len();
        let read_len = remaining.min(chunk.len());
        let n = fs::read(fd, &mut chunk[..read_len]);
        if n == u32::MAX {
            fs::close(fd);
            return None;
        }

        let n = n as usize;
        if n == 0 {
            fs::close(fd);
            return if data.is_empty() { None } else { Some(data) };
        }

        data.extend_from_slice(&chunk[..n]);
    }
}

// ── Desktop ────────────────────────────────────────────────────────────────

pub struct Desktop {
    pub compositor: Compositor,

    // Desktop layers
    pub(crate) bg_layer_id: u32,
    pub(crate) menubar_layer_id: u32,
    menubar_shadow_id: u32,

    // Windows
    pub(crate) windows: Vec<WindowInfo>,
    pub(crate) focused_window: Option<u32>,
    /// The window whose menu or list has the focus.
    pub(crate) popup_parent: Option<u32>,
    pub(crate) next_window_id: u32,

    // Mouse state
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub(crate) last_absolute_mouse_x: Option<i32>,
    pub(crate) last_absolute_mouse_y: Option<i32>,
    /// Output id that currently holds the HW cursor (multi-monitor).
    /// None on first frame; updated whenever the cursor crosses an
    /// output boundary so we can issue hide-on-old + show-on-new
    /// against the right scanout.
    pub(crate) last_cursor_output: Option<u32>,
    pub(crate) mouse_buttons: u32,
    mouse_remainder: [i32; 2],
    /// Implicit mouse-button capture target. Set when a primary button goes
    /// down on a content area; the matching MOUSE_UP is routed back to this
    /// window even if focus shifted in the meantime (e.g. the click opened
    /// a modal dialog). Cleared on the corresponding release.
    pub(crate) mouse_down_capture: Option<u32>,
    /// Current keyboard modifier state (Shift=1, Ctrl=2, Alt=4), updated on key events.
    pub(crate) current_modifiers: u32,

    cursor_size: u32,
    prev_cursor_rect: Rect,

    // Interaction
    pub(crate) dragging: Option<DragState>,
    pub(crate) resizing: Option<ResizeState>,

    // Screen
    pub screen_width: u32,
    pub screen_height: u32,
    /// Reserving dock window ID, edge and logical thickness.
    dock_area: Option<(u32, u32, u32)>,

    // Menubar clock
    pub(crate) last_clock_min: u32,

    // HW cursor
    pub(crate) current_cursor: CursorShape,
    /// Cursor shape requested by the focused app via CMD_SET_CURSOR.
    /// While `Some`, overrides the compositor's auto-cursor logic on content
    /// areas (so an app doing its own drag can keep the Move cursor across
    /// pointer moves). Cleared when the app sends Arrow, the focused window
    /// changes, or that window is closed.
    pub(crate) app_cursor: Option<CursorShape>,

    /// Active cross-window drag-and-drop session (at most one at a time).
    /// Set by CMD_DRAG_BEGIN, cleared on drop / cancel / source death.
    pub(crate) global_drag: Option<drag::GlobalDrag>,

    // Menu bar system
    pub(crate) menu_bar: MenuBar,
    program_names: program_names::ProgramNames,
    /// Desired global menubar visibility. Fullscreen can temporarily hide the
    /// layer, but must not overwrite this setting.
    pub(crate) menubar_visible: bool,

    pub(crate) frame_budget: motion::FrameBudget,
    transition: Option<transitions::Transition>,
    fades: alloc::vec::Vec<transitions::Fade>,

    // Button hover/press animation
    // (window, command). Replacing a bar cancels its pending press.
    action_hover: Option<(u32, u32)>,
    action_press: Option<(u32, u32)>,
    pub(crate) btn_hover: Option<(u32, u8)>,
    last_motion_window: Option<u32>,
    pub(crate) btn_pressed: Option<(u32, u8)>,
    pub(crate) btn_anims: anyos_std::anim::AnimSet,

    /// Whether GPU acceleration is available (cached at init).
    pub(crate) has_gpu_accel: bool,
    /// Whether GPU hardware cursor is available (cached at init).
    pub(crate) has_hw_cursor: bool,
    /// Per-app reply channels for targeted event delivery: (tid, target).
    pub(crate) app_subs: Vec<(u32, AppIpcTarget)>,
    /// Deferred wallpaper reload after resolution change.
    pub(crate) wallpaper_pending: bool,
    /// Setup shows the default picture blurred and darkened.
    pub(crate) soft_wallpaper: bool,
    pub(crate) wallpaper_to_save: Option<alloc::string::String>,
    /// Tray icon events for windowless apps.
    pub(crate) tray_ipc_events: Vec<(Option<AppIpcTarget>, [u32; 5])>,
    /// Current wallpaper path (for reload on resolution change).
    pub(crate) wallpaper_path: [u8; 128],
    pub(crate) wallpaper_path_len: usize,
    /// Clipboard contents (stored as raw bytes).
    pub(crate) clipboard_data: Vec<u8>,
    /// Clipboard format: 0 = text/plain, 1 = text/uri-list.
    pub(crate) clipboard_format: u32,
    /// HTML companion of the text clipboard (format 2); cleared by every text set.
    pub(crate) clipboard_html: Vec<u8>,
    /// Compositor-owned SHM for clipboard reads (persistent, avoids race conditions).
    pub(crate) clipboard_shm_id: u32,
    pub(crate) clipboard_shm_addr: u32,
    pub(crate) clipboard_shm_cap: u32,
    /// Volume HUD overlay (centered-bottom).
    approval: Option<authorization::Dialog>,
    pub(crate) volume_hud: volume_hud::VolumeHud,
    power: power::State,
    lock: Option<lock::Lock>,
    /// Somebody is signed in.
    pub(crate) session: bool,
    /// Frame ACK queue: (reply target, window_id) pairs to emit after compose.
    /// Populated during compose(), drained by render thread via evt_chan_emit_to.
    pub(crate) frame_ack_queue: Vec<(AppIpcTarget, u32)>,

    /// Set to true when the user selects "Log Out" from the system menu.
    /// The management loop checks this flag and initiates the logout sequence.
    pub(crate) logout_requested: bool,

    /// Shutdown/restart mode: 0 = none, 1 = power off, 2 = reboot.
    /// Set by the system menu, consumed by the management loop.
    pub(crate) shutdown_mode: u8,

    logo_renderer: bool,
    /// Menu logo (white variant for dark mode, ARGB pixels).
    pub(crate) logo_white: Vec<u32>,
    /// Menu logo (black variant for light mode, ARGB pixels).
    pub(crate) logo_black: Vec<u32>,
    /// Logo image dimensions (both variants have same size).
    pub(crate) logo_w: u32,
    pub(crate) logo_h: u32,

    /// Cached clean wallpaper pixels (without icons), to avoid reloading from disk.
    pub(crate) wallpaper_pixel_cache: Vec<u32>,
    /// Uptime of the last change of the display scale, 0 for none
    pub(crate) scale_changed_at: u32,
    /// The scale the windows were laid out for.
    scale_applied: u32,
    /// Window whose title bar was clicked last
    pub(crate) last_title: u32,
    /// Double-click detection: timestamp of last click (uptime_ms).
    pub(crate) last_click_time: u32,
    /// Double-click detection: x position of last click.
    pub(crate) last_click_x: i32,
    /// Double-click detection: y position of last click.
    pub(crate) last_click_y: i32,

    /// VNC injection: previous pointer button mask (RFB convention).
    /// Tracks which buttons were pressed on the last `inject_pointer_event` call
    /// so we can synthesise press/release pairs for changed bits only.
    pub(crate) vnc_buttons: u8,

    /// Super key tap detection: true while Super is held and no other key was pressed.
    /// On Super key-up, if still true, broadcast EVT_SUPER_KEY (app launcher toggle).
    pub(crate) super_key_solo: bool,

    /// Configurable keyboard shortcuts loaded from compositor.conf `[shortcuts]` section.
    pub(crate) shortcuts: Vec<crate::config::KeyboardShortcut>,

    /// Whether a Super/Win key is currently held down (for shortcut matching).
    pub(crate) super_held: bool,
    pub(crate) quick_search: quick_search::QuickSearch,

    /// Window ID of the currently fullscreen window, or None.
    pub(crate) fullscreen_window: Option<u32>,
    fullscreen_hidden: Vec<usize>,

    /// Keyboard shortcut slots: Ctrl+F1..F12 → window_id.
    /// Index 0 = F1, index 11 = F12. 0 = slot free.
    pub(crate) fkey_slots: [u32; 12],

    /// Whether the shortcut manager overlay is visible.
    pub(crate) shortcut_overlay_visible: bool,
    /// Compositor layer ID for the shortcut manager overlay.
    pub(crate) shortcut_overlay_layer: u32,
    /// Currently selected slot in the shortcut overlay (0..11), or -1 for none.
    pub(crate) shortcut_overlay_selection: i32,
}

impl Desktop {
    pub fn new(fb_ptr: *mut u32, width: u32, height: u32, pitch: u32) -> Self {
        let mut compositor = Compositor::new(fb_ptr, width, height, pitch);
        let (width, height) = (compositor.fb_width, compositor.fb_height);

        // Discover and map any additional outputs the kernel advertises.
        // Output 0 is already represented by the inline fb_* fields; this
        // call appends Output entries for ids 1..N. Without this the
        // compositor stays single-display and additional virtio-gpu
        // scanouts continue to show whatever QEMU painted at boot.
        compositor.init_secondary_outputs();

        // Background layer (bottom)
        let bg_id = compositor.add_layer(0, 0, width, height, true);

        // Menubar layer (always on top, above all windows)
        // Its shadow falls on the wallpaper only. On a window at the upper edge
        // it would darken the title bar, so it is a layer below all windows.
        let reach = crate::compositor::shadow_spread();
        let mb_shadow = compositor.add_layer(
            -reach, 0, width + 2 * reach as u32, menubar_height() + 1, false,
        );
        if let Some(layer) = compositor.get_layer_mut(mb_shadow) {
            layer.has_shadow = true;
            // It reaches past the sides, where another screen may begin.
            layer.clip = Some(Rect::new(0, 0, width, height));
        }
        let mb_id = compositor.add_layer(0, 0, width, menubar_height() + 1, false);

        let mut desktop = Desktop {
            compositor,
            bg_layer_id: bg_id,
            menubar_layer_id: mb_id,
            menubar_shadow_id: mb_shadow,
            windows: Vec::with_capacity(16),
            focused_window: None,
            popup_parent: None,
            next_window_id: 1,
            mouse_x: width as i32 / 2,
            mouse_y: height as i32 / 2,
            last_absolute_mouse_x: None,
            last_absolute_mouse_y: None,
            last_cursor_output: None,
            mouse_buttons: 0,
            mouse_remainder: [0; 2],
            mouse_down_capture: None,
            current_modifiers: 0,
            cursor_size: crate::config::cursor_size_index(),
            prev_cursor_rect: Rect::new(0, 0, 0, 0),
            dragging: None,
            resizing: None,
            screen_width: width,
            screen_height: height,
            dock_area: None,
            last_clock_min: u32::MAX,
            current_cursor: CursorShape::Arrow,
            app_cursor: None,
            global_drag: None,
            menu_bar: MenuBar::new(width),
            program_names: Default::default(),
            menubar_visible: true,
            action_hover: None,
            action_press: None,
            btn_hover: None,
            last_motion_window: None,
            btn_pressed: None,
            frame_budget: motion::FrameBudget::default(),
            transition: None,
            fades: alloc::vec::Vec::new(),
            btn_anims: anyos_std::anim::AnimSet::new(),
            has_gpu_accel: anyos_std::ui::window::gpu_has_accel(),
            has_hw_cursor: anyos_std::ui::window::gpu_has_hw_cursor(),
            app_subs: Vec::with_capacity(16),
            wallpaper_pending: false,
            soft_wallpaper: false,
            wallpaper_to_save: None,
            tray_ipc_events: Vec::new(),
            wallpaper_path: [0u8; 128],
            wallpaper_path_len: 0,
            clipboard_data: Vec::new(),
            clipboard_format: 0,
            clipboard_html: Vec::new(),
            clipboard_shm_id: 0,
            clipboard_shm_addr: 0,
            clipboard_shm_cap: 0,
            approval: None,
            volume_hud: volume_hud::VolumeHud::new(),
            power: power::State::new(),
            lock: None,
            session: false,
            frame_ack_queue: Vec::new(),
            logout_requested: false,
            shutdown_mode: 0,
            logo_renderer: false,
            logo_white: Vec::new(),
            logo_black: Vec::new(),
            logo_w: 0,
            logo_h: 0,
            wallpaper_pixel_cache: Vec::new(),
            last_title: 0,
            scale_changed_at: 0,
            scale_applied: 100,
            last_click_time: 0,
            last_click_x: 0,
            last_click_y: 0,
            vnc_buttons: 0,
            super_key_solo: false,
            shortcuts: crate::config::read_shortcuts(),
            super_held: false,
            quick_search: Default::default(),
            fullscreen_window: None,
            fullscreen_hidden: Vec::new(),
            fkey_slots: [0u32; 12],
            shortcut_overlay_visible: false,
            shortcut_overlay_layer: 0,
            shortcut_overlay_selection: -1,
        };

        // Force an immediate VRAM flush BEFORE any GPU accel setup.
        // This ensures the desktop background is visible even if GMR
        // registration or GPU accel init blocks or fails on slow hardware.
        // The memcpy path (flush_region with gmr_active=false) always works.
        anyos_std::println!("compositor: initial VRAM flush (pre-accel)");

        // Try DMA back-buffer registration independently of RECT_COPY-style
        // 2D acceleration. VirtIO-GPU, for example, can transfer a guest
        // backing resource to the host efficiently even though it has no
        // hardware rectangle-copy blitter.
        anyos_std::println!("compositor: trying DMA backbuffer registration...");
        desktop.compositor.try_enable_gmr();
        if desktop.compositor.back_buffer.direct() {
            anyos_std::println!("compositor: composing into mapped scanout RAM");
        } else if desktop.compositor.gmr_active {
            anyos_std::println!("compositor: DMA backbuffer mode active");
        } else {
            anyos_std::println!("compositor: DMA backbuffer rejected, using CPU memcpy");
        }

        if desktop.has_gpu_accel {
            // Initialize VRAM allocator if enough off-screen VRAM is available
            if !desktop.compositor.gmr_active {
                let vram_total = anyos_std::ipc::gpu_vram_size();
                if vram_total > 0 {
                    desktop.compositor.init_vram_allocator(vram_total);
                }
            }
        }

        desktop.publish_work_area();
        desktop
    }

    // ── Initialization ─────────────────────────────────────────────────

    /// Whether GPU 2D acceleration is available.
    pub fn has_gpu_accel(&self) -> bool {
        self.has_gpu_accel
    }

    /// Whether GPU hardware cursor is available.
    pub fn has_hw_cursor(&self) -> bool {
        self.has_hw_cursor
    }

    pub(crate) fn validate_window_surface(
        &self,
        content_w: u32,
        content_h: u32,
        flags: u32,
    ) -> bool {
        if content_w == 0 || content_h == 0 {
            return false;
        }

        let max_w = self
            .screen_width
            .saturating_mul(2)
            .max(2048)
            .min(MAX_WINDOW_DIM);
        let max_h = self
            .screen_height
            .saturating_mul(2)
            .max(2048)
            .min(MAX_WINDOW_DIM);
        if content_w > max_w || content_h > max_h {
            return false;
        }

        let full_h = if flags & WIN_FLAG_BORDERLESS != 0 {
            content_h
        } else {
            match content_h.checked_add(title_bar_height()) {
                Some(v) => v,
                None => return false,
            }
        };

        let pixels = (content_w as u64).saturating_mul(full_h as u64);
        pixels > 0 && pixels <= MAX_WINDOW_PIXELS
    }

    /// Set the initial cursor position.
    pub fn set_cursor_pos(&mut self, x: i32, y: i32) {
        self.mouse_x = x.clamp(0, self.screen_width as i32 - 1);
        self.mouse_y = y.clamp(0, self.screen_height as i32 - 1);
    }

    /// Draw the initial desktop (background + menubar).
    pub fn init(&mut self) {
        self.load_menu_logos();
        self.load_default_wallpaper();
        self.draw_menubar();
        self.compositor.damage_all();
    }

    /// Init without loading any wallpaper (for setup mode — wallpaper set later).
    pub fn init_no_wallpaper(&mut self) {
        anyos_std::println!("compositor: init_no_wallpaper -> load_menu_logos");
        self.load_menu_logos();
        anyos_std::println!("compositor: init_no_wallpaper -> draw_gradient_background");
        self.draw_gradient_background();
        anyos_std::println!("compositor: init_no_wallpaper -> draw_menubar");
        self.draw_menubar();
        anyos_std::println!("compositor: init_no_wallpaper -> damage_all");
        self.compositor.damage_all();
    }

    fn load_default_wallpaper(&mut self) {
        self.load_user_wallpaper();
    }

    /// Public wrapper for deferred wallpaper loading after first frame.
    pub fn load_default_wallpaper_pub(&mut self) {
        self.load_default_wallpaper();
    }

    /// Reload wallpaper (used after wallpaper changes or resolution change).
    pub(crate) fn reload_wallpaper_and_icons(&mut self) {
        // Restore clean wallpaper from in-memory cache (no disk I/O!)
        if !self.wallpaper_pixel_cache.is_empty() {
            if let Some(bg_pixels) = self.compositor.layer_pixels(self.bg_layer_id) {
                let copy_len = bg_pixels.len().min(self.wallpaper_pixel_cache.len());
                bg_pixels[..copy_len].copy_from_slice(&self.wallpaper_pixel_cache[..copy_len]);
            }
        } else {
            self.draw_gradient_background();
        }
        self.compositor.damage_all();
    }

    fn load_menu_logos(&mut self) {
        self.logo_renderer = libsvg_client::init();
        self.rescale_menu_logos();
    }

    /// Keep the vector source in the executable. No I/O while changing scale.
    fn rescale_menu_logos(&mut self) {
        let h = scale(14);
        if !self.logo_renderer || self.logo_h == h { return; }
        let w = (h * 28 + 11) / 22;
        let mut mask = vec![0; (w*h) as usize];
        if !libsvg_client::render_to_size(include_bytes!("menulogo.svg"), &mut mask, w, h, 0) {
            return;
        }
        self.logo_w = w;
        self.logo_h = h;
        self.logo_black = mask.iter().map(|p| p & 0xff000000).collect();
        for p in &mut mask {
            *p |= 0x00ffffff;
        }
        self.logo_white = mask;
    }

    // ── Wallpaper ──────────────────────────────────────────────────────

    /// The pre-login desktop uses a neutral default. Resolve user settings
    /// after authentication, outside the render lock.
    fn load_user_wallpaper(&mut self) {
        self.apply_wallpaper("/media/wallpapers/bridge.png");
    }

    pub(crate) fn apply_wallpaper(&mut self, path: &str) {
        let path = if path.len() < self.wallpaper_path.len() && path.starts_with('/')
            && self.load_wallpaper(path) {
            path
        } else {
            let default = "/media/wallpapers/bridge.png";
            if !self.load_wallpaper(default) {
                self.draw_gradient_background();
            }
            default
        };
        self.wallpaper_path[..path.len()].copy_from_slice(path.as_bytes());
        self.wallpaper_path_len = path.len();
        self.compositor.damage_all();
    }

    /// Process deferred wallpaper reload (after resolution change).
    pub fn process_deferred_wallpaper(&mut self) {
        if !self.wallpaper_pending {
            return;
        }
        self.wallpaper_pending = false;
        let path = core::str::from_utf8(&self.wallpaper_path[..self.wallpaper_path_len])
            .unwrap_or("/media/wallpapers/bridge.png");
        let mut path_buf = [0u8; 128];
        let len = path.len().min(127);
        path_buf[..len].copy_from_slice(&path.as_bytes()[..len]);
        let path_str = core::str::from_utf8(&path_buf[..len]).unwrap_or("");
        if self.load_wallpaper(path_str) {
            self.compositor.damage_all();
        }
    }

    /// Load a wallpaper image and draw it to the background layer.
    pub(crate) fn load_wallpaper(&mut self, path: &str) -> bool {
        anyos_std::println!("compositor: loading wallpaper from '{}'...", path);

        // Free old wallpaper cache first to reduce heap pressure before
        // allocating large temporary buffers for the new image.
        let had_cache = !self.wallpaper_pixel_cache.is_empty();
        if had_cache {
            self.wallpaper_pixel_cache = Vec::new();
        }

        let Some(data) = read_file_bounded(path, 8 * 1024 * 1024) else {
            return false;
        };

        let (src_w, src_h, pixels, format_name) = {
            #[cfg(target_arch = "aarch64")]
            {
                const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
                if data.len() >= PNG_MAGIC.len() && &data[..PNG_MAGIC.len()] == PNG_MAGIC {
                    if let Some((pixels, w, h)) = minipng::decode_png_argb32(&data) {
                        (w, h, pixels, "PNG")
                    } else {
                        let info = match libimage_client::probe(&data) {
                            Some(i) => i,
                            None => return false,
                        };
                        let pixel_count = (info.width * info.height) as usize;
                        if pixel_count > 4 * 1024 * 1024 {
                            return false;
                        }
                        let mut pixels = vec![0u32; pixel_count];
                        let mut scratch = vec![0u8; info.scratch_needed as usize];
                        if libimage_client::decode(&data, &mut pixels, &mut scratch).is_err() {
                            return false;
                        }
                        (
                            info.width,
                            info.height,
                            pixels,
                            libimage_client::format_name(info.format),
                        )
                    }
                } else {
                    let info = match libimage_client::probe(&data) {
                        Some(i) => i,
                        None => return false,
                    };
                    let pixel_count = (info.width * info.height) as usize;
                    if pixel_count > 4 * 1024 * 1024 {
                        return false;
                    }
                    let mut pixels = vec![0u32; pixel_count];
                    let mut scratch = vec![0u8; info.scratch_needed as usize];
                    if libimage_client::decode(&data, &mut pixels, &mut scratch).is_err() {
                        return false;
                    }
                    (
                        info.width,
                        info.height,
                        pixels,
                        libimage_client::format_name(info.format),
                    )
                }
            }
            #[cfg(not(target_arch = "aarch64"))]
            {
                let info = match libimage_client::probe(&data) {
                    Some(i) => i,
                    None => return false,
                };
                let pixel_count = (info.width * info.height) as usize;
                if pixel_count > 4 * 1024 * 1024 {
                    return false;
                }
                let mut pixels = vec![0u32; pixel_count];
                let mut scratch = vec![0u8; info.scratch_needed as usize];
                if libimage_client::decode(&data, &mut pixels, &mut scratch).is_err() {
                    return false;
                }
                (
                    info.width,
                    info.height,
                    pixels,
                    libimage_client::format_name(info.format),
                )
            }
        };

        drop(data);

        let sw = self.screen_width;
        let sh = self.screen_height;

        if src_w == sw && src_h == sh {
            if let Some(bg_pixels) = self.compositor.layer_pixels(self.bg_layer_id) {
                let copy_len = bg_pixels.len().min(pixels.len());
                bg_pixels[..copy_len].copy_from_slice(&pixels[..copy_len]);
            }
            self.wallpaper_pixel_cache = pixels;
        } else {
            let dst_count = (sw * sh) as usize;
            let mut dst = vec![0u32; dst_count];
            if !libimage_client::scale_image(
                &pixels,
                src_w,
                src_h,
                &mut dst,
                sw,
                sh,
                libimage_client::MODE_COVER,
            ) {
                return false;
            }

            if let Some(bg_pixels) = self.compositor.layer_pixels(self.bg_layer_id) {
                let copy_len = bg_pixels.len().min(dst_count);
                bg_pixels[..copy_len].copy_from_slice(&dst[..copy_len]);
            }
            self.wallpaper_pixel_cache = dst;
        }
        if self.soft_wallpaper {
            self.soften_wallpaper();
        }

        anyos_std::println!(
            "compositor: wallpaper loaded ({}x{} {})",
            src_w,
            src_h,
            format_name
        );
        true
    }

    /// The familiar picture, but calm enough to stay behind the installer.
    fn soften_wallpaper(&mut self) {
        let (w, h) = (self.screen_width, self.screen_height);
        let pixels = &mut self.wallpaper_pixel_cache;
        let radius = (h / 60).max(1);
        crate::compositor::blend::blur_back_buffer_region(
            pixels, w, h, 0, 0, w, h, radius, 3, &mut Vec::new());
        for p in pixels.iter_mut() {
            let dim = |s: u32| ((*p >> s & 255) * 5 / 8) << s;
            *p = 0xff000000 | dim(16) | dim(8) | dim(0);
        }
        if let Some(layer) = self.compositor.layer_pixels(self.bg_layer_id) {
            let n = layer.len().min(pixels.len());
            layer[..n].copy_from_slice(&pixels[..n]);
        }
    }

    /// Draw a gradient fallback background.
    fn draw_gradient_background(&mut self) {
        let w = self.screen_width;
        let h = self.screen_height;
        let mut gradient = vec![0u32; (w * h) as usize];
        for y in 0..h {
            let t = y * 255 / h.max(1);
            let r = 25 - (t * 10 / 255).min(10);
            let g = 25 - (t * 10 / 255).min(10);
            let b = 35 - (t * 10 / 255).min(10);
            let color = 0xFF000000 | (r << 16) | (g << 8) | b;
            let row_start = (y * w) as usize;
            let row_end = row_start + w as usize;
            gradient[row_start..row_end].fill(color);
        }
        if let Some(pixels) = self.compositor.layer_pixels(self.bg_layer_id) {
            let copy_len = pixels.len().min(gradient.len());
            pixels[..copy_len].copy_from_slice(&gradient[..copy_len]);
        }
        self.wallpaper_pixel_cache = gradient;
    }

    // ── Menubar ────────────────────────────────────────────────────────

    /// The language changed: the system menu and the names of the programs.
    pub fn reload_menu_texts(&mut self) {
        self.menu_bar.reload_texts();
        for id in self.menu_bar.named_after_program() {
            let owner = self.windows.iter().find(|w| w.id == id).map_or(0, |w| w.owner_tid);
            if let Some(program) = self.program_names.of_owner(owner) {
                self.menu_bar.translate(id, program);
            }
        }
        self.draw_menubar();
    }

    /// Draw the menubar layer.
    pub fn draw_menubar(&mut self) {
        let w = self.screen_width;
        let mb_h = menubar_height();
        let h = mb_h + 1;
        if let Some(pixels) = self.compositor.layer_pixels(self.menubar_layer_id) {
            // No edge line: over a picture it would glow between bar and shadow.
            pixels[..(h * w) as usize].fill(color_menubar_bg());

            if self.menu_bar.system_menu_open {
                crate::menu::rendering::highlight(pixels, w, 0, self.menu_bar.system_width);
            }
            // Render logo (white for dark mode, black for light mode)
            let logo = if is_light() {
                &self.logo_black
            } else {
                &self.logo_white
            };
            if !logo.is_empty() && self.logo_w > 0 && self.logo_h > 0 {
                self.menu_bar.set_logo_width(self.logo_w);
                let lx = (self.menu_bar.system_width - self.logo_w) as i32 / 2;
                let ly = ((mb_h as i32 - self.logo_h as i32) / 2).max(0);
                for row in 0..self.logo_h {
                    let py = ly + row as i32;
                    if py < 0 || py >= mb_h as i32 {
                        continue;
                    }
                    for col in 0..self.logo_w {
                        let px = lx + col as i32;
                        if px < 0 || px >= w as i32 {
                            continue;
                        }
                        let src = logo[(row * self.logo_w + col) as usize];
                        let a = (src >> 24) & 0xFF;
                        if a == 0 {
                            continue;
                        }
                        let didx = (py as u32 * w + px as u32) as usize;
                        if didx < pixels.len() {
                            if a >= 255 {
                                pixels[didx] = src;
                            } else {
                                pixels[didx] = crate::compositor::alpha_blend(src, pixels[didx]);
                            }
                        }
                    }
                }
            } else {
                // Fallback: render "anyOS" text if logos not loaded
                let fs = scaled_font_size();
                let (fw, _) = anyos_std::ui::window::font_measure(FONT_ID_BOLD, fs, "anyOS");
                self.menu_bar.set_logo_width(fw);
                let fy = anyos_std::ui::window::font_caption_y(mb_h, FONT_ID_BOLD, fs);
                anyos_std::ui::window::font_render_buf(
                    FONT_ID_BOLD,
                    fs,
                    pixels,
                    w,
                    h,
                    scale_i32(10),
                    fy,
                    color_menubar_text(),
                    "anyOS",
                );
            }

            self.menu_bar.render_titles(pixels, w, h);
            draw_clock_to_menubar(pixels, w);
            self.menu_bar.render_status_icons(pixels, w);
        }
        self.compositor.mark_layer_dirty(self.menubar_layer_id);
    }

    /// Show or hide the menubar layer.
    pub fn set_menubar_visible(&mut self, visible: bool) {
        self.menubar_visible = visible;
        if !visible && self.menu_bar.is_dropdown_open() {
            self.menu_bar
                .close_dropdown_with_compositor(&mut self.compositor);
        }
        if visible {
            self.draw_menubar();
        }
        self.apply_menubar_layer_visibility();
        self.compositor
            .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
    }

    pub(crate) fn menubar_effective_visible(&self) -> bool {
        self.menubar_visible && self.fullscreen_window.is_none() && self.lock.is_none()
    }

    pub(crate) fn menubar_reserved_height(&self) -> u32 {
        if self.menubar_effective_visible() {
            menubar_height() + 1
        } else {
            0
        }
    }

    pub(crate) fn apply_menubar_layer_visibility(&mut self) {
        let visible = self.menubar_effective_visible();
        self.publish_work_area();
        for layer in [self.menubar_shadow_id, self.menubar_layer_id] {
            self.compositor.set_layer_visible(layer, visible);
        }
    }

    /// The shadow is wider than the screen, so it does not fade out towards
    /// the edges. Its layer has no pixels of its own.
    fn size_menubar(&mut self, width: u32) {
        let height = menubar_height() + 1;
        let reach = crate::compositor::shadow_spread();
        self.compositor.resize_layer(self.menubar_layer_id, width, height);
        self.compositor.move_layer(self.menubar_shadow_id, -reach, 0);
        self.compositor.resize_layer(self.menubar_shadow_id, width + 2 * reach as u32, height);
        if let Some(layer) = self.compositor.get_layer_mut(self.menubar_shadow_id) {
            layer.clip = Some(Rect::new(0, 0, width, self.screen_height));
        }
        if let Some(pixels) = self.compositor.layer_pixels(self.menubar_shadow_id) {
            pixels.fill(0);
        }
    }

    /// Update the clock display. Returns `true` if the minute changed and
    /// damage was added (caller should compose). Returns `false` if no change.
    pub fn update_clock(&mut self) -> bool {
        let mut time_buf = [0u8; 8];
        anyos_std::timezone::local_time(&mut time_buf);
        // A new time zone changes the hour alone.
        let min = time_buf[4] as u32 * 60 + time_buf[5] as u32;
        if !self.menubar_effective_visible() {
            self.last_clock_min = min;
            return false;
        }
        if min != self.last_clock_min {
            self.last_clock_min = min;
            let w = self.screen_width;
            if let Some(pixels) = self.compositor.layer_pixels(self.menubar_layer_id) {
                draw_clock_to_menubar(pixels, w);
            }
            self.compositor.mark_layer_dirty(self.menubar_layer_id);
            self.compositor.add_damage(Rect::new(
                w.saturating_sub(clock_width()) as i32,
                0,
                clock_width().min(w),
                menubar_height() + 1,
            ));
            true
        } else {
            false
        }
    }

    // ── Resolution ─────────────────────────────────────────────────────

    /// Re-read the active hardware mode while the compositor lock is held.
    /// Queued events can refer to an older resolution after several changes.
    pub fn handle_resolution_change(&mut self) {
        let Some(fb) = anyos_std::ipc::map_framebuffer() else {
            return;
        };
        let rotation = anyos_std::display::get_rotation(0) as u8;
        let (new_w, new_h) = if rotation & 1 == 0 {
            (fb.width, fb.height)
        } else {
            (fb.height, fb.width)
        };
        if new_w == self.screen_width && new_h == self.screen_height
            && self.compositor.fb_pitch == fb.pitch
            && self.compositor.outputs[0].rotation == rotation
        {
            return;
        }
        if !self.compositor.resize_fb(new_w, new_h, fb.pitch, rotation) {
            anyos_std::println!("compositor: could not release DMA backbuffer");
            return;
        }
        anyos_std::println!(
            "compositor: resolution changed {}x{} -> {}x{}",
            self.screen_width, self.screen_height, new_w, new_h
        );

        let old_screen = Rect::new(0, 0, self.screen_width, self.screen_height);
        self.screen_width = new_w;
        self.screen_height = new_h;
        self.publish_work_area();
        if new_w < old_screen.width || new_h < old_screen.height {
            self.fit_after_shrink(old_screen);
        }
        self.center_questions();

        self.mouse_x = self.mouse_x.min(new_w as i32 - 1);
        self.mouse_y = self.mouse_y.min(new_h as i32 - 1);

        self.compositor.resize_layer(self.bg_layer_id, new_w, new_h);
        self.size_menubar(new_w);

        self.draw_gradient_background();
        self.wallpaper_pending = true;

        self.menu_bar.recompute_status_positions(new_w);
        self.draw_menubar();
        self.compositor.damage_all();
    }

    /// Handle a runtime DPI scale factor change.
    ///
    /// Resizes the menubar layer (its pixel buffer must match the new scaled
    /// height) and all window layers (title bar height changes), then forces
    /// a full redraw.
    pub fn handle_scale_change(&mut self) {
        self.scale_changed_at = anyos_std::sys::uptime_ms().max(1);
        let old = core::mem::replace(&mut self.scale_applied, theme::scale_factor());
        self.remember_places(old);
        self.menu_bar.close_dropdown_with_compositor(&mut self.compositor);
        self.rescale_menu_logos();
        self.publish_work_area();
        // Resize menubar layer to new scaled height.
        let sw = self.screen_width;
        self.size_menubar(sw);

        self.menu_bar.recompute_status_positions(sw);

        // Resize every window layer — title bar height changed, so the
        // compositor-owned pixel buffer for each window needs to grow/shrink.
        for idx in 0..self.windows.len() {
            let win = &self.windows[idx];
            if !win.is_borderless() {
                self.compositor.resize_layer(win.layer_id, win.content_width, win.full_height());
                self.render_window(win.id);
            }
        }

        // Invalidate all shadow caches (spread/offset changed).
        for layer in self.compositor.layers.iter_mut() {
            layer.shadow_cache = None;
        }

        self.draw_menubar();
        self.compositor.damage_all();
    }

    // ── Compose ────────────────────────────────────────────────────────

    /// Run the full compose cycle (damage → composite → cursor → flush → collect ACKs).
    /// Returns `true` if actual damage was composited (pixels changed on screen).
    ///
    /// This variant submits GPU commands immediately (blocking if the GPU ring is full).
    /// Use for the initial boot compose and any non-render-thread callers.
    /// The render thread uses `compose_deferred()` to avoid holding the lock during submission.
    pub fn compose(&mut self) -> bool {
        let had_damage = self.compose_deferred();
        // Flush GPU commands that compose_deferred() left queued (sfence was already issued).
        // This covers all cursor modes and ensures commands reach the GPU before returning.
        self.compositor.flush_gpu();
        had_damage
    }

    /// Compose cycle without final GPU command submission.
    ///
    /// Same as `compose()` but leaves pending GPU commands in `compositor.gpu_cmds`
    /// (sfence has already been issued by the compositor and cursor paths).
    /// The caller must:
    ///   1. Call `compositor.drain_gpu_cmds(&mut cmds)` to extract the command batch (under lock).
    ///   2. Release the compositor lock.
    ///   3. Call `Compositor::submit_cmds(&cmds)` outside the lock.
    ///
    /// This pattern prevents `ipc::gpu_command()` from ever blocking while the lock
    /// is held, which would cause the management thread to spin (busy-wait) and
    /// stall all input + IPC processing for the duration of the GPU round-trip.
    pub fn compose_deferred(&mut self) -> bool {
        // If a drag-image is active, damage its previous position before
        // compose so layers re-composite the underlying pixels (otherwise
        // ghost trails remain when the cursor moves).
        if let Some(img) = self.compositor.drag_image.as_ref() {
            if img.last_drawn {
                let r = Rect::new(img.last_x, img.last_y, img.image_w, img.image_h)
                    .clip_to_screen(self.screen_width, self.screen_height);
                if !r.is_empty() {
                    self.compositor.add_overlay_damage(r);
                }
            }
        }

        // Filter only during drawing. A background app may present or open
        // a still-hidden window at any time. Preserve its own visibility,
        // frame acknowledgements and surfaces across fullscreen switches.
        if let Some(active) = self.fullscreen_window {
            for w in &self.windows {
                if w.id == active {
                    continue;
                }
                if let Some(i) = self.compositor.layer_index(w.layer_id) {
                    if self.compositor.layers[i].visible {
                        self.compositor.layers[i].visible = false;
                        self.fullscreen_hidden.push(i);
                    }
                }
            }
        }
        // Locked: the wallpaper and the sign-in window, nothing else.
        if self.lock.is_some() {
            let mut shown = alloc::vec![self.bg_layer_id];
            shown.extend(self.windows.iter().filter(|w| self.window_allowed(w.owner_tid)).map(|w| w.layer_id));
            for (i, layer) in self.compositor.layers.iter_mut().enumerate() {
                if layer.visible && !shown.contains(&layer.id) {
                    layer.visible = false;
                    self.fullscreen_hidden.push(i);
                }
            }
        }
        let had_damage = self.compositor.compose();

        // After the primary output's compose() pass, render every
        // secondary output. The secondary path is independent of the
        // primary's hardware double-buffer / damage-coalescing fast
        // paths; it just walks the visible layer list, blits the
        // overlapping pixels into the per-output back buffer, copies
        // into the per-output framebuffer, and issues SYS_DISPLAY_FLUSH.
        // Cheap when there is only one output (early-returns inside).
        self.compositor.render_secondary_outputs(had_damage);
        for i in self.fullscreen_hidden.drain(..) {
            self.compositor.layers[i].visible = true;
        }

        // Now blend the drag image at the current cursor position on top
        // of the freshly composited layers and flush that rect.
        if self.compositor.drag_image.is_some() {
            let (img_w, img_h, hot_x, hot_y, pixels_ptr) = {
                let img = self.compositor.drag_image.as_ref().unwrap();
                (img.image_w, img.image_h, img.hot_x, img.hot_y, img.pixels)
            };
            let new_x = self.mouse_x - hot_x;
            let new_y = self.mouse_y - hot_y;
            self.compositor
                .blend_drag_image(pixels_ptr, img_w, img_h, new_x, new_y);
            let rect = Rect::new(new_x, new_y, img_w, img_h)
                .clip_to_screen(self.screen_width, self.screen_height);
            if !rect.is_empty() {
                self.compositor.flush_cursor_region(&rect);
            }
            if let Some(img) = self.compositor.drag_image.as_mut() {
                img.last_x = new_x;
                img.last_y = new_y;
                img.last_drawn = true;
            }
        }

        if !self.compositor.has_hw_cursor() {
            // Only redraw + flush SW cursor if something changed:
            // cursor moved, or compositing updated the back buffer
            let bounds = self.cursor_rect().clip_to_screen(self.screen_width, self.screen_height);
            if had_damage || bounds.x != self.prev_cursor_rect.x || bounds.y != self.prev_cursor_rect.y {
                let rect = self.draw_sw_cursor();
                if !rect.is_empty() {
                    self.compositor.flush_cursor_region(&rect);
                }
            }
        }

        // Collect frame ACKs for windows that presented content in this frame.
        // The render thread emits these via evt_chan_emit_to AFTER releasing the lock
        // (see render.rs) so that a full event-channel queue cannot block the render thread.
        // A byte-identical present still completes. Waiting for unrelated
        // damage here can stall a client behind its previous frame forever.
        for win in &mut self.windows {
            if win.needs_frame_ack && win.owner_tid != 0 {
                if let Some((_, target)) =
                    self.app_subs.iter().find(|(t, _)| *t == win.owner_tid)
                {
                    self.frame_ack_queue.push((*target, win.id));
                }
                win.needs_frame_ack = false;
            }
        }

        had_damage
    }

    // ── Accessors ──────────────────────────────────────────────────────

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    pub fn focused_window_id(&self) -> Option<u32> {
        self.focused_window
    }

    /// Emit EVT_FOCUS_CHANGED broadcast so the Shell can update the menu bar.
    pub(crate) fn emit_focus_changed(&mut self, tid: u32, win_id: u32) {
        if self.tray_ipc_events.len() < 256 {
            self.tray_ipc_events.push((
                None, // broadcast
                [crate::ipc_protocol::EVT_FOCUS_CHANGED, tid, win_id, 0, 0],
            ));
        }
    }
}

// ── Helper: Menubar Clock ──────────────────────────────────────────────────

fn draw_clock_to_menubar(pixels: &mut [u32], stride: u32) {
    let mut time_buf = [0u8; 8];
    anyos_std::timezone::local_time(&mut time_buf);
    let hour = time_buf[4];
    let minute = time_buf[5];

    let mut clock_str = [0u8; 5];
    clock_str[0] = b'0' + hour / 10;
    clock_str[1] = b'0' + hour % 10;
    clock_str[2] = b':';
    clock_str[3] = b'0' + minute / 10;
    clock_str[4] = b'0' + minute % 10;

    if let Ok(s) = core::str::from_utf8(&clock_str) {
        let mb_h = menubar_height();
        let h = mb_h + 1;
        let fs = scaled_font_size();
        let (tw, _) = anyos_std::ui::window::font_measure(FONT_ID, fs, s);
        let tx = stride as i32 - tw as i32 - scale(10) as i32;
        let fy = anyos_std::ui::window::font_caption_y(mb_h, FONT_ID, fs);

        for y in 0..mb_h {
            for x in stride.saturating_sub(clock_width())..stride {
                pixels[(y * stride + x) as usize] = color_menubar_bg();
            }
        }

        anyos_std::ui::window::font_render_buf(
            FONT_ID,
            fs,
            pixels,
            stride,
            h,
            tx,
            fy,
            color_menubar_text(),
            s,
        );
    }
}
