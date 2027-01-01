use crate::events::{ClickEvent, EventArgs};
use crate::KeyEvent;
use crate::{
    events, lib, Container, Control, Widget, EVENT_BLUR, EVENT_CLOSE, EVENT_FOCUS,
    EVENT_FULLSCREEN_ENTER, EVENT_FULLSCREEN_EXIT, EVENT_KEY, EVENT_KEY_UP, EVENT_RESIZE,
    KIND_WINDOW,
};

container_control!(Window, KIND_WINDOW);

// ── Window flag constants ───────────────────────────────────────────

pub const WIN_FLAG_BORDERLESS: u32 = 0x01;
pub const WIN_FLAG_NOT_RESIZABLE: u32 = 0x02;
pub const WIN_FLAG_ALWAYS_ON_TOP: u32 = 0x04;
pub const WIN_FLAG_NO_CLOSE: u32 = 0x08;
pub const WIN_FLAG_NO_MINIMIZE: u32 = 0x10;
pub const WIN_FLAG_NO_MAXIMIZE: u32 = 0x20;
pub const WIN_FLAG_SHADOW: u32 = 0x40;
pub const WIN_FLAG_ALPHA_HIT_TEST: u32 = 0x800;
/// Leave keyboard focus on the active window until the user clicks this one.
pub const WIN_FLAG_NO_ACTIVATE: u32 = 0x1000;
/// Borderless shell surface. Remains immediately above the wallpaper.
pub const WIN_FLAG_DESKTOP: u32 = 0x2000;
/// Deliver clicks without transferring keyboard focus (e.g. transient menus).
pub const WIN_FLAG_NO_FOCUS_ON_CLICK: u32 = 0x4000;
/// Exclude helper surfaces from the Dock without changing their focus or rendering.
pub const WIN_FLAG_SKIP_TASKBAR: u32 = 0x8000;
/// F10 goes to the program. The menu bar is on Alt+F10 instead. Set by the host
/// of a window with CMD_SET_TASK_FRAME, since creation passes only 16 bits.
pub const WIN_FLAG_OWN_F10: u32 = 0x20000;

impl Window {
    /// Cached physical origin of the client area after placement or a move. Older runtimes report the frame after a move.
    pub fn content_position(&self) -> (i32, i32) {
        let Some(position) = lib().window_content_position else { return self.get_position() };
        let (mut x, mut y) = (0, 0);
        position(self.id(), &mut x, &mut y);
        (x, y)
    }

    /// Wrap an existing top-level window control ID.
    pub fn from_id(id: u32) -> Self {
        Self {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    /// Create a new window at position (x, y) with default flags.
    /// x/y: pixel coordinates, or -1 for compositor auto-placement (CW_USEDEFAULT).
    pub fn new(title: &str, x: i32, y: i32, w: u32, h: u32) -> Self {
        let id = (lib().create_window)(title.as_ptr(), title.len() as u32, x, y, w, h, 0);
        Self {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    /// Create a new window with explicit flags (borderless, shadow, etc.).
    pub fn new_with_flags(title: &str, x: i32, y: i32, w: u32, h: u32, flags: u32) -> Self {
        let id = (lib().create_window)(title.as_ptr(), title.len() as u32, x, y, w, h, flags);
        Self {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    /// Set the window title after creation.
    pub fn set_title(&self, title: &str) {
        (lib().set_title)(self.container.ctrl.id, title.as_ptr(), title.len() as u32);
    }

    /// Restrict the published surface to [left, top, right, bottom) in source pixels.
    /// Use WIN_FLAG_ALPHA_HIT_TEST on borderless windows for matching input clipping.
    pub fn set_clip(&self, rect: Option<[i32; 4]>, scale_percent: u32) -> bool {
        let scale = if rect.is_some() { scale_percent } else { 0 };
        let [l, t, r, b] = rect.unwrap_or_default();
        lib().set_window_clip.is_some_and(|set| {
            set(self.container.ctrl.id, scale, l, t, r, b) != 0
        })
    }

    /// Replace the native right-hand title bar commands, left to right.
    /// Up to eight distinct nonzero command IDs. An empty slice clears the bar.
    pub fn set_title_actions(&self, actions: &[crate::TitleAction]) -> bool {
        crate::title_actions::valid(actions) && lib().set_title_actions.is_some_and(|set| {
            set(self.container.ctrl.id, actions.as_ptr(), actions.len() as u32) != 0
        })
    }

    /// Called on release over the same enabled command. Receives its stable ID.
    pub fn on_title_action(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |_, action| f(action));
        (lib().on_event_fn)(self.container.ctrl.id, crate::EVENT_TITLE_ACTION, thunk, ud);
    }

    pub fn destroy(&self) {
        (lib().destroy_window)(self.container.ctrl.id);
    }

    /// Resize the window (SHM buffer + back buffer + control).
    pub fn resize(&self, w: u32, h: u32) {
        (lib().resize_window)(self.container.ctrl.id, w, h);
    }

    /// Move the window to a new screen position.
    pub fn move_to(&self, x: i32, y: i32) {
        (lib().move_window)(self.container.ctrl.id, x, y);
    }

    /// Minimize the window (hide off-screen, restore via dock click).
    pub fn minimize(&self) {
        (lib().minimize_window)(self.container.ctrl.id);
    }

    /// Register a closure to be called when the window background is clicked.
    pub fn on_click(&self, mut f: impl FnMut(&ClickEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&ClickEvent { id }));
        (lib().on_click_fn)(self.container.ctrl.id, thunk, ud);
    }

    pub fn on_close(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_CLOSE, thunk, ud);
    }

    /// Keep the window alive on Alt+F4 or the close button. Replaces
    /// automatic closing and on_close. Call destroy or quit to accept.
    pub fn on_close_request(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, crate::EVENT_CLOSE_REQUEST, thunk, ud);
    }

    pub fn on_resize(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_RESIZE, thunk, ud);
    }

    /// Runs when the user or the program maximizes the window or ends that
    /// state. A changed size is reported afterwards by on_resize.
    pub fn on_maximized(&self, f: impl FnMut(bool) + 'static) {
        let f = alloc::rc::Rc::new(core::cell::RefCell::new(f));
        for event in [crate::EVENT_MAXIMIZED, crate::EVENT_RESTORED] {
            let f = f.clone();
            let (thunk, ud) = events::register(move |_, _| (f.borrow_mut())(event == crate::EVENT_MAXIMIZED));
            (lib().on_event_fn)(self.container.ctrl.id, event, thunk, ud);
        }
    }

    /// Reapply explicit colors after the compositor publishes the new palette.
    pub fn on_theme_changed(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, crate::EVENT_THEME_CHANGED, thunk, ud);
    }

    pub fn on_focus(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_FOCUS, thunk, ud);
    }

    pub fn on_blur(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_BLUR, thunk, ud);
    }

    /// Mark this window as a modal child of `owner`.
    /// The owner will be blocked until this modal window is destroyed.
    /// The modal relationship is automatically cleared when this window is destroyed.
    pub fn set_modal(&self, owner: &Window) {
        (lib().set_modal)(self.container.ctrl.id, owner.container.ctrl.id);
    }

    /// Let modal windows block their owner only, not every window of the
    /// program. For programs that decide themselves which windows take input.
    pub fn block_owners_only(on: bool) {
        if let Some(block) = lib().block_owners_only {
            block(on as u32);
        }
    }

    /// Fill the work area as with the green button, or return to the size
    /// before. `on_maximized` and `on_resize` report when it has happened.
    pub fn set_maximized(&self, on: bool) {
        if let Some(set) = lib().set_maximized {
            set(self.container.ctrl.id, on as u32);
        }
    }

    /// Keep this window directly above `owner` and open it over its middle.
    /// Unlike `set_modal`, `owner` stays usable. Call it before the first frame.
    pub fn keep_above(&self, owner: &Window) {
        if let Some(keep) = lib().keep_above {
            keep(self.container.ctrl.id, owner.container.ctrl.id);
        }
    }

    /// Register a typed key-down handler on this window.
    /// The closure receives a `KeyEvent` with keycode, char_code, and modifiers.
    /// This fires for unhandled key events that bubble up to the window.
    pub fn on_key_down(&self, mut f: impl FnMut(&KeyEvent) + 'static) {
        let (thunk, ud) = events::register(move |_id, _| {
            let ke = crate::get_key_info();
            f(&ke);
        });
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_KEY, thunk, ud);
    }

    /// Hide or show the mouse cursor for this window.
    pub fn set_cursor_visible(&self, visible: bool) {
        (lib().set_cursor_visible)(self.container.ctrl.id, if visible { 1 } else { 0 });
    }

    /// Hide the native pointer without requesting relative mouse input.
    pub fn use_software_cursor(&self) {
        (lib().set_cursor_visible)(self.container.ctrl.id, 2);
    }

    /// Register a typed key-up handler on this window.
    pub fn on_key_up(&self, mut f: impl FnMut(&KeyEvent) + 'static) {
        let (thunk, ud) = events::register(move |_id, _| {
            let ke = crate::get_key_info();
            f(&ke);
        });
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_KEY_UP, thunk, ud);
    }

    /// Mark this window as fullscreen-capable.
    /// If `auto_enter` is true, immediately enter fullscreen mode.
    pub fn set_fullscreen_capable(&self, auto_enter: bool) {
        (lib().set_fullscreen_capable)(self.container.ctrl.id, if auto_enter { 1 } else { 0 });
    }

    /// Enter fullscreen and receive Escape as an ordinary key, as games expect.
    /// Alt+Enter, Alt+Tab and Ctrl+Alt+Delete still leave fullscreen.
    pub fn enter_fullscreen_with_escape(&self) {
        (lib().set_fullscreen_capable)(self.container.ctrl.id, 3);
    }

    /// Request a return to the saved windowed bounds. Older libraries
    /// without this entry point can still exit via the system shortcut.
    pub fn exit_fullscreen(&self) {
        if let Some(exit) = lib().exit_fullscreen {
            exit(self.container.ctrl.id);
        }
    }

    /// Register a callback for when the window enters fullscreen mode.
    /// Use `get_fullscreen_info()` inside the callback to get screen dimensions and FB pointer.
    pub fn on_fullscreen_enter(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_FULLSCREEN_ENTER, thunk, ud);
    }

    /// Register a callback for when the window exits fullscreen mode.
    pub fn on_fullscreen_exit(&self, mut f: impl FnMut(&EventArgs) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&EventArgs { id }));
        (lib().on_event_fn)(self.container.ctrl.id, EVENT_FULLSCREEN_EXIT, thunk, ud);
    }
}
