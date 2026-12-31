//! A window as the compositor knows it: flags, events, what lies under the
//! pointer, and its data. What is done with windows is in the modules below.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;

use crate::compositor::{corners, Rect};

use crate::desktop::{actions::Button, title_layout::Strip};
use crate::desktop::theme::*;
use crate::desktop::resizing::{self, End};

mod chrome;
mod client;
mod focus;
mod lifetime;
mod outputs;
mod placement;
mod shortcut_keys;
mod shortcut_overlay;
mod title_buttons;

pub use chrome::{copy_shm_to_pixels, pre_render_chrome_ex};
pub(super) use title_buttons::*;

pub const WIN_FLAG_BORDERLESS: u32 = 0x01;
pub const WIN_FLAG_NOT_RESIZABLE: u32 = 0x02;
pub const WIN_FLAG_ALWAYS_ON_TOP: u32 = 0x04;
pub const WIN_FLAG_NO_CLOSE: u32 = 0x08;
pub const WIN_FLAG_NO_MINIMIZE: u32 = 0x10;
pub const WIN_FLAG_NO_MAXIMIZE: u32 = 0x20;
pub const WIN_FLAG_SHADOW: u32 = 0x40;
pub const WIN_FLAG_SCALE_CONTENT: u32 = 0x80;
pub const WIN_FLAG_NO_MOVE: u32 = 0x100;
/// DPI-aware: the app renders at physical resolution (libanyui windows).
/// The compositor will not upscale the window's content.
pub const WIN_FLAG_DPI_AWARE: u32 = 0x200;
/// App supports fullscreen mode (set via CMD_SET_FULLSCREEN_CAP).
pub const WIN_FLAG_FULLSCREEN_CAPABLE: u32 = 0x400;
/// Borderless window input follows the surface alpha channel.
/// Fully transparent pixels are treated as click-through.
pub const WIN_FLAG_ALPHA_HIT_TEST: u32 = 0x800;
/// Leave keyboard focus on the active window until the user clicks this one.
pub const WIN_FLAG_NO_ACTIVATE: u32 = 0x1000;
/// Borderless shell surface. Remains immediately above the wallpaper.
pub const WIN_FLAG_DESKTOP: u32 = 0x2000;
/// Deliver clicks without transferring keyboard focus (e.g. transient menus).
pub const WIN_FLAG_NO_FOCUS_ON_CLICK: u32 = 0x4000;
pub const WIN_FLAG_SKIP_TASKBAR: u32 = 0x8000;
/// The client supplies a title surface with system commands on the right.
pub const WIN_FLAG_CLIENT_CAPTION: u32 = 0x10000;
/// F10 goes to the program. The menu bar is on Alt+F10 instead. Set by the host
/// of a window with CMD_SET_TASK_FRAME, since creation passes only 16 bits.
pub const WIN_FLAG_OWN_F10: u32 = 0x20000;

/// Menubar height in physical pixels (DPI-scaled).
#[inline(always)]
pub fn menubar_height() -> u32 {
    crate::desktop::theme::scale(24)
}

/// Title bar height in physical pixels (DPI-scaled).
#[inline(always)]
pub fn title_bar_height() -> u32 {
    crate::desktop::theme::scale(28)
}

//
// On a multi-monitor setup the title bar exposes one small button per
// non-current output. Clicking such a button moves the window to that
// output, preserving the relative position inside the source output's
// rectangle when it fits, otherwise clamping into the target. The
// buttons live on the right edge, stacked right-to-left in output id
// order.

pub const EVENT_KEY_DOWN: u32 = 1;
pub const EVENT_KEY_UP: u32 = 2;
pub const EVENT_RESIZE: u32 = 3;
pub const EVENT_MOUSE_DOWN: u32 = 4;
pub const EVENT_MOUSE_UP: u32 = 5;
pub const EVENT_MOUSE_MOVE: u32 = 6;
pub const EVENT_MOUSE_SCROLL: u32 = 7;
pub const EVENT_WINDOW_CLOSE: u32 = 8;
pub const EVENT_MENU_ITEM: u32 = 9;
pub const EVENT_STATUS_ICON_CLICK: u32 = 10;
pub const EVENT_FOCUS_LOST: u32 = 11;
pub const EVENT_FULLSCREEN_ENTER: u32 = 12;
pub const EVENT_FULLSCREEN_EXIT: u32 = 13;
// Cross-window drag-and-drop (compositor-internal codes — translated to
// proto::EVT_DRAG_* in drain_ipc_events).
pub const EVENT_DRAG_ENTER: u32 = 14;
pub const EVENT_DRAG_OVER: u32 = 15;
pub const EVENT_DRAG_LEAVE: u32 = 16;
pub const EVENT_DROP: u32 = 17;
pub const EVENT_DRAG_FEEDBACK: u32 = 18;
pub const EVENT_DRAG_END: u32 = 19;
pub const EVENT_WINDOW_MOVED: u32 = 20;
pub const EVENT_TITLE_ACTION: u32 = 21;
pub const EVENT_FOCUS_GAINED: u32 = 22;
pub const EVENT_WINDOW_MAXIMIZED: u32 = 23;
pub const EVENT_STATUS_ICON_SECONDARY: u32 = 24;

#[derive(Clone, Copy, PartialEq)]
pub enum HitTest {
    None,
    TitleBar,
    CloseButton,
    MinButton,
    MaxButton,
    ShortcutButton,
    TitleAction(u32),
    /// Click on the "send window to monitor N" button (multi-monitor).
    /// Payload is the target output id; the compositor calls
    /// `move_window_to_output(window, output_id)` on click.
    MonitorButton(u8),
    Content,
    ResizeTop,
    ResizeBottom,
    ResizeLeft,
    ResizeRight,
    ResizeTopLeft,
    ResizeTopRight,
    ResizeBottomLeft,
    ResizeBottomRight,
}

pub(crate) fn is_resize_edge(ht: HitTest) -> bool {
    matches!(
        ht,
        HitTest::ResizeTop
            | HitTest::ResizeBottom
            | HitTest::ResizeLeft
            | HitTest::ResizeRight
            | HitTest::ResizeTopLeft
            | HitTest::ResizeTopRight
            | HitTest::ResizeBottomLeft
            | HitTest::ResizeBottomRight
    )
}

pub(crate) struct DragState {
    pub window_id: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    /// True once the mouse has actually moved during the drag.
    /// Edge-snapping only activates when this is true (prevents snap on click-release).
    pub moved: bool,
}

pub(crate) struct ResizeState {
    pub window_id: u32,
    pub start_mouse_x: i32,
    pub start_mouse_y: i32,
    pub start_x: i32,
    pub start_y: i32,
    pub start_w: u32,
    pub start_h: u32,
    /// The smallest size, with the title bar
    pub least: (u32, u32),
    pub edge: HitTest,
}

pub struct WindowInfo {
    pub id: u32,
    pub layer_id: u32,
    pub title: String,
    pub(in crate::desktop) pending_title: Vec<u8>,
    pub(in crate::desktop) commands: Vec<Button>,
    pub(in crate::desktop) command_generation: u32,
    /// Defer until first present, after the client has registered its
    /// window and is ready to handle a normal resize event.
    startup_resize: Option<(u32, u32)>,
    /// Position of the full window (including title bar).
    pub x: i32,
    pub y: i32,
    /// Content area dimensions (excluding title bar).
    pub content_width: u32,
    pub content_height: u32,
    pub flags: u32,
    pub owner_tid: u32,
    /// Event queue for this window.
    pub events: VecDeque<[u32; 5]>,
    /// Whether this window has the focused title bar style.
    pub focused: bool,
    /// Position before hiding. Independent of maximize and snap bounds.
    pub minimized_at: Option<(i32, i32)>,
    /// Saved bounds for maximize toggle.
    pub saved_bounds: Option<(i32, i32, u32, u32)>,
    /// Whether the window is maximized.
    pub maximized: bool,
    /// SHM region ID (0 = local/compositor-owned window).
    pub shm_id: u32,
    /// SHM pixel pointer (null = local window).
    pub shm_ptr: *mut u32,
    /// SHM buffer dimensions (may lag behind content_width/height during resize).
    pub shm_width: u32,
    pub shm_height: u32,
    /// Set true on CMD_PRESENT, cleared after compose emits EVT_FRAME_ACK.
    pub needs_frame_ack: bool,
    /// If this window is a modal child, the compositor window ID of its owner.
    /// 0 = no owner (normal window). Set via CMD_SET_MODAL_OWNER.
    pub modal_owner: u32,
    /// The owner still takes input. Such a window only stays above it.
    pub owner_usable: bool,
    /// The program takes no input here. Its visible dialogs get it instead.
    pub disabled: bool,
    /// Set while the window lives inside a window of another program.
    pub(in crate::desktop) embedded: Option<crate::desktop::embedding::Embedded>,
    /// The glass surface inside a window with transparent margins, in logical pixels.
    pub(in crate::desktop) surface: Option<Rect>,
    /// Whether this window is currently in fullscreen mode.
    pub fullscreen: bool,
    /// Whether this window supports fullscreen (registered via CMD_SET_FULLSCREEN_CAP).
    pub fullscreen_capable: bool,
    /// Escape goes to the window instead of ending its fullscreen mode.
    pub keeps_escape: bool,
    /// Saved window bounds before entering fullscreen: (x, y, width, height).
    pub saved_bounds_fs: Option<(i32, i32, u32, u32)>,
    /// The window fills one half of the screen.
    pub snapped: bool,
    /// The smallest content the program asked for, in logical pixels
    pub least: (u32, u32),
    /// The place before the display scale changed.
    pub(in crate::desktop) home: Option<crate::desktop::work_area::Home>,
    /// Original flags before fullscreen (to restore borderless state etc.).
    pub saved_flags_fs: u32,
    /// Assigned F-key shortcut slot (0 = none, 1–12 = F1–F12).
    pub shortcut_slot: u8,
}

impl WindowInfo {
    pub(crate) fn listed_in_dock(&self) -> bool {
        self.owner_tid != 0 && self.flags & WIN_FLAG_SKIP_TASKBAR == 0
    }

    fn caption_start(&self) -> i32 {
        let controls = if self.shortcut_slot > 0 {
            shortcut_btn_right()
        } else {
            title_buttons_right()
        };
        controls + title_padding()
    }

    pub(in crate::desktop) fn command_strip(&self, monitors: usize) -> Strip {
        let end = if monitors == 0 {
            self.content_width as i32 - title_padding()
        } else {
            monitor_btn_x_at(self.content_width, monitors as u32 - 1) - monitor_btn_gap()
        };
        Strip::new(self.caption_start(), end, scale_i32(32), self.commands.len())
    }

    pub fn is_borderless(&self) -> bool {
        self.flags & WIN_FLAG_BORDERLESS != 0
    }

    pub fn is_resizable(&self) -> bool {
        self.flags & WIN_FLAG_NOT_RESIZABLE == 0
    }

    pub fn can_maximize(&self) -> bool {
        self.is_resizable() && self.flags & WIN_FLAG_NO_MAXIMIZE == 0
    }

    pub fn keeps_f10(&self) -> bool {
        self.flags & WIN_FLAG_OWN_F10 != 0
    }

    pub fn is_always_on_top(&self) -> bool {
        self.flags & WIN_FLAG_ALWAYS_ON_TOP != 0
    }

    fn uses_alpha_hit_test(&self) -> bool {
        self.flags & WIN_FLAG_ALPHA_HIT_TEST != 0
    }

    fn alpha_accepts_hit(&self, wx: i32, wy: i32) -> bool {
        if !self.uses_alpha_hit_test() {
            return true;
        }
        if self.shm_ptr.is_null() || wx < 0 || wy < 0 {
            return false;
        }

        let x = wx as u32;
        let y = wy as u32;
        if x >= self.shm_width || y >= self.shm_height {
            return false;
        }

        let idx = y as usize * self.shm_width as usize + x as usize;
        let pixel = unsafe { *self.shm_ptr.add(idx) };
        let alpha = pixel >> 24;
        // Around a reported surface there is only a shadow, which must not
        // take clicks from the window below. Icons and labels that stick out
        // are opaque.
        let outside = self.surface.is_some_and(|area| {
            let scaled = crate::desktop::theme::scale_i32;
            wx < scaled(area.x) || wx >= scaled(area.right()) || wy < scaled(area.y) || wy >= scaled(area.bottom())
        });
        alpha >= if outside { 0x80 } else { 1 }
    }

    /// A maximized or snapped window reaches the edges of the screen. Round
    /// corners would show spots of the wallpaper there.
    fn corner_radius(&self) -> u32 {
        if self.maximized || self.snapped { 0 } else { corners::radius() }
    }

    /// Full window width (same as content for borderless).
    pub fn full_width(&self) -> u32 {
        self.content_width
    }

    /// Place of the window with the size of its content.
    fn content_rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.content_width, self.content_height)
    }

    /// Full window height (content + title bar for decorated windows).
    pub fn full_height(&self) -> u32 {
        if self.is_borderless() {
            self.content_height
        } else {
            self.content_height + title_bar_height()
        }
    }

    /// Hit test a point (in screen coordinates) against the window.
    pub fn hit_test(&self, px: i32, py: i32) -> HitTest {
        let wx = px - self.x;
        let wy = py - self.y;
        let fw = self.full_width() as i32;
        let fh = self.full_height() as i32;

        // Resize zones extend outside the window bounds for easier targeting (DPI-scaled).
        // Check the outer margin first, before the normal bounds check.
        let outer = crate::desktop::theme::scale_i32(2);
        let client_caption = self.flags & WIN_FLAG_CLIENT_CAPTION != 0;
        if self.is_resizable() && !self.maximized && (!self.is_borderless() || client_caption) {
            if wx >= -outer && wy >= -outer && wx < fw + outer && wy < fh + outer {
                let inner = crate::desktop::theme::scale_i32(6); // inner border from edge
                let top = wy < inner;
                let bottom = wy >= fh - inner;
                let left = wx < inner;
                let right = wx >= fw - inner;

                // Corner zones (inner+outer = 8px grab area on each axis)
                if top && left {
                    return HitTest::ResizeTopLeft;
                }
                if top && right {
                    return HitTest::ResizeTopRight;
                }
                if bottom && left {
                    return HitTest::ResizeBottomLeft;
                }
                if bottom && right {
                    return HitTest::ResizeBottomRight;
                }

                // Edge zones (only if cursor is outside window or within inner border)
                if wx < 0 || wy < 0 || wx >= fw || wy >= fh {
                    // Outside bounds — must be a resize edge
                    if top || wy < 0 {
                        return HitTest::ResizeTop;
                    }
                    if bottom || wy >= fh {
                        return HitTest::ResizeBottom;
                    }
                    if left || wx < 0 {
                        return HitTest::ResizeLeft;
                    }
                    if right || wx >= fw {
                        return HitTest::ResizeRight;
                    }
                }

                // Inside bounds — check inner border
                if top {
                    return HitTest::ResizeTop;
                }
                if bottom {
                    return HitTest::ResizeBottom;
                }
                if left {
                    return HitTest::ResizeLeft;
                }
                if right {
                    return HitTest::ResizeRight;
                }
            }
        }

        if wx < 0 || wy < 0 || wx >= fw || wy >= fh {
            return HitTest::None;
        }

        if self.is_borderless() {
            return if self.alpha_accepts_hit(wx, wy) {
                HitTest::Content
            } else {
                HitTest::None
            };
        }

        // Title bar
        let tb_h = title_bar_height() as i32;
        if wy < tb_h {
            let btn_y_pos = title_btn_y() as i32;
            let btn_sz = title_btn_size() as i32;
            let btn_sp = title_btn_spacing() as i32;
            if wy >= btn_y_pos && wy < btn_y_pos + btn_sz {
                let left = crate::desktop::theme::scale_i32(8);
                for (i, (disabled, hit)) in [
                    (WIN_FLAG_NO_CLOSE, HitTest::CloseButton),
                    (WIN_FLAG_NO_MINIMIZE, HitTest::MinButton),
                    (WIN_FLAG_NO_MAXIMIZE, HitTest::MaxButton),
                ].into_iter().enumerate() {
                    let x = left + i as i32 * btn_sp;
                    if self.flags & disabled == 0 && (x..x + btn_sz).contains(&wx) {
                        return hit;
                    }
                }
            }
            // Shortcut button (only if this window has a slot assigned)
            if self.shortcut_slot > 0 {
                let sbx = shortcut_btn_x();
                let sby = shortcut_btn_y();
                let sbw = shortcut_btn_w() as i32;
                let sbh = shortcut_btn_h() as i32;
                if wx >= sbx && wx < sbx + sbw && wy >= sby && wy < sby + sbh {
                    return HitTest::ShortcutButton;
                }
            }
            return HitTest::TitleBar;
        }

        HitTest::Content
    }
}

pub(crate) fn compute_resize(resize: &ResizeState, dx: i32, dy: i32) -> (i32, i32, u32, u32) {
    use HitTest::*;
    let across = match resize.edge {
        ResizeLeft | ResizeTopLeft | ResizeBottomLeft => End::Near,
        ResizeRight | ResizeTopRight | ResizeBottomRight => End::Far,
        _ => End::Neither,
    };
    let down = match resize.edge {
        ResizeTop | ResizeTopLeft | ResizeTopRight => End::Near,
        ResizeBottom | ResizeBottomLeft | ResizeBottomRight => End::Far,
        _ => End::Neither,
    };
    let (x, w) = resizing::along(resize.start_x, resize.start_w, dx, across, resize.least.0);
    let (y, h) = resizing::along(resize.start_y, resize.start_h, dy, down, resize.least.1);
    (x, y, w, h)
}
