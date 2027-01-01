//! Export table for libcompositor.dlib.
//!
//! Provides IPC-based window management via the compositor event channel.
//! Apps create windows backed by shared memory, draw directly to the surface,
//! and signal the compositor to composite via `present()`.

use crate::{lent, syscall};

// IPC protocol constants (must match compositor's ipc_protocol.rs)
const CMD_CREATE_WINDOW: u32 = 0x1001;
const CMD_DESTROY_WINDOW: u32 = 0x1002;
const CMD_PRESENT: u32 = 0x1003;
const CMD_SET_TITLE: u32 = 0x1004;
const CMD_TITLE_PART: u32 = 0x1037;
const CMD_MOVE_WINDOW: u32 = 0x1005;
const CMD_SET_MENU: u32 = 0x1006;
const CMD_ADD_STATUS_ICON: u32 = 0x1007;
const CMD_REMOVE_STATUS_ICON: u32 = 0x1008;
const CMD_UPDATE_MENU_ITEM: u32 = 0x1009;
const CMD_RESIZE_SHM: u32 = 0x100B;
const CMD_REGISTER_SUB: u32 = 0x100C;
const CMD_SET_BLUR_BEHIND: u32 = 0x100E;
const CMD_SET_WALLPAPER: u32 = 0x100F;
const CMD_CREATE_VRAM_WINDOW: u32 = 0x1010;
const CMD_SET_CLIPBOARD: u32 = 0x1011;
const CMD_GET_CLIPBOARD: u32 = 0x1012;
const CMD_CLIPBOARD_SEQUENCE: u32 = 0x104B;
const CMD_GET_WINDOW_POS: u32 = 0x1013;
const CMD_MINIMIZE_WINDOW: u32 = 0x1015;
const CMD_SHOW_NOTIFICATION: u32 = 0x1020;
const CMD_DISMISS_NOTIFICATION: u32 = 0x1021;
const CMD_SET_MODAL_OWNER: u32 = 0x1024;
const CMD_SET_FULLSCREEN_CAP: u32 = 0x1030;
const CMD_REQUEST_FULLSCREEN: u32 = 0x1031;
const CMD_EXIT_FULLSCREEN: u32 = 0x1032;
const RESP_WINDOW_CREATED: u32 = 0x2001;
const CREATE_WINDOW_TIMEOUT_MS: u32 = 30_000;
const RESP_VRAM_WINDOW_CREATED: u32 = 0x2004;
const RESP_VRAM_WINDOW_FAILED: u32 = 0x2005;
const RESP_WINDOW_POS: u32 = 0x2006;
const RESP_STATUS_ICON: u32 = 0x2007;
const RESP_NOTIFICATION_COPIED: u32 = 0x2008;
const RESP_CLIPBOARD_DATA: u32 = 0x2010;
const RESP_CLIPBOARD_SEQUENCE: u32 = 0x2011;
const RESP_FULLSCREEN_ENTERED: u32 = 0x2020;
const RESP_FULLSCREEN_EXITED: u32 = 0x2021;

const NUM_EXPORTS: u32 = 34;
const PENDING_EVENT_CAP: usize = 64;

static mut PENDING_EVENTS: [[u32; 5]; PENDING_EVENT_CAP] = [[0; 5]; PENDING_EVENT_CAP];
static mut PENDING_EVENT_HEAD: usize = 0;
static mut PENDING_EVENT_LEN: usize = 0;
static mut REPLY_CHANNEL_ID: u32 = 0;
static mut REPLY_SUB_ID: u32 = 0;
/// The thread under which the desktop knows this program.
static mut REPLY_TID: u32 = 0;

fn set_reply_channel_id(channel_id: u32) {
    unsafe {
        REPLY_CHANNEL_ID = channel_id;
    }
}

fn reply_channel_id() -> u32 {
    unsafe { REPLY_CHANNEL_ID }
}

fn make_reply_channel_name(tid: u32) -> ([u8; 32], u32) {
    let prefix = b"compositor.reply.";
    let mut name = [0u8; 32];
    let mut pos = 0usize;
    while pos < prefix.len() {
        name[pos] = prefix[pos];
        pos += 1;
    }

    if tid == 0 {
        name[pos] = b'0';
        pos += 1;
    } else {
        let mut digits = [0u8; 10];
        let mut n = tid;
        let mut d = 0usize;
        while n > 0 {
            digits[d] = b'0' + (n % 10) as u8;
            n /= 10;
            d += 1;
        }
        while d > 0 {
            d -= 1;
            name[pos] = digits[d];
            pos += 1;
        }
    }

    (name, pos as u32)
}

fn stash_pending_event(event: [u32; 5]) {
    unsafe {
        if PENDING_EVENT_LEN < PENDING_EVENT_CAP {
            let idx = (PENDING_EVENT_HEAD + PENDING_EVENT_LEN) % PENDING_EVENT_CAP;
            PENDING_EVENTS[idx] = event;
            PENDING_EVENT_LEN += 1;
        } else {
            PENDING_EVENTS[PENDING_EVENT_HEAD] = event;
            PENDING_EVENT_HEAD = (PENDING_EVENT_HEAD + 1) % PENDING_EVENT_CAP;
        }
    }
}

/// All windows on the UI thread share a single subscription. Preserve
/// asynchronous messages across synchronous requests, including a resize
/// arriving while a second window is being created.
fn poll_response(sub_id: u32, response: &mut [u32;5]) -> bool {
    while syscall::evt_chan_poll(reply_channel_id(), sub_id, response) {
        if response[0] >= 0x3000 || response[0] < 0x1000 {
            stash_pending_event(*response);
        } else if !lent::arrived(response) {
            return true;
        }
    }
    false
}

/// Sleep until the desktop sends something to this thread, 5 ms at most.
fn pause(sub_id: u32) {
    let start = syscall::uptime_ms();
    if syscall::evt_chan_wait(reply_channel_id(), sub_id, 5) == 0 && syscall::uptime_ms() == start {
        syscall::sleep(1); // the channel is gone
    }
}

/// Whether less than `ms` have passed since `start`.
fn within(start: u32, ms: u32) -> bool {
    syscall::uptime_ms().wrapping_sub(start) < ms
}

fn pending_event_matches(event: &[u32; 5], window_id: u32) -> bool {
    (event[0] >= 0x3000 && event[1] == window_id) || event[0] < 0x1000
}

fn take_pending_event(window_id: u32, out: *mut [u32; 5]) -> u32 {
    unsafe {
        let mut i = 0usize;
        while i < PENDING_EVENT_LEN {
            let idx = (PENDING_EVENT_HEAD + i) % PENDING_EVENT_CAP;
            if pending_event_matches(&PENDING_EVENTS[idx], window_id) {
                *out = PENDING_EVENTS[idx];

                let mut j = i;
                while j + 1 < PENDING_EVENT_LEN {
                    let dst = (PENDING_EVENT_HEAD + j) % PENDING_EVENT_CAP;
                    let src = (PENDING_EVENT_HEAD + j + 1) % PENDING_EVENT_CAP;
                    PENDING_EVENTS[dst] = PENDING_EVENTS[src];
                    j += 1;
                }
                PENDING_EVENT_LEN -= 1;
                if PENDING_EVENT_LEN == 0 {
                    PENDING_EVENT_HEAD = 0;
                }
                return 1;
            }
            i += 1;
        }
    }
    0
}

#[repr(C)]
pub struct LibcompositorExports {
    pub magic: [u8; 4],
    pub version: u32,
    pub num_exports: u32,
    pub _pad: u32,

    /// Initialize compositor connection.
    /// Returns channel_id (0 on failure). Fills out_sub_id.
    pub init: extern "C" fn(out_sub_id: *mut u32) -> u32,

    /// Create a window at position (x, y).
    /// x/y: pixel coordinates, or -1 for compositor auto-placement (CW_USEDEFAULT).
    /// Returns window_id (0 on failure). Fills out_shm_id and out_surface.
    pub create_window: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        flags: u32,
        out_shm_id: *mut u32,
        out_surface: *mut *mut u32,
    ) -> u32,

    /// Destroy a window.
    pub destroy_window: extern "C" fn(channel_id: u32, window_id: u32, shm_id: u32),

    /// Signal that window content has been updated.
    pub present: extern "C" fn(channel_id: u32, window_id: u32, shm_id: u32),

    /// Poll for a window event. Returns 1 if event available, 0 if not.
    pub poll_event: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        window_id: u32,
        buf: *mut [u32; 5],
    ) -> u32,

    /// Set window title (up to 12 ASCII chars).
    pub set_title:
        extern "C" fn(channel_id: u32, window_id: u32, title_ptr: *const u8, title_len: u32),

    /// Get screen dimensions.
    pub screen_size: extern "C" fn(out_w: *mut u32, out_h: *mut u32),

    /// Set desktop wallpaper by file path (via compositor IPC).
    pub set_wallpaper: extern "C" fn(channel_id: u32, path_ptr: *const u8, path_len: u32),

    /// Move a window to a new position.
    pub move_window: extern "C" fn(channel_id: u32, window_id: u32, x: i32, y: i32),

    /// Set a window's menu bar definition via SHM.
    /// menu_data points to a flat binary MenuBarDef, menu_len is its byte length.
    pub set_menu:
        extern "C" fn(channel_id: u32, window_id: u32, menu_data: *const u8, menu_len: u32),

    /// Register a 16x16 ARGB status icon in the menubar.
    pub add_status_icon: extern "C" fn(channel_id: u32, icon_id: u32, pixels: *const u32),

    /// Remove a status icon from the menubar.
    pub remove_status_icon: extern "C" fn(channel_id: u32, icon_id: u32),

    /// Update a menu item's flags (enable/disable/check).
    pub update_menu_item:
        extern "C" fn(channel_id: u32, window_id: u32, item_id: u32, new_flags: u32),

    /// Resize a window's SHM buffer (creates new SHM, notifies compositor).
    /// Returns the new SHM surface pointer (null on failure).
    pub resize_shm: extern "C" fn(
        channel_id: u32,
        window_id: u32,
        old_shm_id: u32,
        new_width: u32,
        new_height: u32,
        out_new_shm_id: *mut u32,
    ) -> *mut u32,

    /// Poll for any event (unfiltered — no window_id check).
    /// Returns 1 if event available, 0 if not.
    pub tray_poll_event: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        buf: *mut [u32; 5],
    ) -> u32,

    /// Enable/disable blur-behind on a window.
    /// radius=0 disables, radius>0 enables with given blur radius.
    pub set_blur_behind: extern "C" fn(channel_id: u32, window_id: u32, radius: u32),

    /// Create a VRAM-direct window at position (x, y).
    /// x/y: pixel coordinates, or -1 for compositor auto-placement (CW_USEDEFAULT).
    /// Returns window_id (0 on failure). Fills out_stride, out_surface.
    /// stride = pitch in pixels (not bytes) — use this as row stride.
    /// surface = pointer to mapped VRAM region (app writes pixels here).
    /// If GPU not available or VRAM exhausted, returns 0 (app should fall back to SHM).
    pub create_vram_window: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        flags: u32,
        out_stride: *mut u32,
        out_surface: *mut *mut u32,
    ) -> u32,

    /// Signal that a rectangular region of window content has been updated.
    /// Only the dirty rect (x, y, w, h) is copied to the compositor layer.
    pub present_rect: extern "C" fn(channel_id: u32, window_id: u32, shm_id: u32, x: u32, y: u32, w: u32, h: u32),

    /// Set clipboard contents. format: 0=text/plain, 1=text/uri-list.
    pub set_clipboard: extern "C" fn(channel_id: u32, data_ptr: *const u8, data_len: u32, format: u32),

    /// Get clipboard contents. Returns actual byte count (0 if empty).
    /// Writes clipboard data into out_ptr (up to out_cap bytes).
    /// out_format receives the clipboard format.
    pub get_clipboard: extern "C" fn(channel_id: u32, sub_id: u32, out_ptr: *mut u8, out_cap: u32, out_format: *mut u32) -> u32,

    /// Show a notification banner via the compositor.
    /// icon_ptr may be null (no icon). timeout_ms=0 means default (5s).
    pub show_notification: extern "C" fn(
        channel_id: u32,
        title_ptr: *const u8, title_len: u32,
        msg_ptr: *const u8, msg_len: u32,
        icon_ptr: *const u32,
        timeout_ms: u32, flags: u32,
    ),

    /// Dismiss a notification by its ID.
    pub dismiss_notification: extern "C" fn(channel_id: u32, notification_id: u32),

    /// Get a window's content area screen position.
    /// Returns 1 on success, 0 on failure/timeout.
    pub get_window_position: extern "C" fn(channel_id: u32, sub_id: u32, window_id: u32, out_x: *mut i32, out_y: *mut i32) -> u32,

    /// Minimize a window (move off-screen, save bounds for later restore).
    pub minimize_window: extern "C" fn(channel_id: u32, window_id: u32),

    /// Set a window as a modal child of another window.
    /// The modal window will stay above its owner and clicking the owner re-focuses the modal.
    /// owner_window_id=0 clears the modal relationship.
    pub set_modal_owner: extern "C" fn(channel_id: u32, modal_window_id: u32, owner_window_id: u32),

    /// Mark a window as fullscreen-capable.
    /// auto_enter=1: immediately enter fullscreen mode.
    pub set_fullscreen_capable: extern "C" fn(channel_id: u32, window_id: u32, auto_enter: u32),

    /// Request fullscreen mode for a window.
    /// want_direct_fb=1: request direct framebuffer access (for LibGL apps).
    /// Returns 1 on success (response received), 0 on timeout.
    /// On success, fills out_width, out_height, out_stride, out_fb_ptr.
    pub request_fullscreen: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        window_id: u32,
        want_direct_fb: u32,
        out_width: *mut u32,
        out_height: *mut u32,
        out_stride: *mut u32,
        out_fb_ptr: *mut usize,
    ) -> u32,

    /// Exit fullscreen mode for a window.
    pub exit_fullscreen: extern "C" fn(channel_id: u32, window_id: u32),

    /// Unused, keeps the position of the entries below. Only the compositor
    /// decides when its menu bar is visible.
    pub reserved_menubar: extern "C" fn(channel_id: u32, visible: u32),

    /// Return the compositor's acknowledgement, including tray-capacity errors.
    pub try_add_status_icon: extern "C" fn(channel_id: u32, icon_id: u32, pixels: *const u32) -> u32,

    /// Set the HTML companion of the text clipboard (call after `set_clipboard`).
    /// Any later `set_clipboard` discards it. Up to 16 MiB.
    pub set_clipboard_html: extern "C" fn(channel_id: u32, data_ptr: *const u8, data_len: u32),

    /// Get the HTML companion. Returns its full length (0 = none); at most
    /// `out_cap` bytes are written.
    pub get_clipboard_html: extern "C" fn(channel_id: u32, sub_id: u32, out_ptr: *mut u8, out_cap: u32) -> u32,

    /// Like `try_add_status_icon` for a square of 16 to 64 pixels, so that the
    /// icon stays sharp on scaled displays.
    pub add_sized_status_icon:
        extern "C" fn(channel_id: u32, icon_id: u32, pixels: *const u32, side: u32) -> u32,
    pub clipboard_sequence: extern "C" fn(channel_id: u32, sub_id: u32) -> u32,
}

#[link_section = ".exports"]
#[used]
#[no_mangle]
pub static LIBCOMPOSITOR_EXPORTS: LibcompositorExports = LibcompositorExports {
    magic: *b"DLIB",
    version: 1,
    num_exports: NUM_EXPORTS,
    _pad: 0,
    init: export_init,
    create_window: export_create_window,
    destroy_window: export_destroy_window,
    present: export_present,
    poll_event: export_poll_event,
    set_title: export_set_title,
    screen_size: export_screen_size,
    set_wallpaper: export_set_wallpaper,
    move_window: export_move_window,
    set_menu: export_set_menu,
    add_status_icon: export_add_status_icon,
    remove_status_icon: export_remove_status_icon,
    update_menu_item: export_update_menu_item,
    resize_shm: export_resize_shm,
    tray_poll_event: export_tray_poll_event,
    set_blur_behind: export_set_blur_behind,
    create_vram_window: export_create_vram_window,
    present_rect: export_present_rect,
    set_clipboard: export_set_clipboard,
    get_clipboard: export_get_clipboard,
    show_notification: export_show_notification,
    dismiss_notification: export_dismiss_notification,
    get_window_position: export_get_window_position,
    minimize_window: export_minimize_window,
    set_modal_owner: export_set_modal_owner,
    set_fullscreen_capable: export_set_fullscreen_capable,
    request_fullscreen: export_request_fullscreen,
    exit_fullscreen: export_exit_fullscreen,
    reserved_menubar: export_reserved_menubar,
    try_add_status_icon: export_try_add_status_icon,
    set_clipboard_html: export_set_clipboard_html,
    get_clipboard_html: export_get_clipboard_html,
    add_sized_status_icon: export_add_sized_status_icon,
    clipboard_sequence: export_clipboard_sequence,
};

// ── Export Implementations ───────────────────────────────────────────────────

extern "C" fn export_init(out_sub_id: *mut u32) -> u32 {
    // Find/create the compositor command channel.
    let name = b"compositor";
    let channel_id = syscall::evt_chan_create(name.as_ptr(), name.len() as u32);
    if channel_id == 0 {
        return 0;
    }

    // Every client owns a dedicated reply channel. The shared "compositor"
    // channel is command ingress only.
    let tid = syscall::get_tid();
    let (reply_name, reply_name_len) = make_reply_channel_name(tid);
    let reply_channel_id = syscall::evt_chan_create(reply_name.as_ptr(), reply_name_len);
    if reply_channel_id == 0 {
        return 0;
    }
    let sub_id = syscall::evt_chan_subscribe(reply_channel_id, 0);
    set_reply_channel_id(reply_channel_id);
    unsafe {
        REPLY_SUB_ID = sub_id;
        REPLY_TID = tid;
        *out_sub_id = sub_id;
    }

    // Register the dedicated reply channel with the compositor.
    let cmd: [u32; 5] = [CMD_REGISTER_SUB, tid, sub_id, reply_channel_id, 0];
    syscall::evt_chan_emit(channel_id, &cmd);

    channel_id
}

/// Maximum window dimension (16384 × 16384 = 1 GiB at 4 Bpp).
const MAX_WINDOW_DIM: u32 = 16384;

extern "C" fn export_create_window(
    channel_id: u32,
    sub_id: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    flags: u32,
    out_shm_id: *mut u32,
    out_surface: *mut *mut u32,
) -> u32 {
    // Clamp dimensions to sane limits and reject zero-sized windows.
    let width = width.min(MAX_WINDOW_DIM).max(1);
    let height = height.min(MAX_WINDOW_DIM).max(1);

    // Create SHM region for the window surface (content area only)
    let shm_size = match width.checked_mul(height).and_then(|n| n.checked_mul(4)) {
        Some(s) => s,
        None => return 0,
    };
    let shm_id = syscall::shm_create(shm_size);
    if shm_id == 0 {
        return 0;
    }

    // Map SHM into our address space
    let shm_addr = syscall::shm_map(shm_id);
    if shm_addr == 0 {
        syscall::shm_destroy(shm_id);
        return 0;
    }

    // Get our TID for the create command
    let tid = syscall::get_tid();

    // Pack position: -1 → CW_USEDEFAULT (0xFFFF), else clamp to u16
    let x_u16: u16 = if x < 0 { 0xFFFF } else { (x as u32).min(0xFFFE) as u16 };
    let y_u16: u16 = if y < 0 { 0xFFFF } else { (y as u32).min(0xFFFE) as u16 };

    // Send CREATE_WINDOW command to compositor
    // [CMD | (flags << 16), app_tid, (width << 16) | height, (x << 16) | y, shm_id]
    let cmd: [u32; 5] = [
        CMD_CREATE_WINDOW | (flags << 16),
        tid,
        (width << 16) | (height & 0xFFFF),
        ((x_u16 as u32) << 16) | (y_u16 as u32),
        shm_id,
    ];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Poll for RESP_WINDOW_CREATED — drain ALL queued events per iteration
    // to avoid stalling behind mouse/keyboard events for other windows.
    // The desktop can stand still for seconds while a session starts on a slow
    // disk. A program that gives up then keeps running without its window.
    let mut response = [0u32; 5];
    let start = syscall::uptime_ms();
    while within(start, CREATE_WINDOW_TIMEOUT_MS) {
        // Drain entire queue looking for our response
        while poll_response(sub_id, &mut response) {
            if response[0] == RESP_WINDOW_CREATED && response[3] == tid {
                let window_id = response[1];
                unsafe {
                    *out_shm_id = shm_id;
                    *out_surface = shm_addr as *mut u32;
                }
                return window_id;
            }
        }
        pause(sub_id);
    }

    // Timeout — clean up
    syscall::shm_unmap(shm_id);
    syscall::shm_destroy(shm_id);
    0
}

extern "C" fn export_destroy_window(channel_id: u32, window_id: u32, shm_id: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_DESTROY_WINDOW, window_id, tid, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Clean up SHM
    if shm_id > 0 {
        syscall::shm_unmap(shm_id);
        syscall::shm_destroy(shm_id);
    }
}

extern "C" fn export_present(channel_id: u32, window_id: u32, shm_id: u32) {
    let cmd: [u32; 5] = [CMD_PRESENT, window_id, shm_id, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_present_rect(channel_id: u32, window_id: u32, shm_id: u32, x: u32, y: u32, w: u32, h: u32) {
    // Clamp to u16 range to prevent silent truncation in the packed format.
    let x = x.min(0xFFFF);
    let y = y.min(0xFFFF);
    let w = w.min(0xFFFF);
    let h = h.min(0xFFFF);
    // Pack dirty rect: cmd[3] = (x << 16) | y, cmd[4] = (w << 16) | h
    let cmd: [u32; 5] = [CMD_PRESENT, window_id, shm_id, (x << 16) | y, (w << 16) | h];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_poll_event(
    channel_id: u32,
    sub_id: u32,
    window_id: u32,
    buf: *mut [u32; 5],
) -> u32 {
    let mut tmp = [0u32; 5];
    if take_pending_event(window_id, buf) != 0 {
        return 1;
    }

    // Drain the subscription queue until we find an event for our window
    // or a broadcast event (theme change, etc.).
    // Keep events for other windows sharing our subscription.
    while syscall::evt_chan_poll(reply_channel_id(), sub_id, &mut tmp) {
        if tmp[0] >= 0x3000 && tmp[1] == window_id {
            // Window-specific event (mouse, key, resize, etc.)
            unsafe { *buf = tmp; }
            return 1;
        } else if tmp[0] < 0x1000 {
            // Broadcast event (theme change, etc.) — no window_id filter
            unsafe { *buf = tmp; }
            return 1;
        }
        if tmp[0] >= 0x3000 {
            stash_pending_event(tmp);
        } else {
            lent::arrived(&tmp);
        }
    }
    0
}

extern "C" fn export_set_title(
    channel_id: u32,
    window_id: u32,
    title_ptr: *const u8,
    title_len: u32,
) {
    if title_len != 0 && title_ptr.is_null() {
        return;
    }
    // Preserve the single-event path for short captions. A longer UTF-8 title
    // is published only on receipt of its final chunk. No SHM or sleep needed.
    if title_len > 12 {
        let bytes = unsafe { core::slice::from_raw_parts(title_ptr, title_len.min(256) as usize) };
        let mut len = bytes.len();
        if title_len > 256 {
            while len != 0 && core::str::from_utf8(&bytes[..len]).is_err() {
                len -= 1;
            }
        }
        for (i, chunk) in bytes[..len].chunks(8).enumerate() {
            let mut payload = [0; 8];
            payload[..chunk.len()].copy_from_slice(chunk);
            let meta = ((len as u32) << 16) | (i as u32 * 8);
            let cmd = [CMD_TITLE_PART, window_id, meta,
                u32::from_le_bytes(payload[..4].try_into().unwrap()),
                u32::from_le_bytes(payload[4..].try_into().unwrap())];
            syscall::evt_chan_emit(channel_id, &cmd);
        }
        return;
    }
    // Pack title bytes into 3 u32 words (max 12 bytes)
    let mut packed = [0u32; 3];
    let len = (title_len as usize).min(12);
    for i in 0..len {
        let byte = unsafe { *title_ptr.add(i) };
        packed[i / 4] |= (byte as u32) << ((i % 4) * 8);
    }
    let cmd: [u32; 5] = [CMD_SET_TITLE, window_id, packed[0], packed[1], packed[2]];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_screen_size(out_w: *mut u32, out_h: *mut u32) {
    syscall::screen_size(out_w, out_h);
}

extern "C" fn export_set_wallpaper(channel_id: u32, path_ptr: *const u8, path_len: u32) {
    if path_ptr.is_null() || path_len == 0 || path_len > 255 {
        return;
    }

    // Create temp SHM and copy path as null-terminated string
    let shm_size = path_len + 1; // +1 for null terminator
    let shm_id = syscall::shm_create(shm_size);
    if shm_id == 0 {
        return;
    }
    let shm_addr = syscall::shm_map(shm_id);
    if shm_addr == 0 {
        syscall::shm_destroy(shm_id);
        return;
    }

    // Copy path into SHM with null terminator
    let dst = shm_addr as *mut u8;
    unsafe {
        core::ptr::copy_nonoverlapping(path_ptr, dst, path_len as usize);
        *dst.add(path_len as usize) = 0; // null terminator
    }

    // Send CMD_SET_WALLPAPER: [CMD, shm_id, app_tid, 0, 0]
    let cmd: [u32; 5] = [CMD_SET_WALLPAPER, shm_id, unsafe { REPLY_TID }, 0, 0];
    lent::send(channel_id, &cmd, shm_id);
}

extern "C" fn export_move_window(channel_id: u32, window_id: u32, x: i32, y: i32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_MOVE_WINDOW, window_id, tid, x as u32, y as u32];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_set_menu(
    channel_id: u32,
    window_id: u32,
    menu_data: *const u8,
    menu_len: u32,
) {
    if menu_data.is_null() || menu_len == 0 || menu_len > 64 * 1024 {
        return;
    }

    // Create temp SHM and copy menu data into it
    let shm_id = syscall::shm_create(menu_len);
    if shm_id == 0 {
        return;
    }
    let shm_addr = syscall::shm_map(shm_id);
    if shm_addr == 0 {
        syscall::shm_destroy(shm_id);
        return;
    }

    // Copy menu data into SHM
    let dst = shm_addr as *mut u8;
    unsafe {
        core::ptr::copy_nonoverlapping(menu_data, dst, menu_len as usize);
    }

    // Send CMD_SET_MENU: [CMD, window_id, shm_id, app_tid, 0]
    let cmd: [u32; 5] = [CMD_SET_MENU, window_id, shm_id, unsafe { REPLY_TID }, 0];
    lent::send(channel_id, &cmd, shm_id);
}

extern "C" fn export_add_status_icon(channel_id: u32, icon_id: u32, pixels: *const u32) {
    export_try_add_status_icon(channel_id, icon_id, pixels);
}

extern "C" fn export_try_add_status_icon(channel_id: u32, icon_id: u32, pixels: *const u32) -> u32 {
    export_add_sized_status_icon(channel_id, icon_id, pixels, 16)
}

extern "C" fn export_add_sized_status_icon(
    channel_id: u32,
    icon_id: u32,
    pixels: *const u32,
    side: u32,
) -> u32 {
    if pixels.is_null() || !(16..=64).contains(&side) {
        return 0;
    }

    let shm_id = syscall::shm_create(side * side * 4);
    if shm_id == 0 {
        return 0;
    }
    let shm_addr = syscall::shm_map(shm_id);
    if shm_addr == 0 {
        syscall::shm_destroy(shm_id);
        return 0;
    }

    // Copy pixel data into SHM
    let dst = shm_addr as *mut u32;
    unsafe {
        core::ptr::copy_nonoverlapping(pixels, dst, (side * side) as usize);
    }

    // Startup can delay the compositor by several frames. Keep the mapping
    // alive until the exact transfer is acknowledged. Other window events
    // are preserved by poll_response. Bound the wait if the server exits.
    let tid = syscall::get_tid();
    let sub_id = unsafe { REPLY_SUB_ID };
    let cmd: [u32; 5] = [CMD_ADD_STATUS_ICON, tid, icon_id, shm_id, 1 | side << 8];
    syscall::evt_chan_emit(channel_id, &cmd);
    let mut response = [0; 5];
    let mut accepted = 0;
    let start = syscall::uptime_ms();
    'wait: while within(start, 2000) {
        while poll_response(sub_id, &mut response) {
            if response[..4] == [RESP_STATUS_ICON, tid, icon_id, shm_id] {
                accepted = response[4];
                break 'wait;
            }
        }
        pause(sub_id);
    }
    syscall::shm_unmap(shm_id);
    syscall::shm_destroy(shm_id);
    accepted
}

extern "C" fn export_remove_status_icon(channel_id: u32, icon_id: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_REMOVE_STATUS_ICON, tid, icon_id, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_update_menu_item(
    channel_id: u32,
    window_id: u32,
    item_id: u32,
    new_flags: u32,
) {
    let cmd: [u32; 5] = [CMD_UPDATE_MENU_ITEM, window_id, item_id, new_flags, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_resize_shm(
    channel_id: u32,
    window_id: u32,
    old_shm_id: u32,
    new_width: u32,
    new_height: u32,
    out_new_shm_id: *mut u32,
) -> *mut u32 {
    // Clamp dimensions to sane limits and reject zero-sized windows.
    let new_width = new_width.min(MAX_WINDOW_DIM).max(1);
    let new_height = new_height.min(MAX_WINDOW_DIM).max(1);

    // Create new SHM region for the resized content area
    let shm_size = match new_width.checked_mul(new_height).and_then(|n| n.checked_mul(4)) {
        Some(s) => s,
        None => return core::ptr::null_mut(),
    };
    let new_shm_id = syscall::shm_create(shm_size);
    if new_shm_id == 0 {
        return core::ptr::null_mut();
    }

    // Map new SHM
    let new_shm_addr = syscall::shm_map(new_shm_id);
    if new_shm_addr == 0 {
        syscall::shm_destroy(new_shm_id);
        return core::ptr::null_mut();
    }

    // Tell compositor about the new SHM
    let cmd: [u32; 5] = [CMD_RESIZE_SHM, window_id, new_shm_id, new_width, new_height];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Unmap and destroy old SHM
    if old_shm_id > 0 {
        syscall::shm_unmap(old_shm_id);
        syscall::shm_destroy(old_shm_id);
    }

    unsafe {
        *out_new_shm_id = new_shm_id;
    }
    new_shm_addr as *mut u32
}

extern "C" fn export_tray_poll_event(
    channel_id: u32,
    sub_id: u32,
    buf: *mut [u32; 5],
) -> u32 {
    // The unfiltered event loop dispatches to all windows. Keep arrival
    // order by draining events stashed during synchronous operations first.
    unsafe {
        if PENDING_EVENT_LEN != 0 {
            *buf = PENDING_EVENTS[PENDING_EVENT_HEAD];
            PENDING_EVENT_HEAD = (PENDING_EVENT_HEAD + 1) % PENDING_EVENT_CAP;
            PENDING_EVENT_LEN -= 1;
            return 1;
        }
    }
    let mut tmp = [0u32; 5];
    while syscall::evt_chan_poll(reply_channel_id(), sub_id, &mut tmp) {
        if !lent::arrived(&tmp) {
            unsafe { *buf = tmp; }
            return 1;
        }
    }
    0
}

extern "C" fn export_set_blur_behind(channel_id: u32, window_id: u32, radius: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_SET_BLUR_BEHIND, window_id, tid, radius, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

/// Clipboard format of the HTML companion.
const CLIP_FORMAT_HTML: u32 = 2;
// Match anyos_std::ui::clipboard. URI lists and other formats stay bounded.
const CLIP_MAX_TEXT: u32 = 1024 * 1024;
const CLIP_FORMAT_SECRET: u32 = 3;
const CLIP_MAX_HTML: u32 = 16 * 1024 * 1024;

fn clipboard_send(channel_id: u32, data_ptr: *const u8, data_len: u32, format: u32, max: u32) {
    if data_ptr.is_null() || data_len == 0 || data_len > max {
        return;
    }

    let shm_id = syscall::shm_create(data_len);
    if shm_id == 0 {
        return;
    }
    let shm_addr = syscall::shm_map(shm_id);
    if shm_addr == 0 {
        syscall::shm_destroy(shm_id);
        return;
    }

    let dst = shm_addr as *mut u8;
    unsafe {
        core::ptr::copy_nonoverlapping(data_ptr, dst, data_len as usize);
    }

    let ui_thread = unsafe { REPLY_TID };
    let cmd: [u32; 5] = [CMD_SET_CLIPBOARD, shm_id, data_len, format, ui_thread];
    if ui_thread == 0 {
        // Large payloads need longer for the compositor to copy them out.
        return lent::send_unanswered(channel_id, &cmd, shm_id, if data_len > 1_000_000 { 200 } else { 32 });
    }
    lent::send(channel_id, &cmd, shm_id);

    // A program may end right after this, and its memory with it. So it waits
    // until the desktop has the data. Only the UI thread may take messages.
    let reads = syscall::get_tid() == ui_thread;
    let sub_id = unsafe { REPLY_SUB_ID };
    let start = syscall::uptime_ms();
    loop {
        // An answer to something else came too late, nobody waits for it.
        while reads && poll_response(sub_id, &mut [0; 5]) {}
        if !lent::is_lent(shm_id) || !within(start, 500) {
            break;
        }
        if reads {
            pause(sub_id);
        } else {
            syscall::sleep(1);
        }
    }
}

extern "C" fn export_set_clipboard(channel_id: u32, data_ptr: *const u8, data_len: u32, format: u32) {
    // Format 2 is reserved for the HTML companion (see set_clipboard_html).
    if format == CLIP_FORMAT_HTML {
        return;
    }
    let max = match format {
        0 | CLIP_FORMAT_SECRET => CLIP_MAX_TEXT,
        _ => 64 * 1024,
    };
    clipboard_send(channel_id, data_ptr, data_len, format, max);
}

extern "C" fn export_set_clipboard_html(channel_id: u32, data_ptr: *const u8, data_len: u32) {
    clipboard_send(channel_id, data_ptr, data_len, CLIP_FORMAT_HTML, CLIP_MAX_HTML);
}

/// Do not accept a late reply from an earlier request after a timeout.
extern "C" fn export_clipboard_sequence(channel_id: u32, sub_id: u32) -> u32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let request = NEXT.fetch_add(1, Ordering::Relaxed);
    let tid = syscall::get_tid();
    syscall::evt_chan_emit(channel_id, &[CMD_CLIPBOARD_SEQUENCE, tid, request, 0, 0]);
    let start = syscall::uptime_ms();
    let mut reply = [0; 5];
    while within(start, 250) {
        while poll_response(sub_id, &mut reply) {
            if reply[0] == RESP_CLIPBOARD_SEQUENCE && reply[2] == request && reply[4] == tid {
                return reply[1];
            }
        }
        pause(sub_id);
    }
    0
}

/// Fetch clipboard item `want` (0 = text, 2 = HTML companion).
fn clipboard_fetch(
    channel_id: u32,
    sub_id: u32,
    out_ptr: *mut u8,
    out_cap: u32,
    out_format: *mut u32,
    want: u32,
) -> u32 {
    if out_ptr.is_null() || out_cap == 0 {
        return 0;
    }

    let tid = syscall::get_tid();
    // Send request — shm_id field is 0 (compositor provides its own SHM).
    let cmd: [u32; 5] = [CMD_GET_CLIPBOARD, 0, out_cap, tid, want];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Poll for RESP_CLIPBOARD_DATA
    let mut response = [0u32; 5];
    let start = syscall::uptime_ms();
    while within(start, if want == 0 { 250 } else { 1000 }) {
        while poll_response(sub_id, &mut response) {
            if response[0] == RESP_CLIPBOARD_DATA && response[4] == tid {
                let comp_shm_id = response[1];
                let result_len = response[2];
                let format = response[3];
                if !out_format.is_null() {
                    unsafe { *out_format = format; }
                }
                let copy_len = (result_len as usize).min(out_cap as usize);
                if copy_len > 0 && comp_shm_id != 0 {
                    // Map compositor-owned SHM, copy data, unmap (do NOT destroy).
                    let shm_addr = syscall::shm_map(comp_shm_id);
                    if shm_addr != 0 {
                        // A delayed HTML reply can advertise the full document
                        // length even though only a prefix was requested.
                        if copy_len > syscall::shm_size(comp_shm_id) as usize {
                            syscall::shm_unmap(comp_shm_id);
                            continue;
                        }
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                shm_addr as *const u8,
                                out_ptr,
                                copy_len,
                            );
                        }
                        syscall::shm_unmap(comp_shm_id);
                    } else {
                        return 0;
                    }
                }
                return result_len;
            }
        }
        pause(sub_id);
    }

    // Timeout
    0
}

extern "C" fn export_get_clipboard(
    channel_id: u32,
    sub_id: u32,
    out_ptr: *mut u8,
    out_cap: u32,
    out_format: *mut u32,
) -> u32 {
    clipboard_fetch(channel_id, sub_id, out_ptr, out_cap, out_format, 0)
}

extern "C" fn export_get_clipboard_html(
    channel_id: u32,
    sub_id: u32,
    out_ptr: *mut u8,
    out_cap: u32,
) -> u32 {
    clipboard_fetch(channel_id, sub_id, out_ptr, out_cap, core::ptr::null_mut(), CLIP_FORMAT_HTML)
}

extern "C" fn export_create_vram_window(
    channel_id: u32,
    sub_id: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    flags: u32,
    out_stride: *mut u32,
    out_surface: *mut *mut u32,
) -> u32 {
    let tid = syscall::get_tid();

    // Pack position: -1 → CW_USEDEFAULT (0xFFFF), else clamp to u16
    let x_u16: u16 = if x < 0 { 0xFFFF } else { (x as u32).min(0xFFFE) as u16 };
    let y_u16: u16 = if y < 0 { 0xFFFF } else { (y as u32).min(0xFFFE) as u16 };

    // Send CMD_CREATE_VRAM_WINDOW to compositor
    // [CMD, app_tid, (width << 16) | height, (x << 16) | y, flags]
    let cmd: [u32; 5] = [
        CMD_CREATE_VRAM_WINDOW,
        tid,
        (width << 16) | (height & 0xFFFF),
        ((x_u16 as u32) << 16) | (y_u16 as u32),
        flags,
    ];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Poll for response
    let mut response = [0u32; 5];
    let start = syscall::uptime_ms();
    while within(start, 500) {
        while poll_response(sub_id, &mut response) {
            if response[3] == tid {
                if response[0] == RESP_VRAM_WINDOW_CREATED {
                    let window_id = response[1];
                    let stride_pixels = response[2];
                    let surface_va = response[4];

                    // The compositor already mapped VRAM into our address space.
                    // surface_va is the ready-to-use virtual address.
                    let surface_ptr = surface_va as *mut u32;

                    unsafe {
                        *out_stride = stride_pixels;
                        *out_surface = surface_ptr;
                    }
                    return window_id;
                } else if response[0] == RESP_VRAM_WINDOW_FAILED {
                    return 0; // VRAM allocation failed
                }
            }
        }
        pause(sub_id);
    }

    0 // Timeout
}

extern "C" fn export_show_notification(
    channel_id: u32,
    title_ptr: *const u8,
    title_len: u32,
    msg_ptr: *const u8,
    msg_len: u32,
    icon_ptr: *const u32,
    timeout_ms: u32,
    // 24 bits by which the sender knows it when the user clicks on it, 0: no report.
    number: u32,
) {
    if title_ptr.is_null() || title_len == 0 {
        return;
    }

    let title_len = title_len.min(64);
    let msg_len = if msg_ptr.is_null() { 0 } else { msg_len.min(128) };
    let has_icon = !icon_ptr.is_null();

    // Compute SHM layout size:
    // [title_len:u16, msg_len:u16, has_icon:u8, number:3, title..., msg..., (align4) icon...]
    let header = 8u32;
    let data_end = header + title_len + msg_len;
    let icon_start = if has_icon { (data_end + 3) & !3 } else { data_end };
    let total = if has_icon { icon_start + 1024 } else { data_end };

    let shm_id = syscall::shm_create(total);
    if shm_id == 0 {
        return;
    }
    let shm_addr = syscall::shm_map(shm_id);
    if shm_addr == 0 {
        syscall::shm_destroy(shm_id);
        return;
    }

    let dst = shm_addr as *mut u8;
    unsafe {
        // Header: title_len (u16 LE), msg_len (u16 LE), has_icon (u8), number (3 bytes)
        *dst.add(0) = title_len as u8;
        *dst.add(1) = (title_len >> 8) as u8;
        *dst.add(2) = msg_len as u8;
        *dst.add(3) = (msg_len >> 8) as u8;
        *dst.add(4) = if has_icon { 1 } else { 0 };
        core::ptr::copy_nonoverlapping(number.to_le_bytes().as_ptr(), dst.add(5), 3);

        // Title
        core::ptr::copy_nonoverlapping(title_ptr, dst.add(header as usize), title_len as usize);

        // Message
        if msg_len > 0 {
            core::ptr::copy_nonoverlapping(
                msg_ptr,
                dst.add((header + title_len) as usize),
                msg_len as usize,
            );
        }

        // Icon (16x16 ARGB = 256 u32 = 1024 bytes)
        if has_icon {
            core::ptr::copy_nonoverlapping(
                icon_ptr as *const u8,
                dst.add(icon_start as usize),
                1024,
            );
        }
    }

    // Keep ownership until notifyd has copied this exact payload. The
    // reply channel is private to the calling UI thread. Older daemons
    // ignore the final word, so the wait must remain bounded.
    let tid = syscall::get_tid();
    let cmd = [CMD_SHOW_NOTIFICATION, tid, shm_id, timeout_ms, reply_channel_id()];
    syscall::evt_chan_emit(channel_id, &cmd);
    let mut response = [0; 5];
    let sub_id = unsafe { REPLY_SUB_ID };
    let start = syscall::uptime_ms();
    'wait: while within(start, 500) {
        while poll_response(sub_id, &mut response) {
            if response[..3] == [RESP_NOTIFICATION_COPIED, tid, shm_id] {
                break 'wait;
            }
        }
        pause(sub_id);
    }
    syscall::shm_unmap(shm_id);
    syscall::shm_destroy(shm_id);
}

extern "C" fn export_dismiss_notification(channel_id: u32, notification_id: u32) {
    let cmd: [u32; 5] = [CMD_DISMISS_NOTIFICATION, notification_id, 0, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_get_window_position(
    channel_id: u32,
    sub_id: u32,
    window_id: u32,
    out_x: *mut i32,
    out_y: *mut i32,
) -> u32 {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_GET_WINDOW_POS, window_id, tid, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Poll for RESP_WINDOW_POS
    let mut response = [0u32; 5];
    let start = syscall::uptime_ms();
    while within(start, 250) {
        while poll_response(sub_id, &mut response) {
            if response[0] == RESP_WINDOW_POS && response[4] == tid {
                unsafe {
                    *out_x = response[2] as i32;
                    *out_y = response[3] as i32;
                }
                return 1;
            }
        }
        pause(sub_id);
    }
    0 // Timeout
}

extern "C" fn export_minimize_window(channel_id: u32, window_id: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_MINIMIZE_WINDOW, window_id, tid, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_set_modal_owner(channel_id: u32, modal_window_id: u32, owner_window_id: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_SET_MODAL_OWNER, modal_window_id, owner_window_id, tid, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_set_fullscreen_capable(channel_id: u32, window_id: u32, auto_enter: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_SET_FULLSCREEN_CAP, window_id, tid, auto_enter, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_request_fullscreen(
    channel_id: u32,
    sub_id: u32,
    window_id: u32,
    want_direct_fb: u32,
    out_width: *mut u32,
    out_height: *mut u32,
    out_stride: *mut u32,
    out_fb_ptr: *mut usize,
) -> u32 {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_REQUEST_FULLSCREEN, window_id, tid, want_direct_fb, 0];
    syscall::evt_chan_emit(channel_id, &cmd);

    // Poll for RESP_FULLSCREEN_ENTERED
    let mut response = [0u32; 5];
    let start = syscall::uptime_ms();
    while within(start, 500) {
        while poll_response(sub_id, &mut response) {
            if response[0] == RESP_FULLSCREEN_ENTERED && response[1] == window_id {
                let packed_size = response[2];
                let w = packed_size >> 16;
                let h = packed_size & 0xFFFF;
                let stride = response[3];
                let fb_ptr = response[4] as usize;
                unsafe {
                    *out_width = w;
                    *out_height = h;
                    *out_stride = stride;
                    *out_fb_ptr = fb_ptr;
                }
                return 1;
            }
        }
        pause(sub_id);
    }
    0 // Timeout
}

extern "C" fn export_exit_fullscreen(channel_id: u32, window_id: u32) {
    let tid = syscall::get_tid();
    let cmd: [u32; 5] = [CMD_EXIT_FULLSCREEN, window_id, tid, 0, 0];
    syscall::evt_chan_emit(channel_id, &cmd);
}

extern "C" fn export_reserved_menubar(_: u32, _: u32) {}
