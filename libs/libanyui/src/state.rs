//! Everything the library knows while a program runs: its controls, its windows
//! at the compositor, the open popup, a drag and the state of mouse and keys.
//!
//! There is one state per process. Only the thread of the interface uses it.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::{caret, compositor, modal, motion, timer, title_bar, transition, tray, window_fit};
use crate::control::{Callback, Control, ControlId};

/// Per-window compositor state (SHM surface + IDs).
///
/// `width`/`height` are **physical** pixel dimensions (used for SHM surface
/// allocation and back-buffer sizing). `logical_width`/`logical_height` are
/// what the application (control tree) sees — they equal `physical / scale`.
pub(crate) struct CompWindow {
    /// Optional rectangular alpha mask in source pixels and source DPI percent.
    pub clip: Option<([i32; 4], u32)>,
    /// Running change from one page to the next
    pub transition: Option<transition::Transition>,
    pub title_bar: title_bar::TitleBar,
    pub flags: u32,
    /// The size the program asked for
    pub wanted: (u32, u32),
    /// Present once the content did not fit on the screen
    pub frame: Option<window_fit::Frame>,
    pub window_id: u32,
    pub shm_id: u32,
    pub surface: *mut u32,
    /// Physical width (= logical * scale_factor / 100). Used for SHM and back-buffer.
    pub width: u32,
    /// Physical height (= logical * scale_factor / 100). Used for SHM and back-buffer.
    pub height: u32,
    /// Logical width — what the control tree and application see.
    pub logical_width: u32,
    /// Logical height — what the control tree and application see.
    pub logical_height: u32,
    /// Back-pressure: true after present(), cleared on EVT_FRAME_ACK from compositor.
    pub frame_presented: bool,
    /// A fully rendered frame is staged in `back_buffer` and still needs upload
    /// to the SHM surface once the compositor has ACKed the previous frame.
    pub present_pending: bool,
    /// Pending physical dirty rect to upload from `back_buffer` into SHM.
    /// `None` means the next upload must present the full window.
    pub pending_present_rect: Option<(i32, i32, u32, u32)>,
    /// Timestamp of last present() call (for safety timeout).
    pub last_present_ms: u32,
    /// Window-level dirty flag: true if any control in this window's subtree is dirty.
    /// Computed in a flat O(n) scan, replacing the O(n²) recursive any_dirty() tree walk.
    pub dirty: bool,
    /// Accumulated dirty region (union of all dirty controls' bounding rects).
    /// `None` means full-window redraw (first frame, resize, etc.).
    /// `Some((x, y, w, h))` in window-local coordinates for partial redraw.
    pub dirty_rect: Option<(i32, i32, u32, u32)>,
    /// Local back buffer for flicker-free rendering. All drawing goes here first,
    /// then a single memcpy to SHM before present() — the compositor never sees
    /// a half-rendered frame (no background flash, no partial content).
    pub back_buffer: Vec<u32>,
    /// Saved logical size before fullscreen (for restore on exit).
    pub saved_logical_size_fs: Option<(u32, u32)>,
    /// Cached compositor-owned window-frame x in physical pixels.
    /// Updated on EVT_WINDOW_MOVED; queried by Window::get_position().
    /// Stored in *physical* coords because the underlying compositor
    /// API (`compositor::get_window_position`) and existing callers in
    /// event_loop already work in physical, and the libanyui_client
    /// `get_position` FFI returns physical too — converting on read
    /// would break those call sites.
    pub frame_x: i32,
    pub frame_y: i32,
}

impl CompWindow {
    /// Keep the stride, back buffer and shared surface in sync. A resize
    /// request may fail under memory pressure. Drawing a larger frame into
    /// the old mapping would corrupt the adjacent user pages.
    pub(crate) fn replace_surface(
        &mut self,
        channel: u32,
        physical: (u32, u32),
        logical: (u32, u32),
    ) -> bool {
        let (w, h) = physical;
        // libcompositor clamps sizes before allocating its mapping.
        if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) {
            return false;
        }
        // A resize notification can also end a border click or a snap at
        // the current size. Keep the initialized surface and its pending ACK.
        if physical == (self.width, self.height)
            && logical == (self.logical_width, self.logical_height)
        {
            return true;
        }
        let count = w as usize * h as usize;
        if self.back_buffer.try_reserve(count.saturating_sub(self.back_buffer.len())).is_err() {
            return false;
        }
        let Some((id, surface)) = compositor::resize_shm(
            channel, self.window_id, self.shm_id, w, h,
        ) else {
            return false;
        };
        self.shm_id = id;
        self.surface = surface;
        self.width = w;
        self.height = h;
        self.logical_width = logical.0;
        self.logical_height = logical.1;
        self.back_buffer.resize(count, 0);
        self.transition = None;
        self.present_pending = false;
        self.pending_present_rect = None;
        self.dirty = true;
        self.dirty_rect = None;
        true
    }
}

/// State for a context menu rendered as a separate compositor popup window.
/// The popup is borderless, always-on-top, and destroyed when the menu is dismissed.
pub(crate) struct PopupInfo {
    pub window_id: u32,
    pub shm_id: u32,
    pub surface: *mut u32,
    pub width: u32,
    pub height: u32,
    pub back_buffer: Vec<u32>,
    /// The context menu control being displayed in the popup.
    pub menu_id: ControlId,
    /// Index into st.windows for the parent window that owns the menu.
    #[allow(dead_code)]
    pub owner_win_idx: usize,
    /// Shadow margin (pixels of padding around the menu for shadow rendering).
    pub margin: i32,
    /// Whether the popup needs to be re-rendered (independent of control dirty flag,
    /// because drawing the windows clears the menu control's flag before popup render).
    pub dirty: bool,
    /// If this popup was opened by a DropDown, its control ID.
    /// When the popup item is selected, the DropDown's state is updated.
    pub owner_dropdown: Option<ControlId>,
    /// If this popup was opened by a ComboBox, its control ID.
    /// When the popup item is selected, the ComboBox's state is updated.
    pub owner_combobox: Option<ControlId>,
    /// If this popup was opened by an AutoCompleteTextField, its control ID.
    /// When the popup item is selected, the TextField's text is updated.
    pub owner_autocomplete: Option<ControlId>,
    /// If this popup is the built-in Cut/Copy/Paste/Select All menu shown
    /// on right-click in a text-input control, the target control's ID.
    pub owner_text_edit: Option<ControlId>,
}

/// Source-side payload SHM tied to a `DragSession`. Allocated lazily when
/// the source first sets a payload, kept alive until the compositor sends
/// `EVT_DRAG_END`, then unmapped + destroyed.
pub(crate) struct DragBridge {
    pub shm_id: u32,
    pub shm_addr: u32,
    pub shm_cap: u32,
    /// Compositor window-id of the source window (needed for CMD_DRAG_*).
    pub source_window_id: u32,
    /// True after we've sent CMD_DRAG_BEGIN to the compositor.
    pub announced: bool,
    /// Drag-image SHM allocated by `drag_set_image` (0 = no image).
    pub image_shm_id: u32,
    /// Local mapping of the drag-image SHM (0 = not mapped).
    pub image_addr: u32,
}

/// Target-side state for an incoming cross-process drag. Created on
/// `EVT_DRAG_ENTER` for one of our windows, updated on `EVT_DRAG_OVER`,
/// torn down on `EVT_DRAG_LEAVE` / `EVT_DROP`.
pub(crate) struct IncomingDrag {
    /// The window-id this drag is currently over (one of our windows).
    pub window_id: ControlId,
    /// Compositor window-id (the cross-process equivalent).
    pub comp_window_id: u32,
    /// Payload SHM id received from the source via the compositor.
    pub payload_shm_id: u32,
    /// Local mapping of the payload SHM (0 if not yet mapped).
    pub payload_addr: u32,
    /// Total payload length.
    pub payload_len: u32,
    /// Payload format (`dnd::DND_FORMAT_*`).
    pub format: u32,
    /// Effects the source allows.
    pub allowed_effects: u32,
    /// Source process TID.
    pub source_tid: u32,

    /// Currently hovered control inside this window, if any.
    pub target_control: Option<ControlId>,
    /// Whether the current control accepted via `anyui_drag_accept`.
    pub target_accepted: bool,
    /// Negotiated effect (after target accept).
    pub negotiated_effect: u32,

    /// Last reported pointer position (window-local logical pixels).
    pub pointer_x: i32,
    pub pointer_y: i32,
    /// Last reported modifier bits (Ctrl=1, Shift=2).
    pub modifiers: u32,
    /// Modifier bits at the last accept; when current `modifiers` differs,
    /// acceptance is reset so the target re-evaluates on EVT_DRAG_OVER.
    pub accept_modifiers: u32,
}

/// Active drag-and-drop session owned by the framework.
pub(crate) struct DragSession {
    /// Control that initiated the drag.
    pub source_id: ControlId,
    /// Current active drop target under the pointer, if any.
    pub target_id: Option<ControlId>,
    /// Opaque payload bytes set by the source (any `dnd::DND_FORMAT_*`).
    pub data: Vec<u8>,
    /// Payload format identifier (see `dnd::DND_FORMAT_*`).
    pub format: u32,
    /// Bitmask of effects the source is willing to allow (`dnd::DND_EFFECT_*`).
    pub allowed_effects: u32,
    /// Effect the current target accepted; `DND_EFFECT_NONE` until the target
    /// calls `anyui_drag_accept`. Persists across over-events on the same
    /// target as long as modifiers stay unchanged; reset on target change or
    /// modifier change so apps can re-negotiate.
    pub negotiated_effect: u32,
    /// True after the current target called `anyui_drag_accept`. Persists
    /// across over-events on the same target as long as modifiers stay
    /// unchanged. Drops are silently rejected if this is false.
    pub target_accepted: bool,
    /// Current pointer position in logical window-relative pixels.
    pub pointer_x: i32,
    pub pointer_y: i32,
    /// Ctrl/Shift modifier bits from the latest pointer event (bit 0 = Ctrl,
    /// bit 1 = Shift). Used by `dnd::negotiate_effect`.
    pub modifiers: u32,
    /// Source-side cross-process bridge: the payload SHM allocated by us
    /// and shared with the compositor + target processes. `None` until the
    /// drag has been announced to the compositor (after the DRAG_START
    /// callback set the payload).
    pub bridge: Option<DragBridge>,
    /// Modifier bits captured the last time the target accepted. When
    /// `modifiers` differs from this, acceptance is reset so the target's
    /// `EVENT_DRAG` handler can re-evaluate based on the new modifiers.
    pub accept_modifiers: u32,
}

pub(crate) struct AnyuiState {
    pub controls: Vec<Box<dyn Control>>,
    pub next_id: ControlId,
    /// Top-level window ControlIds.
    pub windows: Vec<ControlId>,
    /// Compositor window handles, parallel to `windows`.
    pub comp_windows: Vec<CompWindow>,
    /// Scale applied to window surfaces, independent of temporary size queries.
    pub applied_scale: u32,
    /// Desktop that shows the windows, 0 if none ran at the start
    pub desktop: u32,
    /// Set to true when anyui_quit() is called.
    pub quit_requested: bool,

    // ── Compositor connection ────────────────────────────────────────
    pub channel_id: u32,
    pub reply_channel_id: u32,
    pub sub_id: u32,

    // ── Event tracking ──────────────────────────────────────────────
    /// Currently focused control (receives keyboard events).
    pub focused: Option<ControlId>,
    pub deferred: crate::event_loop::deferred::Deferred,
    /// Currently pressed control (mouse button held down).
    pub pressed: Option<ControlId>,
    /// Currently hovered control (mouse cursor is over).
    pub hovered: Option<ControlId>,
    /// Control ID of the last click (for multi-click detection).
    pub last_click_id: Option<ControlId>,
    /// Timestamp (ms) of the last click (for multi-click detection).
    pub last_click_tick: u32,
    /// Click count (1=single, 2=double, 3=triple) for multi-click detection.
    pub click_count: u32,
    /// Which mouse button was pressed (for right-click detection).
    pub pressed_button: u32,
    /// Last known mouse position (logical pixels, window-relative).
    pub last_mouse_x: i32,
    /// Last known mouse position (logical pixels, window-relative).
    pub last_mouse_y: i32,
    /// Pointer location where the current press began.
    pub press_mouse_x: i32,
    /// Pointer location where the current press began.
    pub press_mouse_y: i32,

    // ── Tooltip ──────────────────────────────────────────────────────
    /// Framework-managed tooltip control ID (created lazily on first use).
    pub active_tooltip: Option<ControlId>,
    /// Control ID waiting for tooltip display (pending hover delay).
    pub tooltip_pending_id: Option<ControlId>,
    /// Timestamp (ms) when hover started on the pending tooltip control.
    pub tooltip_hover_start: u32,

    // ── Context menu popup ──────────────────────────────────────────
    /// Active popup window for context menus (at most one at a time).
    pub popup: Option<PopupInfo>,
    /// The menu that was open at the end of the last round, or 0.
    pub popup_seen: ControlId,
    /// Active drag-and-drop session, if a drag gesture is in progress.
    pub drag: Option<DragSession>,
    /// Set when the drag has ended (mouse-up) but the DROP / DRAG_END
    /// callbacks are still queued. The session is kept alive across the
    /// callback dispatch so handlers can still call `anyui_drag_get_payload`
    /// and friends; cleared at the end of the event-loop iteration.
    pub drag_release_pending: bool,
    /// Incoming cross-process drag — present whenever the cursor (or a
    /// drag pointer) is over one of our windows during an active global
    /// drag. Created on `EVT_DRAG_ENTER`, updated on `EVT_DRAG_OVER`,
    /// torn down on `EVT_DRAG_LEAVE` / `EVT_DROP`.
    pub incoming_drag: Option<IncomingDrag>,
    /// Set when a DROP has fired and the SHM mapping should be released
    /// after the post-Phase-3 cleanup pass (so DROP callbacks can still
    /// read the payload via `anyui_drag_get_payload`).
    pub incoming_release_pending: bool,

    // ── Timers ───────────────────────────────────────────────────────
    pub timers: timer::TimerState,
    pub motion_clock: motion::Clock,
    pub caret: caret::Clock,

    // ── Dirty tracking (push-based, avoids per-frame O(n) scans) ─────
    /// True when at least one control has been marked dirty since last render.
    pub needs_repaint: bool,
    /// True when layout-affecting properties changed since last layout pass.
    pub needs_layout: bool,

    // ── Last key event (queryable by callbacks) ──────────────────────
    /// Keycode from the most recent KEY_DOWN event.
    pub last_keycode: u32,
    /// Character code from the most recent KEY_DOWN event.
    pub last_char_code: u32,
    /// Modifier flags from the most recent KEY_DOWN event.
    pub last_modifiers: u32,

    // ── Tracked modifier state (safety net for modifier loss) ──────
    /// Modifier bits tracked independently from KEY_DOWN/KEY_UP keycode
    /// observations.  Merged (OR'd) with each event's own `modifiers`
    /// field before dispatching to controls.
    pub tracked_modifiers: u32,
    /// Current cursor shape sent to compositor (0=Arrow, 1=ResizeEW, 2=ResizeNS).
    /// Tracked to avoid redundant CMD_SET_CURSOR messages.
    pub current_cursor: u32,

    // ── Window lifecycle callbacks (for dock/system integration) ──────
    /// Callback for EVT_WINDOW_OPENED (0x0060). Called with (app_tid, 0x0060, userdata).
    pub on_window_opened: Option<(Callback, u64)>,
    /// Callback for EVT_WINDOW_CLOSED (0x0061). Called with (app_tid, 0x0061, userdata).
    pub on_window_closed: Option<(Callback, u64)>,
    /// Callback for EVT_WINDOW_LIST_END (0x0065). Called once per request_window_list()
    /// with (count, 0x0065, userdata). The collected TIDs are in `window_list_buffer`.
    pub on_window_list: Option<(Callback, u64)>,
    /// Buffer for accumulating EVT_WINDOW_LIST_ENTRY TIDs between request and end marker.
    pub window_list_buffer: Vec<u32>,

    // ── Modal dialog stack ──────────────────────────────────────────
    /// Stack of active modal contexts. Last entry = topmost modal.
    /// When non-empty, only the topmost modal's window receives input events.
    pub modal_stack: Vec<modal::ModalEntry>,
    /// A modal window blocks its owner only, see `anyui_block_owners_only`.
    pub owners_only: bool,

    // ── Tray icon callbacks ─────────────────────────────────────────
    /// Registered tray icon click callbacks: (icon_id, callback, userdata).
    pub tray_callbacks: Vec<(u32, Callback, u64)>,
    pub(crate) tray: tray::Clicks,

    // ── Menu item callbacks ─────────────────────────────────────────
    /// Registered menu item callbacks: (window_control_id, callback, userdata).
    /// Callback receives (item_id, EVT_MENU_ITEM, userdata).
    pub menu_callbacks: Vec<(u32, Callback, u64)>,

    // ── Accessibility / UI-Automation ───────────────────────────────
    /// Accessibility pipe server state (None on host build / before init).
    pub acc: Option<crate::accessibility::AccState>,
}

/// Signal that at least one control needs repainting.
/// Called from `ControlBase::mark_dirty()` — avoids per-frame O(n) dirty scan.
pub(crate) fn mark_needs_repaint() {
    unsafe {
        if let Some(ref mut st) = STATE {
            st.needs_repaint = true;
        }
    }
}

/// Signal that layout needs to be recalculated.
/// Called when dock, padding, margin, visibility, or children change.
pub(crate) fn mark_needs_layout() {
    unsafe {
        if let Some(ref mut st) = STATE {
            st.needs_layout = true;
        }
    }
}

pub(crate) static mut STATE: Option<AnyuiState> = None;

pub(crate) fn state() -> &'static mut AnyuiState {
    unsafe {
        (*core::ptr::addr_of_mut!(STATE))
            .as_mut()
            .expect("anyui not initialized")
    }
}

/// Fullscreen info: low 32 bits = (width<<16)|height, high 32 bits = stride.
pub(crate) static FULLSCREEN_INFO: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);
/// Fullscreen direct framebuffer pointer (0 if not in fullscreen or SHM mode).
pub(crate) static FULLSCREEN_FB_PTR: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(0);

pub(crate) fn make_compositor_reply_channel_name(tid: u32) -> ([u8; 32], u32) {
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
