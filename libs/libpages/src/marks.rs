//! Draws selection, caret and handles above the picture of a page.
use crate::contract::{Area, Command, Mark, MarkColour, Point, Rect, Surface};
use crate::layout::from_page;
use crate::pixels::{fill, frame_box, handles, rgb};
use alloc::vec::Vec;
use libpdf::Segment;
use libpdfraster::{floor, paint_part};

/// Points of the window around a handle that belong to it.
pub const HANDLE: f64 = 9.;

pub struct Look {
    pub accent: u32,
    /// Pixels for a point of the window.
    pub scale: f64,
    /// The caret is visible in this part of its rhythm.
    pub caret: bool,
}

fn path(points: &[Point], close: bool) -> Vec<Segment> {
    let ends = close.then_some(Segment::Close);
    points.iter().enumerate().map(|(i, p)| if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) }).chain(ends).collect()
}
fn pixel(v: f64) -> i32 {
    floor(v + 0.5)
}
fn inside(b: Rect, area: Area) -> Area {
    let b = b.map(pixel);
    [b[0].max(area[0]), b[1].max(area[1]), b[2].min(area[2]), b[3].min(area[3])]
}

/// `view` leads from the page to the pixels, `area` is what is seen of it.
pub fn draw(marks: &[Mark], view: [f64; 6], area: Area, look: &Look, on: &mut Surface) {
    let size = (on.width, on.height);
    let colour = |c: MarkColour| match c {
        MarkColour::Accent => (look.accent & 0xff_ffff, 0.35),
        MarkColour::Found => (0xffd60a, 0.4),
        MarkColour::FoundNow => (0xff9500, 0.6),
        MarkColour::Rgb(c) => (c & 0xff_ffff, 0.35),
    };
    for mark in marks {
        match mark {
            Mark::Areas { quads, colour: c } => {
                let (c, alpha) = colour(*c);
                let mut commands = alloc::vec![Command::FillColour(rgb(c)), Command::FillAlpha(alpha)];
                commands.extend(quads.iter().map(|q| Command::Fill { path: path(q, true), even_odd: false }));
                paint_part(&commands, view, on, area);
            }
            Mark::Fillable(r) => fill(on.pixels, size, inside(from_page(view, *r), area), look.accent, 26),
            Mark::Caret { top, bottom } => {
                if look.caret {
                    let b = from_page(view, [top[0], top[1], bottom[0], bottom[1]]);
                    let thick = (1.5 * look.scale).max(1.);
                    if b[3] - b[1] >= b[2] - b[0] {
                        fill(on.pixels, size, inside([b[0] - thick / 2., b[1], b[0] + thick / 2., b[3]], area), 0, 255);
                    } else {
                        // Text that is turned.
                        fill(on.pixels, size, inside([b[0], b[1] - thick / 2., b[2], b[1] + thick / 2.], area), 0, 255);
                    }
                }
            }
            Mark::Frame { area: r, handles: can } => {
                let b = from_page(view, *r);
                let thick = pixel(look.scale).max(1);
                frame_box(on.pixels, size, [pixel(b[0]) - 2 * thick, pixel(b[1]) - 2 * thick, pixel(b[2]) + 2 * thick, pixel(b[3]) + 2 * thick], look.accent, thick);
                if *can {
                    for c in handles(b) {
                        for (by, colour) in [(5., look.accent), (3.5, 0xff_ffff)] {
                            let by = by * look.scale;
                            fill(on.pixels, size, [c[0] - by, c[1] - by, c[0] + by, c[1] + by].map(pixel), colour, 255);
                        }
                    }
                }
            }
            Mark::Line { from, to, colour: c } => {
                let points = path(&[*from, *to], false);
                let width = look.scale / view[0].abs().max(view[1].abs()).max(1e-6);
                paint_part(&[Command::StrokeColour(rgb(colour(*c).0)), Command::LineWidth(width), Command::Stroke(points)], view, on, area);
            }
            Mark::Drawing(commands) => paint_part(commands, view, on, area),
        }
    }
}
