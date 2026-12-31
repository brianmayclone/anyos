//! Questions before something is lost, and the field for a signature.
use crate::{app, files, paint, ui, Tool};
use anyos_std::i18n::t;
use anyos_std::{vec, Vec};
use libpdf::{Command, Segment};
use libpdfedit::Shape;
use ui::Widget;

fn window(title: &str, w: u32, h: u32) -> (ui::Window, ui::View) {
    let flags = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;
    let win = ui::Window::new_with_flags(title, -1, -1, w, h, flags);
    win.set_modal(&app().win);
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(ui::theme::colors().window_bg);
    win.add(&panel);
    (win, panel)
}
fn label(panel: &ui::View, text: &str, y: i32, w: u32, size: u32, color: u32) {
    let label = ui::Label::new(text);
    label.set_position(20, y);
    label.set_size(w, 24);
    label.set_font_size(size);
    label.set_text_color(color);
    panel.add(&label);
}
fn button(panel: &ui::View, text: &str, x: i32, y: i32, color: u32) -> ui::Button {
    let button = ui::Button::new(text);
    button.set_position(x, y);
    button.set_size(124, 32);
    button.set_color(color);
    panel.add(&button);
    button
}

pub fn unsaved(name: &str, then: fn()) {
    let tc = ui::theme::colors();
    let (win, panel) = window(t("Unsaved Changes"), 428, 148);
    let id = win.id();
    label(&panel, t("Save changes before closing?"), 18, 388, 17, tc.text);
    label(&panel, name, 50, 388, 13, tc.text_secondary);
    let close = move || ui::Window::from_id(id).destroy();
    button(&panel, t("Discard"), 20, 96, tc.control_bg).on_click(move |_| {
        close();
        then();
    });
    button(&panel, t("Cancel"), 150, 96, tc.control_bg).on_click(move |_| close());
    let save = move || {
        close();
        files::save();
        // After an error or without a place the file stays open.
        if app().doc.as_ref().is_some_and(|d| !d.editor.is_changed()) {
            then();
        }
    };
    button(&panel, t("Save"), 284, 96, tc.accent).on_click(move |_| save());
    win.on_key_down(move |e| match e.keycode {
        ui::KEY_ESCAPE => close(),
        ui::KEY_ENTER => save(),
        _ => {}
    });
}

const SIGN_W: u32 = 460;
const SIGN_H: u32 = 180;

struct Sign {
    canvas: ui::Canvas,
    lines: Vec<Vec<[f64; 2]>>,
    /// The button of the mouse is down.
    down: bool,
}
/// Only for this run of the program. A signature is not kept on the disk.
static mut SIGN: Option<Sign> = None;
fn sign() -> Option<&'static mut Sign> {
    #[allow(static_mut_refs)]
    unsafe { SIGN.as_mut() }
}

pub fn signature() {
    let tc = ui::theme::colors();
    let (win, panel) = window(t("Signature…").trim_end_matches(['…', ' ']), SIGN_W + 40, SIGN_H + 120);
    let id = win.id();
    label(&panel, t("Sign with the mouse or the touchpad."), 14, SIGN_W, 13, tc.text_secondary);
    let canvas = ui::Canvas::new(SIGN_W, SIGN_H);
    canvas.set_position(20, 44);
    canvas.set_size(SIGN_W, SIGN_H);
    canvas.set_interactive(true);
    panel.add(&canvas);
    // The last one is offered again.
    let before = sign().map(|s| core::mem::take(&mut s.lines)).unwrap_or_default();
    canvas.on_mouse_down(|x, y, button| {
        if let Some(s) = sign().filter(|_| button <= 1) {
            s.lines.push(vec![[x as f64, y as f64]]);
            s.down = true;
        }
    });
    canvas.on_mouse_move(|x, y| {
        if let Some(line) = sign().filter(|s| s.down).and_then(|s| s.lines.last_mut()) {
            let p = [x.clamp(0, SIGN_W as i32) as f64, y.clamp(0, SIGN_H as i32) as f64];
            if line[line.len() - 1] != p && line.len() < 20_000 {
                line.push(p);
                show_sign();
            }
        }
    });
    canvas.on_mouse_up(|_, _, _| {
        if let Some(s) = sign() {
            s.down = false;
        }
    });
    let pixels = |v: u32| (v as f64 * paint::scale()) as u32;
    canvas.set_pixel_size(pixels(SIGN_W), pixels(SIGN_H));
    unsafe { SIGN = Some(Sign { canvas, lines: before, down: false }) };
    show_sign();
    let close = move || ui::Window::from_id(id).destroy();
    let y = SIGN_H as i32 + 68;
    button(&panel, t("Clear"), 20, y, tc.control_bg).on_click(|_| {
        if let Some(s) = sign() {
            s.lines.clear();
        }
        show_sign();
    });
    button(&panel, t("Cancel"), SIGN_W as i32 - 238, y, tc.control_bg).on_click(move |_| close());
    let insert = move || {
        close();
        insert_sign();
    };
    button(&panel, t("Insert"), SIGN_W as i32 - 104, y, tc.accent).on_click(move |_| insert());
    win.on_key_down(move |e| match e.keycode {
        ui::KEY_ESCAPE => close(),
        ui::KEY_ENTER => insert(),
        _ => {}
    });
}

fn show_sign() {
    let Some(s) = sign() else { return };
    let (w, h) = (s.canvas.get_stride() as usize, s.canvas.get_height() as usize);
    // Always on paper, as it will be on the page.
    let mut pixels = vec![!0u32; w * h];
    let scale = w as f64 / SIGN_W as f64;
    let colour = app().styles[crate::commands::style_of(Tool::Pen)].colour;
    let mut commands = vec![Command::StrokeColour([0.75; 3]), Command::LineWidth(1.), Command::Stroke(vec![Segment::Move([24., SIGN_H as f64 - 44.]), Segment::Line([SIGN_W as f64 - 24., SIGN_H as f64 - 44.])])];
    commands.extend([Command::StrokeColour(colour), Command::LineWidth(2.4), Command::LineCap(1), Command::LineJoin(1)]);
    for line in &s.lines {
        commands.push(Command::Stroke(line.iter().enumerate().map(|(i, p)| if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) }).collect()));
    }
    libpdfraster::paint(&commands, [scale, 0., 0., scale, 0., 0.], &mut libpdfraster::Surface { pixels: &mut pixels, width: w, height: h });
    s.canvas.copy_pixels_from(&pixels);
}

fn insert_sign() {
    let (a, Some(s)) = (app(), sign()) else { return };
    let points: Vec<[f64; 2]> = s.lines.iter().flatten().copied().collect();
    if points.len() < 2 {
        return;
    }
    let edge = |i: usize, start: f64, pick: fn(f64, f64) -> f64| points.iter().fold(start, |m, p| pick(m, p[i]));
    let (l, t) = (edge(0, f64::MAX, f64::min), edge(1, f64::MAX, f64::min));
    let (w, h) = ((edge(0, 0., f64::max) - l).max(1.), (edge(1, 0., f64::max) - t).max(1.));
    let page = a.page;
    let mut style = a.styles[crate::commands::style_of(Tool::Pen)].clone();
    let Some(doc) = &mut a.doc else { return };
    let part = (170. / w).min(70. / h);
    let area = files::middle(doc, page, w * part, h * part, 0.5);
    let turned = doc.editor.document().pages()[page].rotation;
    let lines = s.lines.iter().map(|line| line.iter().map(|p| {
        let (u, v) = ((p[0] - l) / w, (p[1] - t) / h);
        // From the field, which grows down, to the page as it is turned.
        let (u, v) = match turned {
            90 => (v, u),
            180 => (1. - u, v),
            270 => (1. - v, 1. - u),
            _ => (u, 1. - v),
        };
        [area[0] + u * (area[2] - area[0]), area[1] + v * (area[3] - area[1])]
    }).collect()).collect();
    style.width = 1.4;
    let made = doc.editor.add_note(page, Shape::Ink(lines), &style);
    files::placed(page, made);
}
