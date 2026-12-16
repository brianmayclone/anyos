//! Desktop manager — coordinates window management, menubar, wallpaper, cursor, and input.

pub mod cursors;
pub mod drag;
pub mod drawing;
pub mod input;
pub mod ipc;
mod minipng;
mod motion;
mod transitions;
pub mod theme;
pub mod volume_hud;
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

use cursors::CURSOR_H;
use cursors::CURSOR_W;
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

/// Format a wallpaper preference entry: "UID:PATH\n"
/// Returns (buffer, length).
fn format_wallpaper_entry(uid: u32, path: &[u8]) -> ([u8; 160], usize) {
    let mut buf = [0u8; 160];
    let mut pos = 0;

    // Write UID digits
    if uid == 0 {
        buf[pos] = b'0';
        pos += 1;
    } else {
        let mut digits = [0u8; 10];
        let mut d = 0;
        let mut n = uid;
        while n > 0 {
            digits[d] = b'0' + (n % 10) as u8;
            d += 1;
            n /= 10;
        }
        while d > 0 {
            d -= 1;
            buf[pos] = digits[d];
            pos += 1;
        }
    }

    buf[pos] = b':';
    pos += 1;

    let plen = path.len().min(buf.len() - pos - 1);
    buf[pos..pos + plen].copy_from_slice(&path[..plen]);
    pos += plen;

    buf[pos] = b'\n';
    pos += 1;

    (buf, pos)
}

fn scale_logo_rgba(src: &[u32], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u32> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let mut dst = vec![0u32; (dst_w * dst_h) as usize];
    for dy in 0..dst_h {
        let sy = ((dy as u64) * (src_h as u64) / (dst_h as u64)).min((src_h - 1) as u64) as u32;
        let src_row = (sy * src_w) as usize;
        let dst_row = (dy * dst_w) as usize;
        for dx in 0..dst_w {
            let sx = ((dx as u64) * (src_w as u64) / (dst_w as u64)).min((src_w - 1) as u64) as u32;
            dst[dst_row + dx as usize] = src[src_row + sx as usize];
        }
    }
    dst
}

// ── Desktop ────────────────────────────────────────────────────────────────

pub struct Desktop {
    pub compositor: Compositor,

    // Desktop layers
    pub(crate) bg_layer_id: u32,
    pub(crate) menubar_layer_id: u32,

    // Windows
    pub(crate) windows: Vec<WindowInfo>,
    pub(crate) focused_window: Option<u32>,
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
    /// Implicit mouse-button capture target. Set when a primary button goes
    /// down on a content area; the matching MOUSE_UP is routed back to this
    /// window even if focus shifted in the meantime (e.g. the click opened
    /// a modal dialog). Cleared on the corresponding release.
    pub(crate) mouse_down_capture: Option<u32>,
    /// Current keyboard modifier state (Shift=1, Ctrl=2, Alt=4), updated on key events.
    pub(crate) current_modifiers: u32,

    // SW cursor
    pub(crate) cursor_save: Vec<u32>,
    pub(crate) cursor_drawn: bool,
    pub(crate) prev_cursor_x: i32,
    pub(crate) prev_cursor_y: i32,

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
    /// Desired global menubar visibility. Fullscreen can temporarily hide the
    /// layer, but must not overwrite this setting.
    pub(crate) menubar_visible: bool,

    pub(crate) frame_budget: motion::FrameBudget,
    transition: Option<transitions::Transition>,

    // Button hover/press animation
    pub(crate) btn_hover: Option<(u32, u8)>,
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
    /// Tray icon events for windowless apps.
    pub(crate) tray_ipc_events: Vec<(Option<AppIpcTarget>, [u32; 5])>,
    /// Current wallpaper path (for reload on resolution change).
    pub(crate) wallpaper_path: [u8; 128],
    pub(crate) wallpaper_path_len: usize,
    /// Clipboard contents (stored as raw bytes).
    pub(crate) clipboard_data: Vec<u8>,
    /// Clipboard format: 0 = text/plain, 1 = text/uri-list.
    pub(crate) clipboard_format: u32,
    /// Compositor-owned SHM for clipboard reads (persistent, avoids race conditions).
    pub(crate) clipboard_shm_id: u32,
    pub(crate) clipboard_shm_addr: u32,
    pub(crate) clipboard_shm_cap: u32,
    /// Volume HUD overlay (centered-bottom).
    pub(crate) volume_hud: volume_hud::VolumeHud,
    /// Frame ACK queue: (reply target, window_id) pairs to emit after compose.
    /// Populated during compose(), drained by render thread via evt_chan_emit_to.
    pub(crate) frame_ack_queue: Vec<(AppIpcTarget, u32)>,

    /// Set to true when the user selects "Log Out" from the system menu.
    /// The management loop checks this flag and initiates the logout sequence.
    pub(crate) logout_requested: bool,

    /// Shutdown/restart mode: 0 = none, 1 = power off, 2 = reboot.
    /// Set by the system menu, consumed by the management loop.
    pub(crate) shutdown_mode: u8,

    /// Menu logo (white variant for dark mode, ARGB pixels).
    pub(crate) logo_white: Vec<u32>,
    /// Menu logo (black variant for light mode, ARGB pixels).
    pub(crate) logo_black: Vec<u32>,
    /// Logo image dimensions (both variants have same size).
    pub(crate) logo_w: u32,
    pub(crate) logo_h: u32,

    /// Cached clean wallpaper pixels (without icons), to avoid reloading from disk.
    pub(crate) wallpaper_pixel_cache: Vec<u32>,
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
        let mb_id = compositor.add_layer(0, 0, width, menubar_height() + 1, false);
        if let Some(layer) = compositor.get_layer_mut(mb_id) {
            layer.has_shadow = true;
        }

        let mut desktop = Desktop {
            compositor,
            bg_layer_id: bg_id,
            menubar_layer_id: mb_id,
            windows: Vec::with_capacity(16),
            focused_window: None,
            next_window_id: 1,
            mouse_x: width as i32 / 2,
            mouse_y: height as i32 / 2,
            last_absolute_mouse_x: None,
            last_absolute_mouse_y: None,
            last_cursor_output: None,
            mouse_buttons: 0,
            mouse_down_capture: None,
            current_modifiers: 0,
            cursor_save: vec![0u32; (CURSOR_W * CURSOR_H) as usize],
            cursor_drawn: false,
            prev_cursor_x: width as i32 / 2,
            prev_cursor_y: height as i32 / 2,
            dragging: None,
            resizing: None,
            screen_width: width,
            screen_height: height,
            dock_area: None,
            last_clock_min: u32::MAX,
            current_cursor: CursorShape::Arrow,
            app_cursor: None,
            global_drag: None,
            menu_bar: MenuBar::new(),
            menubar_visible: true,
            btn_hover: None,
            btn_pressed: None,
            frame_budget: motion::FrameBudget::default(),
            transition: None,
            btn_anims: anyos_std::anim::AnimSet::new(),
            has_gpu_accel: anyos_std::ui::window::gpu_has_accel(),
            has_hw_cursor: anyos_std::ui::window::gpu_has_hw_cursor(),
            app_subs: Vec::with_capacity(16),
            wallpaper_pending: false,
            tray_ipc_events: Vec::new(),
            wallpaper_path: [0u8; 128],
            wallpaper_path_len: 0,
            clipboard_data: Vec::new(),
            clipboard_format: 0,
            clipboard_shm_id: 0,
            clipboard_shm_addr: 0,
            clipboard_shm_cap: 0,
            volume_hud: volume_hud::VolumeHud::new(),
            frame_ack_queue: Vec::new(),
            logout_requested: false,
            shutdown_mode: 0,
            logo_white: Vec::new(),
            logo_black: Vec::new(),
            logo_w: 0,
            logo_h: 0,
            wallpaper_pixel_cache: Vec::new(),
            last_click_time: 0,
            last_click_x: 0,
            last_click_y: 0,
            vnc_buttons: 0,
            super_key_solo: false,
            shortcuts: crate::config::read_shortcuts(),
            super_held: false,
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
        self.prev_cursor_x = self.mouse_x;
        self.prev_cursor_y = self.mouse_y;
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

    /// Load menu logo PNGs from /System/media/ and scale to fit the menubar.
    fn load_menu_logos(&mut self) {
        anyos_std::println!("compositor: load_menu_logos begin");
        self.load_one_logo("/System/media/menulogo_white.png", true);
        self.load_one_logo("/System/media/menulogo_black.png", false);
        anyos_std::println!("compositor: load_menu_logos done");
    }

    fn load_one_logo(&mut self, path: &str, is_white: bool) {
        anyos_std::println!("compositor: load_logo read '{}'", path);
        let Some(data) = read_file_bounded(path, 32 * 1024) else {
            return;
        };

        anyos_std::println!(
            "compositor: load_logo decode '{}' ({} bytes)",
            path,
            data.len()
        );
        #[cfg(target_arch = "aarch64")]
        let (pixels, src_w, src_h) = match minipng::decode_png_argb32(&data) {
            Some(decoded) => decoded,
            None => return,
        };
        #[cfg(not(target_arch = "aarch64"))]
        let (pixels, src_w, src_h) = {
            let exports = libimage_client::raw::exports();
            anyos_std::println!(
                "compositor: libimage exports magic={:02x}{:02x}{:02x}{:02x} ver={} num={} probe={:#x} decode={:#x} scale={:#x}",
                exports.magic[0], exports.magic[1], exports.magic[2], exports.magic[3],
                exports.version,
                exports.num_exports,
                exports.image_probe as usize,
                exports.image_decode as usize,
                exports.scale_image as usize,
            );
            anyos_std::println!(
                "compositor: load_logo probe '{}' ({} bytes)",
                path,
                data.len()
            );
            let info = match libimage_client::probe(&data) {
                Some(i) => i,
                None => return,
            };
            let src_w = info.width;
            let src_h = info.height;
            let pixel_count = (src_w * src_h) as usize;
            if pixel_count == 0 || pixel_count > 4096 {
                return;
            }

            let mut pixels = vec![0u32; pixel_count];
            let mut scratch = vec![0u8; info.scratch_needed as usize];
            anyos_std::println!(
                "compositor: load_logo decode '{}' ({}x{}, scratch={})",
                path,
                src_w,
                src_h,
                info.scratch_needed
            );
            if libimage_client::decode(&data, &mut pixels, &mut scratch).is_err() {
                return;
            }
            (pixels, src_w, src_h)
        };
        let pixel_count = (src_w * src_h) as usize;
        if pixel_count == 0 || pixel_count > 4096 {
            return;
        }

        // Scale to fit menubar (14px height — compact, like macOS Apple logo)
        let target_h: u32 = 14;
        let target_w = (src_w * target_h + src_h / 2) / src_h.max(1);
        if target_w == 0 {
            return;
        }

        // Use a local scaler for the tiny menubar logos to keep this path
        // deterministic and avoid depending on the general image scaler for a
        // very small fixed-size asset.
        anyos_std::println!(
            "compositor: load_logo scale '{}' -> {}x{}",
            path,
            target_w,
            target_h
        );
        let scaled = scale_logo_rgba(&pixels, src_w, src_h, target_w, target_h);
        if scaled.len() != (target_w * target_h) as usize {
            return;
        }

        if is_white {
            self.logo_white = scaled;
        } else {
            self.logo_black = scaled;
        }
        self.logo_w = target_w;
        self.logo_h = target_h;

        anyos_std::println!(
            "compositor: loaded menu logo '{}' ({}x{} → {}x{})",
            path,
            src_w,
            src_h,
            target_w,
            target_h
        );
    }

    // ── Wallpaper ──────────────────────────────────────────────────────

    /// Load wallpaper from per-user preferences file.
    fn load_user_wallpaper(&mut self) {
        use anyos_std::fs;
        use anyos_std::process;

        let uid = process::getuid() as u32;
        let mut path_found = false;

        let fd = fs::open("/System/users/wallpapers", 0);
        if fd != u32::MAX {
            let mut buf = [0u8; 512];
            let n = fs::read(fd, &mut buf) as usize;
            fs::close(fd);

            let data = &buf[..n];
            let mut pos = 0;
            while pos < data.len() {
                let line_end = data[pos..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|p| pos + p)
                    .unwrap_or(data.len());
                let line = &data[pos..line_end];
                pos = line_end + 1;

                if let Some(colon) = line.iter().position(|&b| b == b':') {
                    let uid_str = &line[..colon];
                    let mut parsed_uid: u32 = 0;
                    let mut valid = uid_str.len() > 0;
                    for &b in uid_str {
                        if b >= b'0' && b <= b'9' {
                            parsed_uid = parsed_uid * 10 + (b - b'0') as u32;
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    if valid && parsed_uid == uid {
                        let path_bytes = &line[colon + 1..];
                        let len = path_bytes.len().min(127);
                        self.wallpaper_path[..len].copy_from_slice(&path_bytes[..len]);
                        self.wallpaper_path_len = len;
                        path_found = true;
                        break;
                    }
                }
            }
        }

        if path_found {
            let mut tmp = [0u8; 128];
            let len = self.wallpaper_path_len;
            tmp[..len].copy_from_slice(&self.wallpaper_path[..len]);
            if let Ok(path) = core::str::from_utf8(&tmp[..len]) {
                if self.load_wallpaper(path) {
                    return;
                }
            }
        }

        let default_path = b"/media/wallpapers/bridge.png";
        self.wallpaper_path[..default_path.len()].copy_from_slice(default_path);
        self.wallpaper_path_len = default_path.len();
        if !self.load_wallpaper("/media/wallpapers/bridge.png") {
            self.draw_gradient_background();
        }
    }

    /// Save the current wallpaper path to the per-user preferences file.
    fn save_user_wallpaper(&self) {
        use anyos_std::fs;
        use anyos_std::process;

        if self.wallpaper_path_len == 0 {
            return;
        }

        let uid = process::getuid() as u32;
        let wp_path = &self.wallpaper_path[..self.wallpaper_path_len];

        // Read existing file to preserve other users' entries
        let mut existing = [0u8; 512];
        let mut existing_len = 0usize;
        let fd = fs::open("/System/users/wallpapers", 0);
        if fd != u32::MAX {
            let n = fs::read(fd, &mut existing);
            if (n as i32) > 0 {
                existing_len = n as usize;
            }
            fs::close(fd);
        }

        // Build new file content: keep lines for other UIDs, replace/add ours
        let mut out = [0u8; 512];
        let mut out_pos = 0usize;
        let mut replaced = false;

        if existing_len > 0 {
            let data = &existing[..existing_len];
            let mut pos = 0;
            while pos < data.len() {
                let line_end = data[pos..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map(|p| pos + p)
                    .unwrap_or(data.len());
                let line = &data[pos..line_end];
                pos = line_end + 1;

                if line.is_empty() {
                    continue;
                }

                // Check if this line is for our UID
                let is_our_uid = if let Some(colon) = line.iter().position(|&b| b == b':') {
                    let uid_str = &line[..colon];
                    let mut parsed_uid: u32 = 0;
                    let mut valid = !uid_str.is_empty();
                    for &b in uid_str {
                        if b >= b'0' && b <= b'9' {
                            parsed_uid = parsed_uid * 10 + (b - b'0') as u32;
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    valid && parsed_uid == uid
                } else {
                    false
                };

                if is_our_uid {
                    // Replace with our new entry
                    let (entry, elen) = format_wallpaper_entry(uid, wp_path);
                    let elen = elen.min(out.len() - out_pos);
                    out[out_pos..out_pos + elen].copy_from_slice(&entry[..elen]);
                    out_pos += elen;
                    replaced = true;
                } else {
                    // Keep other user's line
                    let llen = line.len().min(out.len() - out_pos - 1);
                    out[out_pos..out_pos + llen].copy_from_slice(&line[..llen]);
                    out_pos += llen;
                    if out_pos < out.len() {
                        out[out_pos] = b'\n';
                        out_pos += 1;
                    }
                }
            }
        }

        if !replaced {
            let (entry, elen) = format_wallpaper_entry(uid, wp_path);
            let elen = elen.min(out.len() - out_pos);
            out[out_pos..out_pos + elen].copy_from_slice(&entry[..elen]);
            out_pos += elen;
        }

        // Write back
        let wfd = fs::open(
            "/System/users/wallpapers",
            fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC,
        );
        if wfd != u32::MAX {
            fs::write(wfd, &out[..out_pos]);
            fs::close(wfd);
        }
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

        anyos_std::println!(
            "compositor: wallpaper loaded ({}x{} {})",
            src_w,
            src_h,
            format_name
        );
        true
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

    /// Draw the menubar layer.
    pub fn draw_menubar(&mut self) {
        let w = self.screen_width;
        let mb_h = menubar_height();
        let h = mb_h + 1;
        if let Some(pixels) = self.compositor.layer_pixels(self.menubar_layer_id) {
            let body = (mb_h * w) as usize;
            pixels[..body].fill(color_menubar_bg());
            pixels[body..body + w as usize].fill(color_menubar_border());

            // Render logo (white for dark mode, black for light mode)
            let logo = if is_light() {
                &self.logo_black
            } else {
                &self.logo_white
            };
            if !logo.is_empty() && self.logo_w > 0 && self.logo_h > 0 {
                let lx = 10i32;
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
                let (_, fh) = anyos_std::ui::window::font_measure(FONT_ID_BOLD, fs, "anyOS");
                let fy = ((mb_h as i32 - fh as i32) / 2).max(0);
                anyos_std::ui::window::font_render_buf(
                    FONT_ID_BOLD,
                    fs,
                    pixels,
                    w,
                    h,
                    10,
                    fy,
                    color_menubar_text(),
                    "anyOS",
                );
            }

            // Render system menu highlight if the system dropdown is open
            if self.menu_bar.system_menu_open {
                let highlight_w = crate::menu::types::SYSTEM_MENU_WIDTH as u32;
                for y in 0..mb_h {
                    for x in 0..highlight_w.min(w) {
                        let idx = (y * w + x) as usize;
                        if idx < pixels.len() {
                            pixels[idx] = crate::compositor::alpha_blend(
                                crate::menu::types::color_menubar_highlight(),
                                pixels[idx],
                            );
                        }
                    }
                }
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
        self.menubar_visible && self.fullscreen_window.is_none()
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
        self.compositor
            .set_layer_visible(self.menubar_layer_id, visible);
    }

    /// Update the clock display. Returns `true` if the minute changed and
    /// damage was added (caller should compose). Returns `false` if no change.
    pub fn update_clock(&mut self) -> bool {
        let mut time_buf = [0u8; 8];
        anyos_std::sys::time(&mut time_buf);
        let min = time_buf[5] as u32;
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

        self.screen_width = new_w;
        self.screen_height = new_h;
        self.publish_work_area();

        self.mouse_x = self.mouse_x.min(new_w as i32 - 1);
        self.mouse_y = self.mouse_y.min(new_h as i32 - 1);

        self.compositor.resize_layer(self.bg_layer_id, new_w, new_h);
        self.compositor
            .resize_layer(self.menubar_layer_id, new_w, menubar_height() + 1);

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
        self.publish_work_area();
        // Resize menubar layer to new scaled height.
        let sw = self.screen_width;
        self.compositor
            .resize_layer(self.menubar_layer_id, sw, menubar_height() + 1);

        self.menu_bar.recompute_status_positions(sw);

        // Resize every window layer — title bar height changed, so the
        // compositor-owned pixel buffer for each window needs to grow/shrink.
        for win in &self.windows {
            let new_full_h = win.full_height();
            self.compositor
                .resize_layer(win.layer_id, win.content_width, new_full_h);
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
            let cursor_moved =
                self.mouse_x != self.prev_cursor_x || self.mouse_y != self.prev_cursor_y;

            if cursor_moved || had_damage {
                self.draw_sw_cursor();
                let rect = Rect::new(self.mouse_x, self.mouse_y, CURSOR_W + 1, CURSOR_H + 1)
                    .clip_to_screen(self.screen_width, self.screen_height);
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
    anyos_std::sys::time(&mut time_buf);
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
        let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, fs, s);
        let tx = stride as i32 - tw as i32 - scale(10) as i32;
        let fy = ((mb_h as i32 - th as i32) / 2).max(0);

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
