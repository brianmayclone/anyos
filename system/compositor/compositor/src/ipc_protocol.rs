//! IPC protocol definitions for compositor ↔ app communication.
//!
//! Uses the anyOS event channel system (5 × u32 per event).
//! The compositor creates a channel named "compositor" and polls for commands.
//! Apps subscribe to the same channel to receive responses and input events.

// ── App → Compositor Commands ────────────────────────────────────────────────

pub(crate) use libdesktop::title_actions;

/// Create a window: [CMD | (flags << 16), app_tid, (width << 16) | height, (x << 16) | y, shm_id]
/// Width/height and x/y are packed as u16 pairs.
/// x = 0xFFFF (CW_USEDEFAULT) → compositor auto-places via cascading algorithm.
/// y = 0xFFFF (CW_USEDEFAULT) → compositor auto-places via cascading algorithm.
/// Compositor responds with RESP_WINDOW_CREATED.
pub const CMD_CREATE_WINDOW: u32 = 0x1001;

/// The command of a message. The upper half can hold flags.
pub fn command(message: &[u32; 5]) -> u32 {
    message[0] & 0xFFFF
}

/// Sentinel value for x/y: compositor decides the position (cascading auto-placement).
pub const CW_USEDEFAULT: u16 = 0xFFFF;

/// Destroy a window: [CMD, window_id, owner_tid, 0, 0]
pub const CMD_DESTROY_WINDOW: u32 = 0x1002;

/// Present (window content updated): [CMD, window_id, shm_id, 0, 0]
/// Compositor marks the window layer dirty for recomposition.
pub const CMD_PRESENT: u32 = 0x1003;

/// Set window title (packed ASCII): [CMD, window_id, chars[0..3], chars[4..7], chars[8..11]]
/// Up to 12 ASCII characters, null-terminated.
pub const CMD_SET_TITLE: u32 = 0x1004;
/// UTF-8 title chunk: [CMD, window_id, (total_bytes << 16) | offset, data0, data1].
/// Little endian, up to 256 bytes. An offset of zero starts a new title.
pub const CMD_TITLE_PART: u32 = 0x1037;

/// Move a window: [CMD, window_id, owner_tid, x (as i32), y (as i32)]
pub const CMD_MOVE_WINDOW: u32 = 0x1005;

// ── Compositor → App Responses ───────────────────────────────────────────────

/// Window created: [RESP, window_id, shm_id, app_tid, 0]
pub const RESP_WINDOW_CREATED: u32 = 0x2001;

/// Window destroyed: [RESP, window_id, app_tid, 0, 0]
pub const RESP_WINDOW_DESTROYED: u32 = 0x2002;

/// Shared memory read: [RESP, shm_id, 0, app_tid, 0]
/// Answers CMD_SET_MENU, CMD_SET_WALLPAPER and CMD_SET_CLIPBOARD that name a
/// thread. The app can free the memory now.
pub const RESP_SHM_READ: u32 = 0x2003;

/// VRAM window created: [RESP, window_id, stride_pixels, app_tid, surface_va]
/// stride_pixels = fb_pitch/4 (the row stride for the VRAM surface).
/// surface_va = user virtual address of the VRAM surface (ready to write pixels).
/// App writes ARGB pixels to surface_va using stride_pixels as row stride.
pub const RESP_VRAM_WINDOW_CREATED: u32 = 0x2004;

/// VRAM window creation failed: [RESP, 0, 0, app_tid, 0]
/// Not enough off-screen VRAM or GPU not available. App should fall back to SHM.
pub const RESP_VRAM_WINDOW_FAILED: u32 = 0x2005;

/// Clipboard data response: [RESP, shm_id, len, format, requester_tid]
/// Sent in response to CMD_GET_CLIPBOARD. shm_id is compositor-owned; the app
/// maps it (read-only), copies the data, and unmaps — but does NOT destroy it.
/// len=0 means clipboard is empty.
pub const RESP_CLIPBOARD_DATA: u32 = 0x2010;
/// [RESP, sequence, request, supported flags, requester_tid]
pub const RESP_CLIPBOARD_SEQUENCE: u32 = 0x2011;
pub const CLIPBOARD_TAGGED_READS: u32 = 1;
/// [RESP, shm_id, len, format, request] on the requester's reply channel.
pub const RESP_CLIPBOARD_TAGGED: u32 = 0x2012;

/// Fullscreen entered: [RESP, window_id, (width << 16) | height, stride, fb_ptr_or_0]
/// fb_ptr=0 means SHM compositing mode (no direct framebuffer).
/// fb_ptr>0 means direct framebuffer virtual address (for libgl).
pub const RESP_FULLSCREEN_ENTERED: u32 = 0x2020;

/// Fullscreen exited: [RESP, window_id, 0, 0, 0]
/// Sent after the compositor restores the original window bounds.
pub const RESP_FULLSCREEN_EXITED: u32 = 0x2021;

/// Window position response: [RESP, window_id, content_x (as u32), content_y (as u32), requester_tid]
/// content_x/content_y are the screen coordinates of the window's content area top-left.
pub const RESP_WINDOW_POS: u32 = 0x2006;

/// [RESP, app_tid, icon_id, shm_id, accepted]. Sent after the compositor
/// releases its temporary mapping when the client requests acknowledgement.
pub const RESP_STATUS_ICON: u32 = 0x2007;

// ── Compositor → App Input Events ────────────────────────────────────────────

/// Key down: [EVT, window_id, scancode, char_code, modifiers]
pub const EVT_KEY_DOWN: u32 = 0x3001;

/// Key up: [EVT, window_id, scancode, char_code, modifiers]
pub const EVT_KEY_UP: u32 = 0x3002;

/// Mouse down: [EVT, window_id, local_x, local_y, buttons]
pub const EVT_MOUSE_DOWN: u32 = 0x3003;

/// Mouse up: [EVT, window_id, local_x, local_y, 0]
pub const EVT_MOUSE_UP: u32 = 0x3004;

/// Mouse scroll: [EVT, window_id, dz (signed), 0, 0]
pub const EVT_MOUSE_SCROLL: u32 = 0x3005;

/// Resize: [EVT, window_id, new_width, new_height, 0]
pub const EVT_RESIZE: u32 = 0x3006;

/// Window close requested: [EVT, window_id, 0, 0, 0]
pub const EVT_WINDOW_CLOSE: u32 = 0x3007;

// ── App → Compositor: Menu & Status Icon Commands ───────────────────────────

/// Set a window's menu bar definition via SHM.
/// [CMD, window_id, shm_id, app_tid, 0]
/// The SHM region contains a flat MenuBarDef (MENU). An optional prefix
/// of two little-endian u32s requests keyboard activation on this update:
/// 0x59454B4D ("MKEY"), then a zero-based index in the supplied definition
/// before desktop additions, or u32::MAX for the usual F10 action.
/// Only the focused menu owner can activate a menu. The prefix is not stored.
/// Compositor reads and parses the SHM, then answers app_tid with RESP_SHM_READ.
pub const CMD_SET_MENU: u32 = 0x1006;

/// Register a status icon in the menubar.
/// [CMD, app_tid, icon_id, shm_id, request_ack]
/// SHM contains 16x16 ARGB pixel data (16*16*4 = 1024 bytes).
pub const CMD_ADD_STATUS_ICON: u32 = 0x1007;

/// Remove a status icon from the menubar.
/// [CMD, app_tid, icon_id, 0, 0]
pub const CMD_REMOVE_STATUS_ICON: u32 = 0x1008;

/// Update a menu item's flags (enable/disable/check).
/// [CMD, window_id, item_id, new_flags, 0]
/// No SHM required — fits in 5 words.
pub const CMD_UPDATE_MENU_ITEM: u32 = 0x1009;

/// Focus a window by its owner TID.
/// [CMD, owner_tid, 0, 0, 0]
/// If a window with the given owner TID exists, focus and raise it.
pub const CMD_FOCUS_BY_TID: u32 = 0x100A;

/// Notify compositor of a new (resized) SHM for a window.
/// [CMD, window_id, new_shm_id, new_width, new_height]
/// App creates the new SHM, compositor maps it and unmaps the old one.
pub const CMD_RESIZE_SHM: u32 = 0x100B;

/// Register an app's dedicated reply channel for targeted event delivery.
/// [CMD, app_tid, reply_sub_id, reply_channel_id, 0]
/// Sent by the DLL during init. The shared "compositor" channel is command
/// ingress only; responses, input events and frame ACKs go to this reply target.
pub const CMD_REGISTER_SUB: u32 = 0x100C;

/// Set system theme (dark/light).
/// [CMD, theme_value, 0, 0, 0]   theme_value: 0=dark, 1=light
/// Compositor writes to shared DLL page and triggers repaint.
pub const CMD_SET_THEME: u32 = 0x100D;

/// Enable/disable blur-behind on a window.
/// [CMD, window_id, radius, 0, 0]
/// radius=0 disables blur. radius>0 enables blur with given kernel radius.
/// The compositor blurs the composited background behind the window layer
/// before alpha-blending the window on top (frosted glass effect).
pub const CMD_SET_BLUR_BEHIND: u32 = 0x100E;

/// Create a VRAM-direct window (app renders directly to off-screen VRAM).
/// [CMD, app_tid, width, height, flags]
/// Compositor allocates off-screen VRAM, maps it into the app's address space,
/// and responds with RESP_VRAM_WINDOW_CREATED containing the VRAM surface info.
/// On failure, responds with RESP_VRAM_WINDOW_FAILED (app should fall back to SHM).
pub const CMD_CREATE_VRAM_WINDOW: u32 = 0x1010;

/// Set desktop wallpaper by file path.
/// [CMD, shm_id, app_tid, 0, 0]
/// SHM contains a null-terminated UTF-8 path string (e.g. "/media/wallpapers/mountains.jpg").
/// Compositor maps SHM, reads path, loads wallpaper, unmaps SHM, damages all,
/// answers app_tid with RESP_SHM_READ.
pub const CMD_SET_WALLPAPER: u32 = 0x100F;

/// Set clipboard contents.
/// [CMD, shm_id, len, format, app_tid]
/// SHM contains raw clipboard data (text or binary). Compositor copies data internally
/// and answers app_tid with RESP_SHM_READ.
/// format: 0 = text/plain, 1 = text/uri-list
pub const CMD_SET_CLIPBOARD: u32 = 0x1011;

/// Get clipboard contents.
/// [CMD, request, capacity, requester_tid, desired_format]
/// Zero requests the legacy response with TID. Nonzero requests are echoed
/// in RESP_CLIPBOARD_TAGGED. The compositor writes clipboard data into its
/// own reply region per requesting thread. Map, copy and unmap before
/// the next request on that thread and within the client timeout.
pub const CMD_GET_CLIPBOARD: u32 = 0x1012;
pub const CMD_CLIPBOARD_SEQUENCE: u32 = 0x104B;

/// Clipboard format of the HTML companion item. Set with CMD_SET_CLIPBOARD
/// (format 2, after the text) and fetched with CMD_GET_CLIPBOARD where
/// cmd[4] = 2 (the response then reports the full length even if it exceeds
/// the requested capacity). Any text set clears it.
pub const CLIPBOARD_FORMAT_HTML: u32 = 2;
// Format 3 is a text like format 0 that nobody may keep, such as a password.
// The desktop only passes it on. Clipboard histories leave it out.

// ── App → Compositor: Notification Commands ──────────────────────────────

/// Show a notification banner.
/// [CMD, sender_tid, shm_id, timeout_ms, flags]
/// SHM layout: [title_len: u16, msg_len: u16, has_icon: u8, number: 3 bytes,
///              title_bytes..., msg_bytes..., icon_pixels (16×16 ARGB if has_icon)]
pub const CMD_SHOW_NOTIFICATION: u32 = 0x1020;

/// Dismiss a notification by ID.
/// [CMD, notification_id, 0, 0, 0]
pub const CMD_DISMISS_NOTIFICATION: u32 = 0x1021;

/// Get a window's content area screen position.
/// [CMD, window_id, requester_tid, 0, 0]
/// Compositor responds with RESP_WINDOW_POS containing content_x, content_y.
pub const CMD_GET_WINDOW_POS: u32 = 0x1013;

/// Hide all windows of a given TID (move off-screen with saved bounds).
/// [CMD, owner_tid, 0, 0, 0]
/// Windows are moved to (-10000, -10000) and their original position is saved
/// in `saved_bounds` so CMD_FOCUS_BY_TID can restore them later.
pub const CMD_HIDE_BY_TID: u32 = 0x1014;

/// Minimize a single window by window_id (move off-screen with saved bounds).
/// [CMD, window_id, owner_tid, 0, 0]
/// The window is moved to (-10000, -10000). CMD_FOCUS_BY_TID restores it.
pub const CMD_MINIMIZE_WINDOW: u32 = 0x1015;

/// Set font smoothing mode.
/// [CMD, mode, 0, 0, 0]   mode: 0 = none, 1 = greyscale AA, 2 = subpixel LCD
/// Compositor writes to shared DLL page, persists to compositor.conf,
/// and broadcasts EVT_FONT_SMOOTHING_CHANGED.
pub const CMD_SET_FONT_SMOOTHING: u32 = 0x1016;

/// Set DPI scale factor.
/// [CMD, scale_percent, 0, 0, 0]
/// scale_percent: 100–300 in steps of 25 (100 = 1x, 200 = 2x, 300 = 3x).
/// Compositor writes to shared DLL page, persists to compositor.conf,
/// and broadcasts EVT_SCALE_CHANGED.
pub const CMD_SET_SCALE: u32 = 0x1017;

/// Set the mouse cursor shape for a window.
/// [CMD, window_id, cursor_shape, 0, 0]
/// cursor_shape: 0=Arrow, 1=ResizeEW, 2=ResizeNS, 3=ResizeNWSE, 4=ResizeNESW, 5=Move
pub const CMD_SET_CURSOR: u32 = 0x1018;

/// Reload keyboard shortcuts from compositor.conf: [CMD, 0, 0, 0, 0]
/// Sent by the Settings app after editing the [shortcuts] section.
pub const CMD_RELOAD_SHORTCUTS: u32 = 0x1019;

/// Inject a synthetic key event into the focused window.
/// [CMD, scancode, char_val, is_down (1=down/0=up), modifiers]
/// vncd maps RFB KeySyms → (scancode, char_val) before emitting this command.
/// Sent by vncd after successful authentication to relay keyboard input.
pub const CMD_INJECT_KEY: u32 = 0x1022;

/// Inject a synthetic pointer (mouse) event and move the cursor.
/// [CMD, x (abs screen coords), y (abs screen coords), buttons_mask, 0]
/// buttons_mask: bit 0 = left, bit 1 = middle, bit 2 = right (RFB convention).
/// Sent by vncd to relay VNC client pointer events into the desktop.
pub const CMD_INJECT_POINTER: u32 = 0x1023;

/// Set a window as a modal child of another window.
/// [CMD, modal_window_id, owner_window_id, requester_tid, flags]
/// The modal window will stay above its owner and clicking the owner re-focuses the modal.
/// With OWNER_USABLE it only stays above: the owner keeps its input. The
/// window is then centred over its owner.
/// owner_window_id=0 clears the modal relationship.
pub const CMD_SET_MODAL_OWNER: u32 = 0x1024;
pub const OWNER_USABLE: u32 = 1;

// ── App → Compositor: Fullscreen Commands ─────────────────────────────

/// Mark a window as fullscreen-capable.
/// [CMD, window_id, owner_tid, flags (bit 0: enter immediately, bit 1: keep Escape), 0]
/// A window that keeps Escape receives the key in fullscreen. Alt+Enter, Alt+Tab
/// and Ctrl+Alt+Delete still leave it.
pub const CMD_SET_FULLSCREEN_CAP: u32 = 0x1030;

/// Request fullscreen mode for a window.
/// [CMD, window_id, owner_tid, want_direct_fb (0=SHM, 1=direct framebuffer), 0]
/// Compositor responds with RESP_FULLSCREEN_ENTERED.
/// want_direct_fb=1: compositor maps framebuffer into app's address space (for libgl).
pub const CMD_REQUEST_FULLSCREEN: u32 = 0x1031;

/// Exit fullscreen mode for a window.
/// [CMD, window_id, owner_tid, 0, 0]
/// Compositor restores saved window bounds and responds with RESP_FULLSCREEN_EXITED.
pub const CMD_EXIT_FULLSCREEN: u32 = 0x1032;

/// Flush a region of the display after direct framebuffer writes.
/// [CMD, x, y, w, h]
/// Only valid when the window has direct framebuffer access.
pub const CMD_FLUSH_DISPLAY: u32 = 0x1033;

/// Request a list of all window owner TIDs.
/// [CMD, requester_tid, 0, 0, 0]
/// Compositor responds with EVT_WINDOW_LIST_ENTRY for each unique owner TID,
/// followed by EVT_WINDOW_LIST_END. Responses are targeted to the requester's
/// subscription ID.
pub const CMD_LIST_WINDOW_TIDS: u32 = 0x1034;

/// Request the current global mouse cursor position.
/// [CMD, reply_sub_id, reply_channel_id, 0, 0]
/// Compositor responds with EVT_CURSOR_POS on that reply target.
pub const CMD_GET_CURSOR_POS: u32 = 0x1035;

/// [CMD, dock_tid, edge (bottom/left/right), logical inset, 0].
/// A hidden dock releases its reservation by setting the inset to zero.
pub const CMD_SET_DOCK_AREA: u32 = 0x1038;

/// [CMD, dock_tid, program_tid, logical place along the Dock's edge, 0].
/// Where a minimized window goes. Program 0 starts a new list.
pub const CMD_SET_DOCK_SLOT: u32 = 0x104D;

/// [cmd, window, owner, x | y<<14 | radius_low<<28, w | h<<14 | radius_high<<28]
pub const CMD_SET_GLASS: u32 = 0x103B;
/// [cmd, mode, blur, 0, 0]. u32::MAX leaves a field unchanged.
pub const CMD_GLASS_POLICY: u32 = 0x103A;
/// [command, owner_tid, listed, 0, 0]. Only for single-window task hosts.
pub const CMD_SET_TASK_VISIBILITY: u32 = 0x103C;
/// Single-window owner command: [cmd, tid, frame, show, traits]. A frame of
/// 1 requests decorations, 2 client chrome, 3 a client caption with buttons.
/// Show 1 restores, 2 maximizes, 3 starts a held pointer drag, 4 toggles zoom,
/// 5 brings a hidden window to the front and leaves the focus where it is.
/// Traits: TASK_FRAME_TRAITS and the WIN_FLAG_* bits for not resizable, no
/// minimize, no maximize, no focus on click and alpha hit test (a bare popup
/// without a shadow). Zero leaves the corresponding property unchanged.
pub const TASK_FRAME_TRAITS: u32 = 0x8000_0000;
pub const CMD_SET_TASK_FRAME: u32 = 0x103D;
/// Reload the current user's animation preference. No caller-supplied policy.
pub const CMD_REFRESH_MOTION: u32 = 0x103E;
/// Reload input preferences from the signed-in profile. No payload.
pub const CMD_REFRESH_INPUT: u32 = 0x103F;
/// Reload the language of the signed-in profile. No payload.
pub const CMD_REFRESH_LANGUAGE: u32 = 0x1045;
/// Single-window owner command: [cmd, tid, inside, 0, 0]. The window now lives
/// inside a window of another process. The kernel supplies relation and place.
pub const CMD_SET_EMBEDDED: u32 = 0x1046;
/// Single-window owner command: [cmd, tid, owner_tid, disabled, 0]. The window
/// stays above the one of `owner_tid` (0: none), which another process may
/// show. A disabled window leaves clicks and focus to the windows it owns.
pub const CMD_SET_HOST_OWNER: u32 = 0x1048;
/// [command, window_id, owner_tid, on, 0]. As with the green button: the
/// window fills the work area or gets back the size it had before.
pub const CMD_SET_MAXIMIZED: u32 = 0x1049;
/// [command, window_id, owner_tid, width, height]. The user can not make the
/// content smaller than this, in logical pixels.
pub const CMD_SET_LEAST_SIZE: u32 = 0x104A;
/// Reload which graphics card the signed-in user wants for programs. No payload.
pub const CMD_REFRESH_GRAPHICS_CARD: u32 = 0x104C;
/// Ask every program to close, as its own close button does. Those with unsaved
/// work ask the user. For a restart that cannot wait for somebody. Only after
/// `process::allow_close_all`. No payload.
pub const CMD_ASK_CLOSE: u32 = 0x104E;

// ── Compositor → App: Notification Events ────────────────────────────────

/// Notification clicked by user: [EVT, number, sender_tid, 0, 0]. The number is
/// the one of its sender. Without a number there is no event.
pub const EVT_NOTIFICATION_CLICK: u32 = 0x3010;

/// Notification dismissed: [EVT, notification_id, sender_tid, reason, 0]
/// reason: 0 = timeout, 1 = user click, 2 = programmatic dismiss
pub const EVT_NOTIFICATION_DISMISSED: u32 = 0x3011;

/// Theme changed notification (compositor → apps via channel).
/// [EVT, new_theme, old_theme, 0, 0]
pub const EVT_THEME_CHANGED: u32 = 0x0050;

/// Font smoothing changed notification (compositor → apps via channel).
/// [EVT, new_mode, 0, 0, 0]
/// mode: 0 = none, 1 = greyscale AA, 2 = subpixel LCD
pub const EVT_FONT_SMOOTHING_CHANGED: u32 = 0x0051;

/// DPI scale factor changed notification (compositor → apps via channel).
/// [EVT, new_scale, old_scale, 0, 0]
/// scale: 100–300 in steps of 25.
pub const EVT_SCALE_CHANGED: u32 = 0x0052;

// ── Compositor → App: Menu & Status Icon Events ─────────────────────────────

/// Menu item selected: [EVT, window_id, menu_index, item_id, 0]
pub const EVT_MENU_ITEM: u32 = 0x3008;

/// Status icon clicked: [EVT, window_id or 0, icon_id, screen_x, screen_y]
pub const EVT_STATUS_ICON_CLICK: u32 = 0x3009;

/// The next click on this status icon is one with the secondary button:
/// [EVT, window_id or 0, icon_id, 0, 0]
pub const EVT_STATUS_ICON_SECONDARY: u32 = 0x3015;

/// Mouse move: [EVT, window_id, local_x, local_y, 0]
pub const EVT_MOUSE_MOVE: u32 = 0x300A;

/// High bit of the last payload word on captured motion, button and
/// scroll events. Motion carries signed dx/dy instead of screen positions.
pub const POINTER_LOCKED: u32 = 1 << 31;


/// Frame acknowledgment: [EVT, window_id, 0, 0, 0]
/// Sent by the render thread after compositing a window's content to screen
/// (i.e. after VSync — RESOURCE_FLUSH completion on VirtIO-GPU).
/// Apps use this for back-pressure: don't present a new frame until ACK.
pub const EVT_FRAME_ACK: u32 = 0x300B;

/// Focus lost: [EVT, window_id, 0, 0, 0]
/// Sent when a window loses focus (another window was clicked or desktop background).
pub const EVT_FOCUS_LOST: u32 = 0x300C;

/// Focus gained: [EVT, window_id, 0, 0, 0]. Only sent on a focus transition.
pub const EVT_FOCUS_GAINED: u32 = 0x3013;

/// Fullscreen entered (via hotkey): [EVT, window_id, (width << 16) | height, stride, fb_ptr_or_0]
/// Sent when the compositor activates fullscreen via Alt+Enter (user-initiated).
/// Same payload as RESP_FULLSCREEN_ENTERED.
pub const EVT_FULLSCREEN_ENTER: u32 = 0x300D;

/// Fullscreen exited (via hotkey): [EVT, window_id, 0, 0, 0]
/// Sent when the compositor exits fullscreen via Alt+Enter or Ctrl+Alt+Delete.
pub const EVT_FULLSCREEN_EXIT: u32 = 0x300E;

/// Window position changed: [EVT, window_id, new_x, new_y, 0]
/// Sent whenever the compositor moves a window without the app's request
/// (drag end, "move to other monitor" menubar action, restore from
/// maximize). Apps that cache window position (libanyui's per-control
/// `base().x/y`) need to refresh from this so calls like
/// `Window::get_position()` keep returning the truth instead of the
/// stale post-create position.
pub const EVT_WINDOW_MOVED: u32 = 0x300F;

/// The window became maximized or left that state: [EVT, window_id, maximized, 0, 0]
/// Sent before the matching EVT_RESIZE, and also when the size stays the same.
pub const EVT_WINDOW_MAXIMIZED: u32 = 0x3014;

/// Window opened (broadcast): [EVT, app_tid, win_id, 0, 0]
/// Emitted when any app creates a window. Used by dock for filtering.
pub const EVT_WINDOW_OPENED: u32 = 0x0060;

/// Window closed (broadcast): [EVT, exited_tid, 0, 0, 0]
/// Emitted when a process with windows exits.
pub const EVT_WINDOW_CLOSED: u32 = 0x0061;

/// Focus changed (broadcast): [EVT, focused_tid, focused_win_id, 0, 0]
/// Emitted when the focused window changes. Used by Shell to update the menu bar.
pub const EVT_FOCUS_CHANGED: u32 = 0x0062;

/// Super key pressed (broadcast): [EVT, 0, 0, 0, 0]
/// Emitted when the Super/Win key is pressed and released (without combining with other keys).
/// Used by Shell/Dock to toggle the app launcher.
pub const EVT_SUPER_KEY: u32 = 0x0063;

/// Window list entry (targeted response): [EVT, app_tid, 0, 0, 0]
/// Sent once per unique window owner TID in response to CMD_LIST_WINDOW_TIDS.
pub const EVT_WINDOW_LIST_ENTRY: u32 = 0x0064;

/// Window list end marker (targeted response): [EVT, total_count, 0, 0, 0]
/// Marks the end of the window list. Receiver should process the collected TIDs.
pub const EVT_WINDOW_LIST_END: u32 = 0x0065;

/// Current global mouse cursor position.
/// [EVT, x, y, 0, 0]
/// Sent in response to CMD_GET_CURSOR_POS, targeted to the requested subscription.
pub const EVT_CURSOR_POS: u32 = 0x0066;

// ── Cross-Window Drag & Drop ─────────────────────────────────────────────────
//
// The compositor coordinates a single global drag session. Source apps begin
// it via CMD_DRAG_BEGIN and pass an SHM handle holding the payload bytes.
// As the cursor crosses windows, the compositor routes EVT_DRAG_ENTER /
// EVT_DRAG_OVER / EVT_DRAG_LEAVE events to the appropriate target window.
// Targets call CMD_DRAG_ACCEPT / CMD_DRAG_REJECT to negotiate the effect;
// the compositor relays that as EVT_DRAG_FEEDBACK to the source. Mouse-up
// fires EVT_DROP at the current target and EVT_DRAG_END at the source.

/// Begin a global drag session.
/// [CMD, source_window_id, format, payload_shm_id, packed_len_effects]
/// `packed_len_effects` = (payload_len << 8) | (allowed_effects & 0xFF)
/// (effects are a 3-bit mask: COPY=1, MOVE=2, LINK=4, so 8 bits is plenty).
/// The source keeps the payload SHM alive until it sees EVT_DRAG_END.
pub const CMD_DRAG_BEGIN: u32 = 0x1040;

/// Drop target accepts the current drag and requests an effect.
/// [CMD, target_window_id, requested_effects, 0, 0]
/// Sent in response to EVT_DRAG_ENTER or EVT_DRAG_OVER.
pub const CMD_DRAG_ACCEPT: u32 = 0x1041;

/// Drop target rejects the current drag.
/// [CMD, target_window_id, 0, 0, 0]
pub const CMD_DRAG_REJECT: u32 = 0x1042;

/// Source cancels its drag (e.g. on ESC, or window closing).
/// [CMD, source_window_id, 0, 0, 0]
pub const CMD_DRAG_CANCEL: u32 = 0x1043;

/// Source attaches a drag-image (ghost) to the active drag.
/// [CMD, source_window_id, image_shm_id, packed_size, packed_hot]
/// `packed_size` = (w << 16) | h     (each ≤ 0xFFFF)
/// `packed_hot`  = (hot_x << 16) | hot_y
/// SHM contains `w * h` ARGB8888 pixels (top-left origin). The compositor
/// keeps the SHM mapped read-only for the lifetime of the drag and renders
/// the image at `(cursor_x - hot_x, cursor_y - hot_y)` on every compose.
/// Source must keep the SHM alive until it sees `EVT_DRAG_END`.
pub const CMD_DRAG_SET_IMAGE: u32 = 0x1044;

/// Cursor has entered a new target window during an active drag.
/// [EVT, target_window_id, format, payload_shm_id, packed_meta]
/// `packed_meta` = (allowed_effects & 0xFF) | ((source_tid & 0xFFFFFF) << 8)
/// The target maps payload_shm_id read-only and reads `payload_len` bytes
/// (length is communicated separately in the first EVT_DRAG_OVER as well).
pub const EVT_DRAG_ENTER: u32 = 0x3020;

/// Pointer is moving over a drag target.
/// [EVT, target_window_id, packed_xy, packed_mod_eff, payload_len]
/// `packed_xy` = (local_x_u16 << 16) | local_y_u16
/// `packed_mod_eff` = (modifiers & 0xFF) | ((allowed_effects & 0xFF) << 8)
pub const EVT_DRAG_OVER: u32 = 0x3021;

/// Pointer has left the drop target (without dropping).
/// [EVT, target_window_id, 0, 0, 0]
pub const EVT_DRAG_LEAVE: u32 = 0x3022;

/// Drop occurred on the target.
/// [EVT, target_window_id, packed_xy, negotiated_effect, source_tid]
/// `packed_xy` = (local_x_u16 << 16) | local_y_u16
pub const EVT_DROP: u32 = 0x3023;

/// Compositor → source: target acceptance / negotiated effect changed.
/// [EVT, source_window_id, target_present, negotiated_effect, 0]
/// `target_present` = 1 if the cursor is over an accepting target, 0 otherwise.
/// Source uses this to update its cursor (Move/Copy/Link/No-Drop).
pub const EVT_DRAG_FEEDBACK: u32 = 0x3024;

/// Compositor → source: drag session has ended.
/// [EVT, source_window_id, completed, negotiated_effect, 0]
/// `completed` = 1 if a drop fired, 0 if the drag was cancelled.
pub const EVT_DRAG_END: u32 = 0x3025;

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Pack up to 12 ASCII characters into 3 u32 words.
pub fn pack_title(title: &str) -> [u32; 3] {
    let bytes = title.as_bytes();
    let mut packed = [0u32; 3];
    for i in 0..12.min(bytes.len()) {
        packed[i / 4] |= (bytes[i] as u32) << ((i % 4) * 8);
    }
    packed
}

/// Unpack 3 u32 words into a title string (up to 12 chars).
pub fn unpack_title(words: [u32; 3]) -> [u8; 12] {
    let mut buf = [0u8; 12];
    for i in 0..12 {
        buf[i] = ((words[i / 4] >> ((i % 4) * 8)) & 0xFF) as u8;
    }
    buf
}
