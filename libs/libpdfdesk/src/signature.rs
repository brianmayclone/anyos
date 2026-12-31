//! The field to sign in.
use crate::{dialog, Desk};
use alloc::{rc::Rc, vec, vec::Vec};
use anyos_std::i18n::t;
use core::cell::RefCell;
use libanyui_client as ui;
use libpdf::{Command, Segment};
use libpdfpages::Tool;
use ui::Widget;

const SIGN_W: u32 = 460;
const SIGN_H: u32 = 180;

struct Sign {
    canvas: ui::Canvas,
    lines: Vec<Vec<[f64; 2]>>,
    colour: [f64; 3],
    /// The button of the mouse is down.
    down: bool,
}

impl Sign {
    fn show(&self) {
        let (w, h) = (self.canvas.get_stride() as usize, self.canvas.get_height() as usize);
        // Always on paper, as it will be on the page.
        let mut pixels = vec![!0u32; w * h];
        let scale = w as f64 / SIGN_W as f64;
        let mut commands = vec![Command::StrokeColour([0.75; 3]), Command::LineWidth(1.), Command::Stroke(vec![Segment::Move([24., SIGN_H as f64 - 44.]), Segment::Line([SIGN_W as f64 - 24., SIGN_H as f64 - 44.])])];
        commands.extend([Command::StrokeColour(self.colour), Command::LineWidth(2.4), Command::LineCap(1), Command::LineJoin(1)]);
        for line in &self.lines {
            commands.push(Command::Stroke(line.iter().enumerate().map(|(i, p)| if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) }).collect()));
        }
        libpdfraster::paint(&commands, [scale, 0., 0., scale, 0., 0.], &mut libpdfraster::Surface { pixels: &mut pixels, width: w, height: h });
        self.canvas.copy_pixels_from(&pixels);
    }
}

impl Desk {
    pub(crate) fn signature(self) {
        let Some((_, pdf)) = (self.pdf)() else { return };
        let tc = ui::theme::colors();
        let (win, panel) = dialog::window((self.host.window)(), t("Signature…").trim_end_matches(['…', ' ']), SIGN_W + 40, SIGN_H + 120);
        let id = win.id();
        dialog::label(&panel, t("Sign with the mouse or the touchpad."), 14, SIGN_W, 13, tc.text_secondary);
        let canvas = ui::Canvas::new(SIGN_W, SIGN_H);
        canvas.set_position(20, 44);
        canvas.set_size(SIGN_W, SIGN_H);
        canvas.set_interactive(true);
        panel.add(&canvas);
        let pixels = |v: u32| v * ui::theme::get_scale_factor().max(100) / 100;
        canvas.set_pixel_size(pixels(SIGN_W), pixels(SIGN_H));
        // The last one is offered again. It is not kept on the disk.
        let sign = Rc::new(RefCell::new(Sign { canvas, lines: (self.bar)().signature.clone(), colour: pdf.style_of(Tool::Pen).colour, down: false }));
        sign.borrow().show();
        let s = sign.clone();
        canvas.on_mouse_down(move |x, y, button| {
            if button <= 1 {
                let mut s = s.borrow_mut();
                s.lines.push(vec![[x as f64, y as f64]]);
                s.down = true;
            }
        });
        let s = sign.clone();
        canvas.on_mouse_move(move |x, y| {
            let mut s = s.borrow_mut();
            let p = [x.clamp(0, SIGN_W as i32) as f64, y.clamp(0, SIGN_H as i32) as f64];
            let down = s.down;
            if let Some(line) = s.lines.last_mut().filter(|l| down && l[l.len() - 1] != p && l.len() < 20_000) {
                line.push(p);
                s.show();
            }
        });
        let s = sign.clone();
        canvas.on_mouse_up(move |_, _, _| s.borrow_mut().down = false);
        let close = move || ui::Window::from_id(id).destroy();
        let y = SIGN_H as i32 + 68;
        let s = sign.clone();
        dialog::button(&panel, t("Clear"), 20, y, tc.control_bg).on_click(move |_| {
            let mut s = s.borrow_mut();
            s.lines.clear();
            s.show();
        });
        dialog::button(&panel, t("Cancel"), SIGN_W as i32 - 238, y, tc.control_bg).on_click(move |_| close());
        let insert = move || {
            let lines = sign.borrow().lines.clone();
            close();
            let Some((view, pdf)) = (self.pdf)() else { return };
            let page = view.page();
            self.host.react(pdf.add_signature(page, view.seen_part(page), &lines));
            (self.bar)().signature = lines;
        };
        let by_key = insert.clone();
        dialog::button(&panel, t("Insert"), SIGN_W as i32 - 104, y, tc.accent).on_click(move |_| insert());
        win.on_key_down(move |e| match e.keycode {
            ui::KEY_ESCAPE => close(),
            ui::KEY_ENTER => by_key(),
            _ => {}
        });
    }
}
