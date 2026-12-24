//! What both design surfaces have in common: the sheet that takes the mouse,
//! the frame of the window and the buttons for the view.

use alloc::rc::Rc;
use anyos_std::i18n::t;
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use ui::IconType;

use crate::logic::form_editor::Event;
use crate::ui::designer_toolbox::{dragged_kind, Toolbox};

/// The window's inside on the sheet, before zooming.
pub const FORM_X: i32 = 40;
pub const FORM_Y: i32 = 68;
pub const TITLE_H: i32 = 30;
pub const BORDER: i32 = 40;
pub const BAR_H: u32 = 38;
pub const HANDLE: i32 = 7;

/// Takes what the user does. It is handled after the callback.
pub type Send = Rc<dyn Fn(Event)>;

pub fn tool(icon: &str, hint: &str, left: i32) -> ui::PlainButton {
    let button = ui::PlainButton::new("");
    button.set_dock(ui::DOCK_LEFT);
    button.set_size(30, 30);
    button.set_margin(left, 4, 0, 4);
    button.set_system_icon(icon, IconType::Outline, ui::theme::colors().text, 18);
    button.set_tooltip(t(hint));
    button
}

/// Zoom and trying out, at the right end of the bar. Returns the zoom's label.
pub fn view_tools(bar: &ui::View, try_hint: &str, send: &Send, try_out: impl FnMut() + 'static) -> ui::Label {
    let zoomer = |icon: &str, hint: &str, delta: i32| {
        let tool = tool(icon, hint, 0);
        tool.set_dock(ui::DOCK_RIGHT);
        let send = send.clone();
        tool.on_click(move |_| send(Event::Zoom(delta)));
        tool
    };
    let start = tool("player-play", try_hint, 0);
    start.set_dock(ui::DOCK_RIGHT);
    start.set_margin(8, 4, 8, 4);
    let try_out = RefCell::new(try_out);
    start.on_click(move |_| (try_out.borrow_mut())());
    bar.add(&start);
    bar.add(&zoomer("plus", "Zoom in", 10));
    let label = ui::Label::new("100%");
    label.set_dock(ui::DOCK_RIGHT);
    label.set_size(44, 30);
    label.set_margin(0, 4, 0, 0);
    label.set_text_align(ui::TEXT_ALIGN_CENTER);
    label.set_font_size(12);
    label.set_text_color(ui::theme::colors().text_secondary);
    label.set_tooltip(t("Reset zoom"));
    let reset = send.clone();
    label.on_click(move |_| reset(Event::Zoom(0)));
    bar.add(&label);
    bar.add(&zoomer("minus", "Zoom out", -10));
    label
}

/// The window the form will be shown in, and its title.
pub fn window_frame(content: &ui::View, title: &str) -> (ui::View, ui::Label) {
    let tc = ui::theme::colors();
    let frame = ui::View::new();
    frame.set_color(tc.toolbar_bg);
    frame.set_style(ui::STYLE_BORDER, tc.input_border);
    frame.set_style(ui::STYLE_RADIUS, 10);
    content.add(&frame);
    let title = ui::Label::new(title);
    title.set_text_align(ui::TEXT_ALIGN_CENTER);
    title.set_text_color(tc.text_secondary);
    frame.add(&title);
    (frame, title)
}

/// Mouse and dropped controls, in the window's coordinates.
pub fn wire_mouse(sheet: ui::Canvas, scroll: ui::ScrollView, zoom: &Rc<Cell<u32>>, toolbox: &Toolbox, send: &Send) {
    let to_form = {
        let zoom = zoom.clone();
        move |x: i32, y: i32| {
            let back = |v: i32| (v * 100).div_euclid(zoom.get() as i32);
            (back(x) - FORM_X, back(y) - FORM_Y)
        }
    };
    // The middle button moves the view.
    let pan = Rc::new(Cell::new(None::<(i32, i32, i32, i32)>));
    let (place, chosen, held, send_to) = (to_form.clone(), toolbox.chosen(), pan.clone(), send.clone());
    sheet.on_mouse_down(move |x, y, button| {
        if button & 4 != 0 {
            let (sx, sy) = scroll.scroll_offsets();
            held.set(Some((x - sx, y - sy, sx, sy)));
            return;
        }
        sheet.focus();
        let (x, y) = place(x, y);
        let more = ui::get_modifiers() & (ui::MOD_SHIFT | ui::MOD_CTRL) != 0;
        match chosen.take().filter(|_| button & 1 != 0) {
            Some(kind) => send_to(Event::Drop { x, y, kind }),
            None => send_to(Event::Down { x, y, more, drag: button & 1 != 0 }),
        }
    });
    let (place, held, send_to) = (to_form.clone(), pan.clone(), send.clone());
    sheet.on_mouse_move(move |x, y| {
        let (_, _, button) = sheet.get_mouse();
        if let Some((from_x, from_y, sx, sy)) = held.get() {
            if button & 4 != 0 {
                let (now_x, now_y) = scroll.scroll_offsets();
                scroll.set_scroll_offsets(sx - (x - now_x - from_x), sy - (y - now_y - from_y));
                return;
            }
            held.set(None);
        }
        let (x, y) = place(x, y);
        send_to(Event::Move { x, y });
    });
    let (place, send_to) = (to_form.clone(), send.clone());
    sheet.on_mouse_up(move |x, y, _| {
        pan.set(None);
        let (x, y) = place(x, y);
        send_to(Event::Up { x, y });
    });
    let (place, send_to) = (to_form.clone(), send.clone());
    sheet.on_double_click(move |_| {
        let (x, y, _) = sheet.get_mouse();
        let (x, y) = place(x, y);
        send_to(Event::DoubleClick { x, y });
    });
    // Nothing tells of moves while something is dragged in, so look.
    let hover = Rc::new(Cell::new(0));
    let stop = {
        let (hover, send) = (hover.clone(), send.clone());
        move || {
            let timer = hover.replace(0);
            if timer != 0 {
                ui::kill_timer(timer);
                send(Event::Hover(None));
            }
        }
    };
    let (place, send_to, end) = (to_form.clone(), send.clone(), stop.clone());
    sheet.on_drag_enter(move |_| {
        ui::drag_accept(ui::DND_EFFECT_COPY);
        end();
        let (place, send_to, end) = (place.clone(), send_to.clone(), end.clone());
        let last = Cell::new(None);
        hover.set(ui::set_timer(40, move || {
            let Some(at) = ui::drag_pos() else { return end() };
            if last.replace(Some(at)) != Some(at) {
                let (left, top) = sheet.get_abs_position();
                send_to(Event::Hover(Some(place(at.0 - left, at.1 - top))));
            }
        }));
    });
    let end = stop.clone();
    sheet.on_drag_leave(move |_| end());
    let send = send.clone();
    sheet.on_drop(move |_| {
        stop();
        let (x, y) = match ui::drag_pos() {
            Some((x, y)) => {
                let (left, top) = sheet.get_abs_position();
                (x - left, y - top)
            }
            None => {
                let (x, y, _) = sheet.get_mouse();
                (x, y)
            }
        };
        let (x, y) = to_form(x, y);
        if let Some(kind) = dragged_kind() {
            send(Event::Drop { x, y, kind });
        }
    });
}
