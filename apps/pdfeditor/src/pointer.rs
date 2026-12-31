//! Pointer on the pages: choose text, draw, move and resize.
use crate::layout::{around, from_page};
use crate::{app, changed, commands, paint, ui, writing, Tool};
use anyos_std::{vec, Vec};
use libpdf::{Command, Path, Rect, Segment};
use libpdfedit::{words, FieldKind, Kind, Shape};

#[derive(Clone, PartialEq)]
pub enum Drag {
    None,
    /// From a place between letters.
    Text { page: usize, from: usize },
    Note { page: usize, object: usize, start: [f64; 2], from: Rect, to: Rect, corner: Option<usize> },
    Shape { page: usize, kind: Kind, from: [f64; 2], to: [f64; 2] },
    Pen { page: usize, line: Vec<[f64; 2]> },
}

/// How far a note is on its way.
pub fn moving(object: usize) -> Option<(Rect, Rect)> {
    match &app().drag {
        Drag::Note { object: o, from, to, .. } if *o == object => Some((*from, *to)),
        _ => None,
    }
}
pub fn can_resize(kind: Kind) -> bool {
    matches!(kind, Kind::Text | Kind::Square | Kind::Circle | Kind::Line | Kind::Arrow | Kind::Ink | Kind::Picture)
}
fn can_choose(kind: Kind) -> bool {
    !matches!(kind, Kind::Field | Kind::Link)
}

fn path(points: &[[f64; 2]]) -> Path {
    points.iter().enumerate().map(|(i, p)| if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) }).collect()
}
/// What is being drawn.
pub fn preview(page: usize) -> Option<Vec<Command>> {
    let a = app();
    let style = &a.styles[commands::style_of(a.tool)];
    let mut out = vec![Command::StrokeColour(style.colour), Command::LineWidth(style.width), Command::LineCap(1), Command::LineJoin(1)];
    match &a.drag {
        Drag::Pen { page: p, line } if *p == page => out.push(Command::Stroke(path(line))),
        Drag::Shape { page: p, kind, from, to } if *p == page => {
            let look = libpdfedit::shape(*kind, *from, *to, style);
            out.push(Command::Stroke(look));
        }
        _ => return None,
    }
    Some(out)
}

/// The page under the pointer and the place on it.
fn place(x: i32, y: i32) -> Option<(usize, [f64; 2])> {
    let a = app();
    a.doc.as_ref()?;
    let page = a.layout.page_at((y + a.main.offset().1) as f64);
    a.layout.pages.get(page)?;
    on_page(page, x, y)
}
fn on_page(page: usize, x: i32, y: i32) -> Option<(usize, [f64; 2])> {
    let s = paint::scale();
    Some((page, paint::point(paint::pixel_view(page), x as f64 * s, y as f64 * s)?))
}

pub fn connect() {
    let canvas = &app().main.canvas;
    canvas.on_mouse_down(down);
    canvas.on_mouse_move(drag);
    canvas.on_mouse_up(|_, _, _| up());
    app().main.scroll.on_scroll(|_| {
        let a = app();
        if a.main.stick() {
            a.dirty = true;
        }
    });
}

/// The time and place of the last click.
static mut LAST: (u32, i32, i32) = (0, 0, 0);
fn is_double(x: i32, y: i32) -> bool {
    let now = anyos_std::sys::uptime_ms();
    let last = unsafe { LAST };
    let double = now.wrapping_sub(last.0) < 450 && (x - last.1).abs() < 5 && (y - last.2).abs() < 5;
    unsafe { LAST = (if double { 0 } else { now }, x, y) };
    double
}

/// The field of a form at a place on the page.
fn field_at(page: usize, p: [f64; 2]) -> Option<usize> {
    let editor = &app().doc.as_ref()?.editor;
    let found = editor.notes(page).into_iter().rev().find(|n| n.kind == Kind::Field && p[0] >= n.area[0] && p[0] <= n.area[2] && p[1] >= n.area[1] && p[1] <= n.area[3])?;
    editor.field(found.object).filter(|f| !f.read_only && f.kind != FieldKind::Other).map(|_| found.object)
}

/// A note and perhaps one of its corners.
fn hit(page: usize, x: i32, y: i32) -> Option<(usize, Rect, Option<usize>, bool)> {
    let a = app();
    let doc = a.doc.as_ref()?;
    let (m, s) = (paint::pixel_view(page), paint::scale());
    let (x, y) = (x as f64 * s, y as f64 * s);
    if let Some(note) = a.note.filter(|n| n.0 == page).and_then(|n| doc.editor.note(n.1)) {
        let corner = paint::handles(from_page(m, note.area)).iter().position(|c| (c[0] - x).abs() < 9. * s && (c[1] - y).abs() < 9. * s);
        if corner.is_some() && can_resize(note.kind) && !note.locked {
            return Some((note.object, note.area, corner, false));
        }
    }
    let inside = |r: Rect| {
        let b = from_page(m, r);
        x > b[0] - 3. * s && x < b[2] + 3. * s && y > b[1] - 3. * s && y < b[3] + 3. * s
    };
    doc.editor.notes(page).into_iter().rev().find(|n| can_choose(n.kind) && inside(n.area)).map(|n| {
        // Marks belong to their text and stay there.
        let fixed = n.locked || matches!(n.kind, Kind::Highlight | Kind::Underline | Kind::Strike);
        (n.object, n.area, None, fixed)
    })
}

fn down(x: i32, y: i32, button: u32) {
    let a = app();
    // The wheel reports here too.
    if button > 1 {
        return;
    }
    let double = is_double(x, y);
    let form = a.field.as_ref().is_some_and(|f| f.form.is_some() && f.line.is_none());
    if writing::finish() {
        a.tool = Tool::Select;
        changed();
        // In a form the next field follows at once.
        if !form {
            return;
        }
    }
    let Some((page, p)) = place(x, y) else { return };
    a.page = page;
    a.main.canvas.focus();
    match a.tool {
        Tool::Select => {
            let found = hit(page, x, y);
            if let Some(field) = field_at(page, p).filter(|_| found.is_none()) {
                a.chosen = None;
                a.note = None;
                if commands::may_change(move || writing::fill(page, field)) {
                    writing::fill(page, field);
                }
                return changed();
            }
            a.chosen = None;
            a.note = found.as_ref().map(|f| (page, f.0));
            if let Some((object, area, corner, fixed)) = found {
                if double {
                    commands::run(commands::EDIT_TEXT);
                } else if !fixed && commands::may_change(|| {}) {
                    a.drag = Drag::Note { page, object, start: p, from: area, to: area, corner };
                }
            } else if let Some(doc) = &a.doc {
                let drawing = a.paint.drawing(doc, page);
                let at = words::nearest(&drawing.letters, p);
                if double && words::on_text(&drawing.letters, p) {
                    let letter = drawing.letters.iter().position(|l| words::on_text(core::slice::from_ref(l), p)).unwrap_or(at);
                    a.chosen = Some((page, words::word(&drawing.letters, letter)));
                } else {
                    a.drag = Drag::Text { page, from: at };
                }
            }
        }
        Tool::Mark(_) => {
            if let Some(doc) = &a.doc {
                a.chosen = None;
                a.drag = Drag::Text { page, from: words::nearest(&a.paint.drawing(doc, page).letters, p) };
            }
        }
        Tool::Text => writing::begin_text(page, x, y),
        Tool::Note => writing::begin_note(page, p, x, y),
        Tool::Pen => a.drag = Drag::Pen { page, line: vec![p] },
        Tool::Shape(kind) => a.drag = Drag::Shape { page, kind, from: p, to: p },
    }
    changed();
}

fn drag(x: i32, y: i32) {
    let a = app();
    let page = match &a.drag {
        Drag::None => return,
        Drag::Text { page, .. } | Drag::Note { page, .. } | Drag::Shape { page, .. } | Drag::Pen { page, .. } => *page,
    };
    let Some((_, p)) = on_page(page, x, y) else { return };
    let Some(doc) = &a.doc else { return };
    let c = doc.editor.document().pages()[page].crop;
    let inside = [p[0].clamp(c[0], c[2]), p[1].clamp(c[1], c[3])];
    let even = ui::get_modifiers() & ui::MOD_SHIFT != 0;
    match &mut a.drag {
        Drag::Text { from, .. } => {
            let to = words::nearest(&a.paint.drawing(doc, page).letters, p);
            a.chosen = (to != *from).then(|| (page, to.min(*from)..to.max(*from)));
        }
        Drag::Note { start, from, to, corner, .. } => {
            let by = [p[0] - start[0], p[1] - start[1]];
            match corner {
                None => {
                    // A part always stays on the page, or nobody could reach it.
                    let room = 8.;
                    let by = [0, 1].map(|i| by[i].clamp((c[i] + room - from[i + 2]).min(0.), (c[i + 2] - room - from[i]).max(0.)));
                    *to = [from[0] + by[0], from[1] + by[1], from[2] + by[0], from[3] + by[1]];
                }
                Some(corner) => *to = resized(page, *from, *corner, inside, even || is_picture(page, *from)),
            }
        }
        Drag::Shape { kind, from, to, .. } => {
            *to = inside;
            if even {
                let d = [to[0] - from[0], to[1] - from[1]];
                if matches!(kind, Kind::Line | Kind::Arrow) {
                    // Level or upright.
                    to[(d[0].abs() > d[1].abs()) as usize] = from[(d[0].abs() > d[1].abs()) as usize];
                } else {
                    let side = d[0].abs().min(d[1].abs());
                    *to = [from[0] + side * d[0].signum(), from[1] + side * d[1].signum()];
                }
            }
        }
        Drag::Pen { line, .. } => {
            let last = line[line.len() - 1];
            let far = (inside[0] - last[0]).abs() + (inside[1] - last[1]).abs();
            if far * a.layout.scale > 1.5 && line.len() < 20_000 {
                line.push(inside);
            }
        }
        Drag::None => {}
    }
    a.dirty = true;
}

fn is_picture(page: usize, area: Rect) -> bool {
    let a = app();
    a.note.filter(|n| n.0 == page).and_then(|n| a.doc.as_ref()?.editor.note(n.1)).is_some_and(|n| n.kind == Kind::Picture && n.area == area)
}
/// The corner goes to a place and the one across from it stays.
fn resized(page: usize, from: Rect, corner: usize, to: [f64; 2], even: bool) -> Rect {
    // Corners are counted as they are seen.
    let m = paint::pixel_view(page);
    let seen = paint::handles(from_page(m, from));
    let Some(back) = libpdf::draw::inverse(m) else { return from };
    let fixed = libpdf::draw::at(back, seen[(corner + 2) % 4]);
    let start = libpdf::draw::at(back, seen[corner]);
    let size = [start[0] - fixed[0], start[1] - fixed[1]];
    let mut new = [to[0] - fixed[0], to[1] - fixed[1]];
    for i in 0..2 {
        // Not smaller than a few points, and never turned inside out.
        new[i] = if size[i] < 0. { new[i].min(-6.) } else { new[i].max(6.) };
    }
    if even && size[0].abs() > 1e-3 && size[1].abs() > 1e-3 {
        let part = (new[0] / size[0]).max(new[1] / size[1]);
        new = [size[0] * part, size[1] * part];
    }
    around(fixed, [fixed[0] + new[0], fixed[1] + new[1]])
}

fn up() {
    let a = app();
    let drag = core::mem::replace(&mut a.drag, Drag::None);
    let style = a.styles[commands::style_of(a.tool)].clone();
    let Some(doc) = &mut a.doc else { return };
    match drag {
        Drag::None => return,
        Drag::Text { .. } => {
            if let Tool::Mark(kind) = a.tool {
                commands::mark(kind);
            }
        }
        Drag::Note { page, object, from, to, .. } => {
            if from != to {
                doc.editor.place_note(object, to);
                commands::notes_changed(page);
            }
        }
        Drag::Shape { page, kind, from, to } => {
            let far = (to[0] - from[0]).abs().max((to[1] - from[1]).abs());
            if far * a.layout.scale > 4. {
                let shape = match kind {
                    Kind::Line | Kind::Arrow => Shape::Line { from, to, arrow: kind == Kind::Arrow },
                    _ => {
                        let r = around(from, to);
                        Shape::Box { kind, area: [r[0], r[1], r[2].max(r[0] + 4.), r[3].max(r[1] + 4.)] }
                    }
                };
                let made = doc.editor.add_note(page, shape, &style);
                a.note = made.map(|n| (page, n));
                a.tool = Tool::Select;
                commands::notes_changed(page);
            }
        }
        Drag::Pen { page, mut line } => {
            if line.len() == 1 {
                // A dot.
                line.push([line[0][0] + 0.1, line[0][1]]);
            }
            // The pen stays in the hand for the next line.
            doc.editor.add_note(page, Shape::Ink(vec![line]), &style);
            commands::notes_changed(page);
        }
    }
    changed();
}
