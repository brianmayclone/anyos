//! Compositor access layer — reads libcompositor.dlib export table at 0x04380000.
//!
//! libanyui is a shared library (.so) that cannot link against libcompositor_client.
//! Instead, it reads the libcompositor.dlib export struct directly from its fixed
//! virtual address, just like uisys.rs reads from 0x04000000.

const LIBCOMPOSITOR_BASE: usize = 0x0438_0000;

/// Export table layout for libcompositor.dlib (matches libcompositor_client::raw).
#[repr(C)]
struct LibcompositorExports {
    magic: [u8; 4],
    version: u32,
    num_exports: u32,
    _pad: u32,

    init: extern "C" fn(out_sub_id: *mut u32) -> u32,

    create_window: extern "C" fn(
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

    destroy_window: extern "C" fn(channel_id: u32, window_id: u32, shm_id: u32),

    present: extern "C" fn(channel_id: u32, window_id: u32, shm_id: u32),

    poll_event:
        extern "C" fn(channel_id: u32, sub_id: u32, window_id: u32, buf: *mut [u32; 5]) -> u32,

    set_title: extern "C" fn(channel_id: u32, window_id: u32, title_ptr: *const u8, title_len: u32),

    screen_size: extern "C" fn(out_w: *mut u32, out_h: *mut u32),

    set_wallpaper: extern "C" fn(channel_id: u32, path_ptr: *const u8, path_len: u32),

    move_window: extern "C" fn(channel_id: u32, window_id: u32, x: i32, y: i32),

    set_menu: extern "C" fn(channel_id: u32, window_id: u32, menu_data: *const u8, menu_len: u32),

    add_status_icon: extern "C" fn(channel_id: u32, icon_id: u32, pixels: *const u32),

    remove_status_icon: extern "C" fn(channel_id: u32, icon_id: u32),

    update_menu_item: extern "C" fn(channel_id: u32, window_id: u32, item_id: u32, new_flags: u32),

    resize_shm: extern "C" fn(
        channel_id: u32,
        window_id: u32,
        old_shm_id: u32,
        new_width: u32,
        new_height: u32,
        out_new_shm_id: *mut u32,
    ) -> *mut u32,

    tray_poll_event: extern "C" fn(channel_id: u32, sub_id: u32, buf: *mut [u32; 5]) -> u32,

    set_blur_behind: extern "C" fn(channel_id: u32, window_id: u32, radius: u32),

    create_vram_window: extern "C" fn(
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

    present_rect:
        extern "C" fn(channel_id: u32, window_id: u32, shm_id: u32, x: u32, y: u32, w: u32, h: u32),

    set_clipboard: extern "C" fn(channel_id: u32, data_ptr: *const u8, data_len: u32, format: u32),

    get_clipboard: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        out_ptr: *mut u8,
        out_cap: u32,
        out_format: *mut u32,
    ) -> u32,

    show_notification: extern "C" fn(
        channel_id: u32,
        title_ptr: *const u8,
        title_len: u32,
        msg_ptr: *const u8,
        msg_len: u32,
        icon_ptr: *const u32,
        timeout_ms: u32,
        flags: u32,
    ),

    dismiss_notification: extern "C" fn(channel_id: u32, notification_id: u32),

    get_window_position: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        window_id: u32,
        out_x: *mut i32,
        out_y: *mut i32,
    ) -> u32,

    minimize_window: extern "C" fn(channel_id: u32, window_id: u32),

    set_modal_owner: extern "C" fn(channel_id: u32, modal_window_id: u32, owner_window_id: u32),

    set_fullscreen_capable: extern "C" fn(channel_id: u32, window_id: u32, auto_enter: u32),

    request_fullscreen: extern "C" fn(
        channel_id: u32,
        sub_id: u32,
        window_id: u32,
        want_direct_fb: u32,
        out_width: *mut u32,
        out_height: *mut u32,
        out_stride: *mut u32,
        out_fb_ptr: *mut usize,
    ) -> u32,

    exit_fullscreen: extern "C" fn(channel_id: u32, window_id: u32),

    reserved_menubar: usize,

    try_add_status_icon: usize,

    set_clipboard_html: extern "C" fn(channel_id: u32, data_ptr: *const u8, data_len: u32),

    get_clipboard_html:
        extern "C" fn(channel_id: u32, sub_id: u32, out_ptr: *mut u8, out_cap: u32) -> u32,
    add_sized_status_icon: usize,
    clipboard_sequence: Option<extern "C" fn(u32, u32) -> u32>,
}

fn exports() -> &'static LibcompositorExports {
    unsafe { &*(LIBCOMPOSITOR_BASE as *const LibcompositorExports) }
}

// ── Compositor event types (IPC protocol) ────────────────────────────

pub const EVT_KEY_DOWN: u32 = 0x3001;
pub const EVT_KEY_UP: u32 = 0x3002;
pub const EVT_MOUSE_DOWN: u32 = 0x3003;
pub const EVT_MOUSE_UP: u32 = 0x3004;
pub const EVT_MOUSE_SCROLL: u32 = 0x3005;
pub const EVT_RESIZE: u32 = 0x3006;
pub const EVT_WINDOW_CLOSE: u32 = 0x3007;
pub const EVT_MOUSE_MOVE: u32 = 0x300A;

/// High bit of the last payload word on captured motion, button and
/// scroll events. Motion carries signed dx/dy instead of screen positions.
pub const POINTER_LOCKED: u32 = 1 << 31;

pub const EVT_FRAME_ACK: u32 = 0x300B;
pub const EVT_FOCUS_LOST: u32 = 0x300C;
pub const EVT_FOCUS_GAINED: u32 = 0x3013;
pub const EVT_STATUS_ICON_CLICK: u32 = 0x3009;
pub const EVT_STATUS_ICON_SECONDARY: u32 = 0x3015;
pub const EVT_MENU_ITEM: u32 = 0x3008;
pub const EVT_FULLSCREEN_ENTER: u32 = 0x300D;
pub const RESP_FULLSCREEN_EXITED: u32 = 0x2021;
pub const EVT_FULLSCREEN_EXIT: u32 = 0x300E;
pub const EVT_WINDOW_MOVED: u32 = 0x300F;
pub const EVT_WINDOW_MAXIMIZED: u32 = 0x3014;
pub const EVT_DRAG_ENTER: u32 = 0x3020;
pub const EVT_DRAG_OVER: u32 = 0x3021;
pub const EVT_DRAG_LEAVE: u32 = 0x3022;
pub const EVT_DROP: u32 = 0x3023;
pub const EVT_DRAG_FEEDBACK: u32 = 0x3024;
pub const EVT_DRAG_END: u32 = 0x3025;

// ── High-level wrappers ──────────────────────────────────────────────

/// Initialize compositor connection. Returns channel_id (0 = failure).
pub fn init(out_sub_id: &mut u32) -> u32 {
    (exports().init)(out_sub_id)
}

/// Create a compositor window at position (x, y).
/// x/y: pixel coordinates, or -1 for compositor auto-placement (CW_USEDEFAULT).
/// Returns (window_id, shm_id, surface_ptr) or None.
pub fn create_window(
    channel_id: u32,
    sub_id: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    flags: u32,
) -> Option<(u32, u32, *mut u32)> {
    let mut shm_id: u32 = 0;
    let mut surface: *mut u32 = core::ptr::null_mut();
    let window_id = (exports().create_window)(
        channel_id,
        sub_id,
        x,
        y,
        width,
        height,
        flags,
        &mut shm_id,
        &mut surface,
    );
    if window_id == 0 || surface.is_null() {
        None
    } else {
        Some((window_id, shm_id, surface))
    }
}

/// Destroy a compositor window.
pub fn destroy_window(channel_id: u32, window_id: u32, shm_id: u32) {
    (exports().destroy_window)(channel_id, window_id, shm_id);
}

/// Signal the compositor that window content has been updated.
pub fn present(channel_id: u32, window_id: u32, shm_id: u32) {
    (exports().present)(channel_id, window_id, shm_id);
}

/// Signal the compositor that a specific region of the window content was updated.
/// The compositor will only copy and recomposite the dirty rectangle.
pub fn present_rect(channel_id: u32, window_id: u32, shm_id: u32, x: u32, y: u32, w: u32, h: u32) {
    (exports().present_rect)(channel_id, window_id, shm_id, x, y, w, h);
}

/// Poll for the next event. Returns true if an event was received.
/// Buffer layout: [event_type, window_id, arg1, arg2, arg3]
#[allow(dead_code)]
pub fn poll_event(channel_id: u32, sub_id: u32, window_id: u32, buf: &mut [u32; 5]) -> bool {
    (exports().poll_event)(channel_id, sub_id, window_id, buf) != 0
}

/// Poll the unfiltered subscription including events held by a synchronous
/// request in libcompositor. The UI loop dispatches these by window ID.
pub fn poll_any_event(channel_id: u32, sub_id: u32, event: &mut [u32; 5]) -> bool {
    (exports().tray_poll_event)(channel_id, sub_id, event) != 0
}

/// Set window title.
pub fn set_title(channel_id: u32, window_id: u32, title: &[u8]) {
    (exports().set_title)(channel_id, window_id, title.as_ptr(), title.len() as u32);
}

/// Move a window to a new position on screen.
pub fn move_window(channel_id: u32, window_id: u32, x: i32, y: i32) {
    (exports().move_window)(channel_id, window_id, x, y);
}

/// Resize a window's SHM buffer. Returns new (shm_id, surface_ptr) or None.
pub fn resize_shm(
    channel_id: u32,
    window_id: u32,
    old_shm_id: u32,
    new_width: u32,
    new_height: u32,
) -> Option<(u32, *mut u32)> {
    let mut new_shm_id: u32 = 0;
    let surface = (exports().resize_shm)(
        channel_id,
        window_id,
        old_shm_id,
        new_width,
        new_height,
        &mut new_shm_id,
    );
    if surface.is_null() {
        None
    } else {
        Some((new_shm_id, surface))
    }
}

/// Minimize a window (move off-screen with saved bounds for restore).
pub fn minimize_window(channel_id: u32, window_id: u32) {
    (exports().minimize_window)(channel_id, window_id);
}

/// Mark a window as fullscreen-capable.
/// auto_enter: if non-zero, immediately enter fullscreen mode.
pub fn set_fullscreen_capable(channel_id: u32, window_id: u32, auto_enter: u32) {
    (exports().set_fullscreen_capable)(channel_id, window_id, auto_enter);
}

/// Roll back a fullscreen request if the new shared surface cannot be allocated.
pub fn exit_fullscreen(channel_id: u32, window_id: u32) {
    (exports().exit_fullscreen)(channel_id, window_id);
}

/// Enable or disable blur-behind on a compositor window.
/// radius=0 disables blur, radius>0 enables with given kernel radius.
pub fn set_blur_behind(channel_id: u32, window_id: u32, radius: u32) {
    (exports().set_blur_behind)(channel_id, window_id, radius);
}

/// Get screen dimensions.
pub fn screen_size() -> (u32, u32) {
    let mut w: u32 = 0;
    let mut h: u32 = 0;
    (exports().screen_size)(&mut w, &mut h);
    (w, h)
}

/// Show a notification banner via the compositor.
pub fn show_notification(
    channel_id: u32,
    title: &[u8],
    message: &[u8],
    icon: *const u32,
    timeout_ms: u32,
    flags: u32,
) {
    (exports().show_notification)(
        channel_id,
        title.as_ptr(),
        title.len() as u32,
        message.as_ptr(),
        message.len() as u32,
        icon,
        timeout_ms,
        flags,
    );
}

/// Set a window as a modal child of another window.
/// owner_window_id=0 clears the modal relationship.
pub fn set_modal_owner(channel_id: u32, modal_window_id: u32, owner_window_id: u32) {
    (exports().set_modal_owner)(channel_id, modal_window_id, owner_window_id);
}

/// Keep a window above and centred over another one that stays usable.
pub fn keep_above(channel_id: u32, window_id: u32, owner_window_id: u32) {
    const CMD_SET_MODAL_OWNER: u32 = 0x1024;
    const OWNER_USABLE: u32 = 1;
    let cmd = [CMD_SET_MODAL_OWNER, window_id, owner_window_id, libsyscall::get_tid(), OWNER_USABLE];
    libsyscall::evt_chan_emit(channel_id, &cmd);
}

/// Fill the work area or return to the size before.
pub fn set_maximized(channel_id: u32, window_id: u32, on: bool) {
    const CMD_SET_MAXIMIZED: u32 = 0x1049;
    let cmd = [CMD_SET_MAXIMIZED, window_id, libsyscall::get_tid(), on as u32, 0];
    libsyscall::evt_chan_emit(channel_id, &cmd);
}

/// The user can not make the content of the window smaller than this.
pub fn set_least_size(channel_id: u32, window_id: u32, width: u32, height: u32) {
    const CMD_SET_LEAST_SIZE: u32 = 0x104A;
    let cmd = [CMD_SET_LEAST_SIZE, window_id, libsyscall::get_tid(), width, height];
    libsyscall::evt_chan_emit(channel_id, &cmd);
}

/// Get a window's content area screen position.
/// Returns (content_x, content_y) or (0, 0) on failure/timeout.
pub fn get_window_position(channel_id: u32, sub_id: u32, window_id: u32) -> (i32, i32) {
    let mut x: i32 = 0;
    let mut y: i32 = 0;
    (exports().get_window_position)(channel_id, sub_id, window_id, &mut x, &mut y);
    (x, y)
}

/// Request the compositor to focus our main window (by TID).
pub fn focus_by_tid(channel_id: u32, tid: u32) {
    let cmd: [u32; 5] = [0x100A, tid, 0, 0, 0]; // CMD_FOCUS_BY_TID
    libsyscall::evt_chan_emit(channel_id, &cmd);
}

/// Copy text to the system clipboard.
pub fn clipboard_set(text: &[u8]) {
    let st = crate::state();
    (exports().set_clipboard)(st.channel_id, text.as_ptr(), text.len() as u32, 0);
}

/// A text that nobody may keep, such as a password.
const CLIP_FORMAT_SECRET: u32 = anyos_std::ui::clipboard::SECRET;

/// Entry 34 is optional on older systems.
pub fn clipboard_sequence() -> u32 {
    let api = exports();
    if api.num_exports < 34 {
        return 0;
    }
    let st = crate::state();
    api.clipboard_sequence.map_or(0, |get| get(st.channel_id, st.sub_id))
}

const URI_LIST: u32 = anyos_std::ui::window::CLIPBOARD_URI_LIST;
pub const CLIPBOARD_LIMIT: usize = anyos_std::ui::clipboard::URI_BYTES;

pub fn clipboard_set_uri_list(data: &[u8]) {
    let st = crate::state();
    (exports().set_clipboard)(st.channel_id, data.as_ptr(), data.len() as u32, URI_LIST);
}

pub fn clipboard_uri_list() -> Option<alloc::vec::Vec<u8>> {
    let mut data = alloc::vec![0; CLIPBOARD_LIMIT];
    let (n, format) = read_item(&mut data);
    if n == 0 { return None; }
    data.truncate(n as usize);
    if format == URI_LIST {
        return Some(data);
    }
    if format == CLIP_FORMAT_SECRET {
        for byte in &mut data {
            unsafe { core::ptr::write_volatile(byte, 0) };
        }
    }
    None
}

/// Copy a text that clipboard histories must leave out.
pub fn clipboard_set_secret(text: &[u8]) {
    let st = crate::state();
    (exports().set_clipboard)(st.channel_id, text.as_ptr(), text.len() as u32, CLIP_FORMAT_SECRET);
}

/// Get text from the system clipboard. Returns None if empty.
pub fn clipboard_get() -> Option<alloc::vec::Vec<u8>> {
    clipboard_get_marked().map(|(text, _)| text)
}

/// The text, and whether it must not be kept.
pub fn clipboard_get_marked() -> Option<(alloc::vec::Vec<u8>, bool)> {
    let (data, format) = anyos_std::ui::clipboard::read_text(read_item);
    (!data.is_empty()).then_some((data, format == CLIP_FORMAT_SECRET))
}

fn read_item(buf: &mut [u8]) -> (u32, u32) {
    unsafe { read_into(buf.as_mut_ptr(), buf.len() as u32) }
}

/// The caller must supply space for capacity bytes. The desktop reports
/// only the number of bytes copied, even when the clipboard is larger.
pub unsafe fn read_into(out: *mut u8, capacity: u32) -> (u32, u32) {
    let st = crate::state();
    let mut format = 0;
    let len = (exports().get_clipboard)(
        st.channel_id, st.sub_id, out, capacity, &mut format,
    );
    (len, format)
}

/// Attach an HTML version to the text just set with [`clipboard_set`].
pub fn clipboard_set_html(html: &[u8]) {
    let st = crate::state();
    (exports().set_clipboard_html)(st.channel_id, html.as_ptr(), html.len() as u32);
}

/// HTML version of the current clipboard text, if the source provided one.
pub fn clipboard_get_html() -> Option<alloc::vec::Vec<u8>> {
    let st = crate::state();
    // Learn the size first (one byte), then fetch everything.
    let mut probe = [0u8; 1];
    let total = (exports().get_clipboard_html)(st.channel_id, st.sub_id, probe.as_mut_ptr(), 1) as usize;
    if total == 0 || total > 16 * 1024 * 1024 {
        return None;
    }
    let mut buf = alloc::vec![0u8; total];
    let got = (exports().get_clipboard_html)(st.channel_id, st.sub_id, buf.as_mut_ptr(), total as u32) as usize;
    if got == 0 {
        return None;
    }
    buf.truncate(got.min(total));
    Some(buf)
}

// ── Surface helpers ──────────────────────────────────────────────────

/// Fill a rectangle on a window's SHM surface.
#[allow(dead_code)]
pub fn fill_surface_rect(
    surface: *mut u32,
    sw: u32,
    sh: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    color: u32,
) {
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = ((x + w as i32) as u32).min(sw);
    let y1 = ((y + h as i32) as u32).min(sh);

    for row in y0..y1 {
        let start = (row * sw + x0) as usize;
        let count = (x1 - x0) as usize;
        unsafe {
            let slice = core::slice::from_raw_parts_mut(surface.add(start), count);
            slice.fill(color);
        }
    }
}

/// Blit ARGB pixel data to a window's SHM surface.
#[allow(dead_code)]
pub fn blit_to_surface(
    surface: *mut u32,
    sw: u32,
    sh: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    pixels: &[u32],
) {
    for row in 0..h {
        let dy = y + row as i32;
        if dy < 0 || dy >= sh as i32 {
            continue;
        }

        let src_start = (row * w) as usize;
        if src_start >= pixels.len() {
            continue;
        }

        let x0 = x.max(0);
        let x1 = (x + w as i32).min(sw as i32);
        if x0 >= x1 {
            continue;
        }

        let skip = (x0 - x) as usize;
        let count = (x1 - x0) as usize;
        if src_start + skip + count > pixels.len() {
            continue;
        }

        let dst_off = (dy as u32 * sw + x0 as u32) as usize;
        unsafe {
            core::ptr::copy_nonoverlapping(
                pixels.as_ptr().add(src_start + skip),
                surface.add(dst_off),
                count,
            );
        }
    }
}

// ── Tray icon ────────────────────────────────────────────────────────

/// Register or update a 16×16 ARGB tray icon.
pub fn add_status_icon(channel_id: u32, icon_id: u32, pixels: *const u32) {
    (exports().add_status_icon)(channel_id, icon_id, pixels);
}

/// Remove a tray icon.
pub fn remove_status_icon(channel_id: u32, icon_id: u32) {
    (exports().remove_status_icon)(channel_id, icon_id);
}

// ── Menu bar ─────────────────────────────────────────────────────────

/// Set a window's menu bar from a binary blob (MenuBarBuilder output).
pub fn set_menu(channel_id: u32, window_id: u32, data: *const u8, len: u32) {
    (exports().set_menu)(channel_id, window_id, data, len);
}

/// Update a menu item's flags (enable/disable/check).
pub fn update_menu_item(channel_id: u32, window_id: u32, item_id: u32, new_flags: u32) {
    (exports().update_menu_item)(channel_id, window_id, item_id, new_flags);
}
