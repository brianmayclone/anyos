//! Pointer and keys: choose text, draw, move and resize.
use crate::{PdfPages, Tool};
use alloc::{vec, vec::Vec};
use libpages::layout::{around, from_page};
use libpages::pixels::{between, handles};
use libpages::{Command, Cursor, Key, Pointer, PointerKind, Reaction, Rect};
use libpdf::{Path, Segment};
use libpdfedit::{words, Kind, Shape};

#[derive(Clone, PartialEq)]
pub(crate) enum Drag {
    None,
    /// From a place between letters.
    Text { page: usize, from: usize },
    Note { page: usize, object: usize, start: [f64; 2], from: Rect, to: Rect, corner: Option<usize>, moved: bool },
    Shape { page: usize, kind: Kind, from: [f64; 2], to: [f64; 2] },
    Pen { page: usize, line: Vec<[f64; 2]> },
}

/// Points of the window beside a thing that still belong to it.
const NEAR: f64 = 3.;

pub(crate) fn can_resize(kind: Kind) -> bool {
    matches!(kind, Kind::Text | Kind::Square | Kind::Circle | Kind::Line | Kind::Arrow | Kind::Ink | Kind::Picture)
}
fn path(points: &[[f64; 2]]) -> Path {
    points.iter().enumerate().map(|(i, p)| if i == 0 { Segment::Move(*p) } else { Segment::Line(*p) }).collect()
}
fn has(r: Rect, p: [f64; 2], near: f64) -> bool {
    p[0] >= r[0] - near && p[0] <= r[2] + near && p[1] >= r[1] - near && p[1] <= r[3] + near
}

struct Hit {
    object: usize,
    area: Rect,
    corner: Option<usize>,
    fixed: bool,
}

impl PdfPages {
    /// What is drawn or moved at the moment, as in the file.
    pub(crate) fn on_the_way(&self, page: usize) -> Option<Vec<Command>> {
        let style = &self.styles[self.style_index()];
        let pen = vec![Command::StrokeColour(style.colour), Command::LineWidth(style.width), Command::LineCap(1), Command::LineJoin(1)];
        match &self.drag {
            Drag::Pen { page: p, line } if *p == page => Some([pen, vec![Command::Stroke(path(line))]].concat()),
            Drag::Shape { page: p, kind, from, to } if *p == page => Some([pen, vec![Command::Stroke(libpdfedit::shape(*kind, *from, *to, style))]].concat()),
            Drag::Note { page: p, object, from, to, moved: true, .. } if *p == page => {
                let mut out = vec![Command::Save, Command::Transform(between(*from, *to))];
                out.extend(self.document().show_annotation(*object).commands);
                out.push(Command::Restore);
                Some(out)
            }
            _ => None,
        }
    }

    /// A note at a place of the page as it is shown, and perhaps one of its corners.
    fn hit(&self, page: usize, p: [f64; 2]) -> Option<Hit> {
        let m = self.view(page);
        if let Some(note) = self.note.filter(|n| n.0 == page).and_then(|n| self.editor.note(n.1)) {
            let near = libpages::marks::HANDLE * self.reach;
            let corner = handles(from_page(m, note.area)).iter().position(|c| (c[0] - p[0]).abs() < near && (c[1] - p[1]).abs() < near);
            if corner.is_some() && can_resize(note.kind) && !note.locked {
                return Some(Hit { object: note.object, area: note.area, corner, fixed: false });
            }
        }
        let found = self.editor.notes(page).into_iter().rev().find(|n| !matches!(n.kind, Kind::Field | Kind::Link) && has(from_page(m, n.area), p, NEAR * self.reach))?;
        // Marks belong to their text and stay there.
        let fixed = found.locked || matches!(found.kind, Kind::Highlight | Kind::Underline | Kind::Strike);
        Some(Hit { object: found.object, area: found.area, corner: None, fixed })
    }
    /// The field of a form at a place.
    fn field_at(&self, page: usize, p: [f64; 2]) -> Option<usize> {
        let m = self.view(page);
        self.editor.notes(page).into_iter().rev().find(|n| n.kind == Kind::Field && has(from_page(m, n.area), p, 0.) && self.is_fillable(n.object)).map(|n| n.object)
    }

    pub(crate) fn on_pointer(&mut self, e: Pointer) -> Reaction {
        match e.kind {
            PointerKind::Move if self.drag == Drag::None => Reaction { cursor: Some(self.cursor(&e)), ..Default::default() },
            PointerKind::Move => self.pull(&e),
            PointerKind::Up => self.release(),
            _ if e.button == 1 => self.press(&e),
            // For the menu: what is under the pointer becomes chosen.
            _ => {
                if let Some(hit) = self.hit(e.page, e.at) {
                    self.chosen = None;
                    self.note = Some((e.page, hit.object));
                }
                Reaction::subject()
            }
        }
    }

    fn cursor(&self, e: &Pointer) -> Cursor {
        match self.tool {
            Tool::Text => return Cursor::Text,
            Tool::Mark(_) => return Cursor::Text,
            Tool::Pen | Tool::Shape(_) | Tool::Note => return Cursor::Cross,
            Tool::Select => {}
        }
        match self.hit(e.over, e.over_at) {
            Some(Hit { corner: Some(c), .. }) => if c % 2 == 0 { Cursor::ResizeDown } else { Cursor::ResizeUp },
            Some(Hit { fixed: false, .. }) => Cursor::Move,
            Some(_) => Cursor::Arrow,
            None if self.field_at(e.over, e.over_at).is_some() => Cursor::Hand,
            None if words::on_text(&self.drawing(e.over).letters, self.to_file(e.over, e.over_at)) => Cursor::Text,
            None => Cursor::Arrow,
        }
    }

    fn press(&mut self, e: &Pointer) -> Reaction {
        let (page, p) = (e.page, self.to_file(e.page, e.at));
        let many = e.kind != PointerKind::Down;
        match self.tool {
            Tool::Select => {
                let hit = self.hit(page, e.at);
                let field = if hit.is_none() { self.field_at(page, e.at) } else { None };
                self.chosen = None;
                self.note = hit.as_ref().map(|h| (page, h.object));
                if let Some(field) = field {
                    return self.fill(page, field);
                }
                if let Some(Hit { object, area, corner, fixed }) = hit {
                    if many && corner.is_none() {
                        return Reaction::subject().and(self.edit());
                    }
                    if !fixed && self.editor.can_change() {
                        self.drag = Drag::Note { page, object, start: p, from: area, to: area, corner, moved: false };
                    }
                    return Reaction::subject();
                }
                let drawing = self.drawing(page);
                let place = words::nearest(&drawing.letters, p);
                if many && words::on_text(&drawing.letters, p) {
                    let letter = drawing.letters.iter().position(|l| words::on_text(core::slice::from_ref(l), p)).unwrap_or(place);
                    let line = if e.kind == PointerKind::Triple { self.editor.line_at(&drawing, letter).map(|l| l.letters) } else { None };
                    self.chosen = Some((page, line.unwrap_or_else(|| words::word(&drawing.letters, letter))));
                } else {
                    self.drag = Drag::Text { page, from: place };
                }
                Reaction::subject()
            }
            Tool::Mark(_) => {
                self.chosen = None;
                self.drag = Drag::Text { page, from: words::nearest(&self.drawing(page).letters, p) };
                Reaction::redraw()
            }
            Tool::Text => self.begin_text(page, e.at),
            Tool::Note => self.begin_note(page, e.at),
            Tool::Pen => {
                self.drag = Drag::Pen { page, line: vec![p] };
                Reaction::redraw()
            }
            Tool::Shape(kind) => {
                self.drag = Drag::Shape { page, kind, from: p, to: p };
                Reaction::redraw()
            }
        }
    }

    fn pull(&mut self, e: &Pointer) -> Reaction {
        let page = match &self.drag {
            Drag::None => return Reaction::default(),
            Drag::Text { page, .. } | Drag::Note { page, .. } | Drag::Shape { page, .. } | Drag::Pen { page, .. } => *page,
        };
        let Some(c) = self.document().pages().get(page).map(|p| p.crop) else { return Reaction::default() };
        let (p, reach) = (self.to_file(page, e.at), self.reach);
        let inside = [p[0].clamp(c[0], c[2]), p[1].clamp(c[1], c[3])];
        if let Drag::Text { from, .. } = self.drag {
            let to = words::nearest(&self.drawing(page).letters, p);
            self.chosen = (to != from).then(|| (page, to.min(from)..to.max(from)));
            return Reaction::subject();
        }
        let mut drag = core::mem::replace(&mut self.drag, Drag::None);
        let mut lifted = false;
        match &mut drag {
            Drag::Note { object, start, from, to, corner, moved, .. } => {
                let by = [p[0] - start[0], p[1] - start[1]];
                // A click with an unsteady hand moves nothing.
                if !*moved && by[0].abs().max(by[1].abs()) < 2. * reach {
                    self.drag = drag;
                    return Reaction::default();
                }
                lifted = !core::mem::replace(moved, true);
                let picture = self.editor.note(*object).is_some_and(|n| n.kind == Kind::Picture);
                *to = match corner {
                    None => {
                        // A part always stays on the page, or nobody could reach it.
                        let room = 8.;
                        let by = [0, 1].map(|i| by[i].clamp((c[i] + room - from[i + 2]).min(0.), (c[i + 2] - room - from[i]).max(0.)));
                        [from[0] + by[0], from[1] + by[1], from[2] + by[0], from[3] + by[1]]
                    }
                    Some(corner) => self.resized(page, *from, *corner, inside, e.shift || picture),
                };
            }
            Drag::Shape { kind, from, to, .. } => {
                *to = inside;
                if e.shift {
                    let d = [to[0] - from[0], to[1] - from[1]];
                    if matches!(kind, Kind::Line | Kind::Arrow) {
                        // Level or upright.
                        let i = (d[0].abs() > d[1].abs()) as usize;
                        to[i] = from[i];
                    } else {
                        let side = d[0].abs().min(d[1].abs());
                        *to = [from[0] + if d[0] < 0. { -side } else { side }, from[1] + if d[1] < 0. { -side } else { side }];
                    }
                }
            }
            Drag::Pen { line, .. } => {
                let last = line[line.len() - 1];
                if (inside[0] - last[0]).abs() + (inside[1] - last[1]).abs() > 1.5 * reach && line.len() < 20_000 {
                    line.push(inside);
                }
            }
            _ => {}
        }
        self.drag = drag;
        if lifted {
            // From now on the note is not in the picture of the page.
            self.touch(page);
        }
        Reaction::redraw()
    }

    /// The corner goes to a place and the one across from it stays.
    fn resized(&self, page: usize, from: Rect, corner: usize, to: [f64; 2], even: bool) -> Rect {
        // Corners are counted as they are seen.
        let seen = handles(from_page(self.view(page), from));
        let fixed = self.to_file(page, seen[(corner + 2) % 4]);
        let start = self.to_file(page, seen[corner]);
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

    fn release(&mut self) -> Reaction {
        let style = self.styles[self.style_index()].clone();
        match core::mem::replace(&mut self.drag, Drag::None) {
            Drag::None => Reaction::default(),
            Drag::Text { .. } => match self.tool {
                Tool::Mark(kind) => self.mark(kind),
                _ => Reaction::subject(),
            },
            Drag::Note { page, object, from, to, moved, .. } => {
                if moved {
                    self.touch(page);
                }
                if from == to {
                    return Reaction::redraw();
                }
                if let Some(ask) = self.ask_first(None) {
                    return ask;
                }
                self.editor.place_note(object, to);
                Reaction::subject()
            }
            Drag::Shape { page, kind, from, to } => {
                if (to[0] - from[0]).abs().max((to[1] - from[1]).abs()) < 4. * self.reach {
                    return Reaction::redraw();
                }
                let shape = match kind {
                    Kind::Line | Kind::Arrow => Shape::Line { from, to, arrow: kind == Kind::Arrow },
                    _ => {
                        let r = around(from, to);
                        Shape::Box { kind, area: [r[0], r[1], r[2].max(r[0] + 4.), r[3].max(r[1] + 4.)] }
                    }
                };
                let made = self.editor.add_note(page, shape, &style);
                self.placed(page, made)
            }
            Drag::Pen { page, mut line } => {
                if line.len() == 1 {
                    // A dot.
                    line.push([line[0][0] + 0.1, line[0][1]]);
                }
                // The pen stays in the hand for the next line.
                self.editor.add_note(page, Shape::Ink(vec![line]), &style);
                self.touch(page);
                Reaction::subject()
            }
        }
    }

    pub(crate) fn on_key(&mut self, key: Key) -> Reaction {
        use libpages::keys::*;
        if key.ctrl || key.alt {
            return Reaction::default();
        }
        let (x, y) = match key.code {
            ESCAPE => {
                let busy = self.drag != Drag::None || self.tool != Tool::Select || self.note.is_some() || self.chosen.is_some();
                self.put_down();
                return if busy { Reaction::subject() } else { Reaction::default() };
            }
            DELETE | BACKSPACE => return self.delete(),
            ENTER => return self.edit(),
            UP => (0., -1.),
            DOWN => (0., 1.),
            LEFT => (-1., 0.),
            RIGHT => (1., 0.),
            _ => return Reaction::default(),
        };
        let Some((page, object)) = self.note else { return Reaction::default() };
        let Some(note) = self.editor.note(object).filter(|n| !n.locked && !matches!(n.kind, Kind::Highlight | Kind::Underline | Kind::Strike)) else { return Reaction::redraw() };
        if let Some(ask) = self.ask_first(None) {
            return ask;
        }
        let step = if key.shift { 10. } else { 1. };
        let m = self.view(page);
        let b = from_page(m, note.area);
        let b = [b[0] + x * step, b[1] + y * step, b[2] + x * step, b[3] + y * step];
        let to = self.box_to_file(page, b);
        self.editor.place_note(object, to);
        self.touch(page);
        Reaction { reveal: Some((page, b)), ..Reaction::subject() }
    }
    /// Puts the tool down and chooses nothing.
    pub fn put_down(&mut self) {
        if let Drag::Note { page, moved: true, .. } = self.drag {
            self.touch(page);
        }
        self.drag = Drag::None;
        self.tool = Tool::Select;
        self.note = None;
        self.chosen = None;
    }
}
