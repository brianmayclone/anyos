use crate::events::ClickEvent;
use crate::{events, lib, Control, Widget, KIND_CANVAS};

leaf_control!(Canvas, KIND_CANVAS);

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        let id = (lib().create_control)(KIND_CANVAS, core::ptr::null(), 0);
        (lib().set_size)(id, w, h);
        Self {
            ctrl: Control { id },
        }
    }

    /// Use a fixed pixel backing for drawing. Layout and mouse positions
    /// stay logical. Pass (0, 0) to track the widget size again. Refresh
    /// cached buffer pointers after success. Older runtimes return false.
    pub fn set_pixel_size(&self, w: u32, h: u32) -> bool {
        lib().canvas_set_pixel_size.is_some_and(|set| set(self.ctrl.id, w, h) != 0)
    }

    pub fn set_pixel(&self, x: i32, y: i32, color: u32) {
        (lib().canvas_set_pixel)(self.ctrl.id, x, y, color);
    }

    pub fn clear(&self, color: u32) {
        (lib().canvas_clear)(self.ctrl.id, color);
    }

    pub fn fill_rect(&self, x: i32, y: i32, w: u32, h: u32, color: u32) {
        (lib().canvas_fill_rect)(self.ctrl.id, x, y, w, h, color);
    }

    pub fn draw_line(&self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        (lib().canvas_draw_line)(self.ctrl.id, x0, y0, x1, y1, color);
    }

    pub fn draw_rect(&self, x: i32, y: i32, w: u32, h: u32, color: u32, thickness: u32) {
        (lib().canvas_draw_rect)(self.ctrl.id, x, y, w, h, color, thickness);
    }

    pub fn draw_circle(&self, cx: i32, cy: i32, radius: i32, color: u32) {
        (lib().canvas_draw_circle)(self.ctrl.id, cx, cy, radius, color);
    }

    pub fn fill_circle(&self, cx: i32, cy: i32, radius: i32, color: u32) {
        (lib().canvas_fill_circle)(self.ctrl.id, cx, cy, radius, color);
    }

    pub fn get_buffer(&self) -> *mut u32 {
        (lib().canvas_get_buffer)(self.ctrl.id)
    }

    pub fn get_stride(&self) -> u32 {
        (lib().canvas_get_stride)(self.ctrl.id)
    }

    /// Get the current canvas height in pixels (may change when docked).
    pub fn get_height(&self) -> u32 {
        (lib().canvas_get_height)(self.ctrl.id)
    }

    /// Enable interactive mode: mouse_move fires EVENT_CHANGE for drag-drawing.
    pub fn set_interactive(&self, enabled: bool) {
        (lib().canvas_set_interactive)(self.ctrl.id, enabled as u32);
    }

    /// Track mouse motion and forward Tab and Shift+Tab to the focused
    /// console without moving focus to another control in the same window.
    /// Call set_interactive to return to regular keyboard navigation.
    pub fn set_console_input(&self) {
        (lib().canvas_set_interactive)(self.ctrl.id, 3);
    }

    /// Get the last mouse position and button state.
    pub fn get_mouse(&self) -> (i32, i32, u32) {
        let mut x = 0i32;
        let mut y = 0i32;
        let mut button = 0u32;
        (lib().canvas_get_mouse)(self.ctrl.id, &mut x, &mut y, &mut button);
        (x, y, button)
    }

    /// Draw a filled ellipse.
    pub fn fill_ellipse(&self, cx: i32, cy: i32, rx: i32, ry: i32, color: u32) {
        (lib().canvas_fill_ellipse)(self.ctrl.id, cx, cy, rx, ry, color);
    }

    /// Draw an ellipse outline.
    pub fn draw_ellipse(&self, cx: i32, cy: i32, rx: i32, ry: i32, color: u32) {
        (lib().canvas_draw_ellipse)(self.ctrl.id, cx, cy, rx, ry, color);
    }

    /// Flood fill starting at (x, y) with the given color.
    pub fn flood_fill(&self, x: i32, y: i32, color: u32) {
        (lib().canvas_flood_fill)(self.ctrl.id, x, y, color);
    }

    /// Draw a thick line (filled circles along Bresenham path).
    pub fn draw_thick_line(&self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32, thickness: u32) {
        (lib().canvas_draw_thick_line)(self.ctrl.id, x0, y0, x1, y1, color, thickness);
    }

    /// Read a single pixel. Returns 0 if out of bounds.
    pub fn get_pixel(&self, x: i32, y: i32) -> u32 {
        (lib().canvas_get_pixel)(self.ctrl.id, x, y)
    }

    /// Copy pixel data from a source slice into the canvas.
    pub fn copy_pixels_from(&self, src: &[u32]) {
        (lib().canvas_copy_from)(self.ctrl.id, src.as_ptr(), src.len() as u32);
    }

    /// Take one part `[left, top, width, height]` from a picture as large as the
    /// canvas. Only this part is drawn again.
    pub fn update_rect(&self, src: &[u32], area: [u32; 4]) {
        (lib().canvas_update_rect)(self.ctrl.id, src.as_ptr(), src.len() as u32, area.as_ptr());
    }

    /// Copy canvas pixels into a destination buffer. Returns count copied.
    pub fn copy_pixels_to(&self, dst: &mut [u32]) -> usize {
        (lib().canvas_copy_to)(self.ctrl.id, dst.as_mut_ptr(), dst.len() as u32) as usize
    }

    /// Draw text into the canvas using the system font engine.
    ///
    /// `font_id`: 0 = system, 1 = bold, 2 = thin, 3 = italic, 4 = mono (JetBrains Mono).
    pub fn draw_text(&self, x: i32, y: i32, color: u32, font_id: u32, size: u16, text: &str) {
        (lib().canvas_draw_text)(
            self.ctrl.id,
            x,
            y,
            color,
            font_id,
            size,
            text.as_ptr(),
            text.len() as u32,
        );
    }

    /// Register callback for click events.
    pub fn on_click(&self, mut f: impl FnMut(&ClickEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&ClickEvent { id }));
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }

    /// Register callback for mouse_down events (fires on button press).
    pub fn on_mouse_down(&self, mut f: impl FnMut(i32, i32, u32) + 'static) {
        let canvas_id = self.ctrl.id;
        let (thunk, ud) = events::register(move |_id, _| {
            let mut x = 0i32;
            let mut y = 0i32;
            let mut button = 0u32;
            (lib().canvas_get_mouse)(canvas_id, &mut x, &mut y, &mut button);
            f(x, y, button);
        });
        (lib().on_event_fn)(self.ctrl.id, crate::EVENT_MOUSE_DOWN, thunk, ud);
    }

    /// Register callback for mouse_up events.
    pub fn on_mouse_up(&self, mut f: impl FnMut(i32, i32, u32) + 'static) {
        let canvas_id = self.ctrl.id;
        let (thunk, ud) = events::register(move |_id, _| {
            let mut x = 0i32;
            let mut y = 0i32;
            let mut button = 0u32;
            (lib().canvas_get_mouse)(canvas_id, &mut x, &mut y, &mut button);
            f(x, y, button);
        });
        (lib().on_event_fn)(self.ctrl.id, crate::EVENT_MOUSE_UP, thunk, ud);
    }

    /// Read the delta of the wheel event being delivered to this canvas.
    pub fn wheel_delta(id: u32) -> i32 {
        (lib().canvas_get_wheel)(id)
    }

    /// Register a typed wheel-scroll handler. The closure receives the
    /// signed delta — positive = wheel up, negative = wheel down.
    /// Backed by EVENT_SCROLL, which libanyui now fires on every scroll
    /// against this canvas (in addition to the legacy synthesised
    /// MOUSE_DOWN with button 2/3 for backwards compatibility).
    pub fn on_wheel(&self, mut f: impl FnMut(i32) + 'static) {
        let canvas_id = self.ctrl.id;
        let (thunk, ud) = events::register(move |_id, _| {
            let dz = (lib().canvas_get_wheel)(canvas_id);
            f(dz);
        });
        (lib().on_event_fn)(self.ctrl.id, crate::EVENT_SCROLL, thunk, ud);
    }

    /// Receive relative physical-pixel motion while the focused window
    /// hides the cursor. One visible canvas per window should subscribe.
    /// Button events use the canvas center. Wheel input stays independent.
    pub fn on_mouse_delta(&self, mut f: impl FnMut(i32, i32) + 'static) {
        let canvas_id = self.ctrl.id;
        let (thunk, ud) = events::register(move |_, _| {
            let (mut dx, mut dy) = (0, 0);
            (lib().canvas_get_mouse)(canvas_id, &mut dx, &mut dy, core::ptr::null_mut());
            f(dx, dy);
        });
        (lib().on_event_fn)(canvas_id, crate::EVENT_MOUSE_DELTA, thunk, ud);
    }

    /// Register callback for mouse move events (fires on every cursor movement over the canvas).
    pub fn on_mouse_move(&self, mut f: impl FnMut(i32, i32) + 'static) {
        let canvas_id = self.ctrl.id;
        let (thunk, ud) = events::register(move |_id, _| {
            let mut x = 0i32;
            let mut y = 0i32;
            let mut button = 0u32;
            (lib().canvas_get_mouse)(canvas_id, &mut x, &mut y, &mut button);
            f(x, y);
        });
        (lib().on_event_fn)(self.ctrl.id, crate::EVENT_MOUSE_MOVE, thunk, ud);
    }

    /// Register callback for mouse drag (requires `set_interactive(true)`).
    pub fn on_draw(&self, mut f: impl FnMut(i32, i32, u32) + 'static) {
        let canvas_id = self.ctrl.id;
        let (thunk, ud) = events::register(move |_id, _| {
            let mut x = 0i32;
            let mut y = 0i32;
            let mut button = 0u32;
            (lib().canvas_get_mouse)(canvas_id, &mut x, &mut y, &mut button);
            f(x, y, button);
        });
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}
