//! A PDF file that fulfils the contract of `libpages`.
//!
//! [`PdfPages`] knows the tool in the hand, what is chosen and what is being
//! written. It has no window: every function says in a [`Reaction`] what the
//! window has to do. Lengths of the contract count on the page as it is shown,
//! those of `libpdfedit` as they are in the file; [`PdfPages::view`] leads
//! from the file to what is shown.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod change;
mod find;
mod input;
mod pointer;

pub use libpdfedit::{Kind, Style};

use alloc::{collections::BTreeMap, rc::Rc, string::String, vec, vec::Vec};
use core::{cell::RefCell, ops::Range};
use libpages::layout::{around, from_page, LARGEST};
use libpages::*;
use libpdf::draw::{at, inverse, join};
use libpdf::{Document, Drawing, Lack};
use libpdfedit::{words, Editor, FieldKind};

/// Pages whose commands are kept.
const DRAWINGS: usize = 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Text,
    Mark(Kind),
    Pen,
    Shape(Kind),
    Note,
}

pub struct PdfPages {
    editor: Editor,
    /// The language of the user. Gets the English text.
    t: fn(&'static str) -> &'static str,
    tool: Tool,
    /// For text, highlight, underline, strike, pen, shapes and notes.
    styles: [Style; 7],
    /// Letters of a page.
    chosen: Option<(usize, Range<usize>)>,
    /// A note and its page.
    note: Option<(usize, usize)>,
    drag: pointer::Drag,
    open: Option<input::Open>,
    /// What a question is about.
    later: Option<change::Later>,
    /// The user knows that a change ends the signature.
    agreed: bool,
    signed: bool,
    notice: Option<String>,
    find: find::Find,
    drawings: RefCell<BTreeMap<usize, Rc<Drawing>>>,
    /// By the object of the page, and for all of them.
    versions: BTreeMap<usize, u64>,
    version: u64,
    /// Points of the page for one of the window, as of the last event.
    reach: f64,
}

impl PdfPages {
    /// The document needs its substitutes and the decoder for JPEG before.
    pub fn new(document: Document, t: fn(&'static str) -> &'static str) -> Self {
        let signed = document.is_signed();
        let mut editor = Editor::new(document);
        editor.show_values();
        let ink = |colour| Style { colour, ..Style::default() };
        PdfPages {
            editor, t, tool: Tool::Select,
            styles: [
                ink([0.; 3]),
                ink([1., 0.87, 0.2]),
                ink([0.85, 0.15, 0.15]),
                ink([0.85, 0.15, 0.15]),
                ink([0.1, 0.3, 0.8]),
                ink([0.85, 0.15, 0.15]),
                ink([1., 0.85, 0.3]),
            ],
            chosen: None, note: None, drag: pointer::Drag::None, open: None, later: None, agreed: false, signed, notice: None,
            find: Default::default(), drawings: Default::default(), versions: BTreeMap::new(), version: 0, reach: 0.75,
        }
    }
    pub fn editor(&self) -> &Editor {
        &self.editor
    }
    pub fn document(&self) -> &Document {
        self.editor.document()
    }

    /// From the page in the file to the page as it is shown.
    pub fn view(&self, page: usize) -> [f64; 6] {
        let (w, h) = self.size(page);
        self.document().pages().get(page).map_or([1., 0., 0., 1., 0., 0.], |p| libpdfraster::view(p, p.rotation, w, h))
    }
    fn to_file(&self, page: usize, p: [f64; 2]) -> [f64; 2] {
        inverse(self.view(page)).map_or(p, |m| at(m, p))
    }
    fn box_to_file(&self, page: usize, b: Rect) -> Rect {
        around(self.to_file(page, [b[0], b[1]]), self.to_file(page, [b[2], b[3]]))
    }

    fn drawing(&self, page: usize) -> Rc<Drawing> {
        let Some(object) = self.document().pages().get(page).map(|p| p.object) else { return Rc::default() };
        let mut all = self.drawings.borrow_mut();
        if let Some(d) = all.get(&object) {
            return d.clone();
        }
        while all.len() >= DRAWINGS {
            let far = |o: &usize| self.document().pages().iter().position(|p| p.object == *o).map_or(usize::MAX, |i| i.abs_diff(page));
            let Some(o) = all.keys().copied().max_by_key(far) else { break };
            all.remove(&o);
        }
        let drawing = Rc::new(self.document().show(page));
        all.insert(object, drawing.clone());
        drawing
    }

    /// The picture of a page is out of date.
    fn touch(&mut self, page: usize) {
        if let Some(object) = self.document().pages().get(page).map(|p| p.object) {
            *self.versions.entry(object).or_default() += 1;
        }
    }
    /// All pictures are out of date.
    fn touch_all(&mut self) {
        self.version += 1;
        self.drawings.borrow_mut().clear();
    }

    /// The note that is not in the picture of its page at the moment, because
    /// it is on its way or lies in a field.
    fn lifted(&self) -> Option<usize> {
        match &self.drag {
            pointer::Drag::Note { object, moved: true, .. } => Some(*object),
            _ => self.open.as_ref().and_then(|o| o.covered()),
        }
    }
    fn is_fillable(&self, object: usize) -> bool {
        self.editor.field(object).is_some_and(|f| !f.read_only && f.kind != FieldKind::Other)
    }
    fn quads(&self, page: usize, range: Range<usize>) -> Vec<[Point; 4]> {
        let m = self.view(page);
        words::quads(&self.drawing(page).letters, range).into_iter().map(|q| q.map(|p| at(m, p))).collect()
    }
}

impl Paged for PdfPages {
    fn pages(&self) -> usize {
        self.document().pages().len()
    }
    fn page_id(&self, page: usize) -> u64 {
        // Pages without an object of their own cannot be moved.
        self.document().pages().get(page).map_or(0, |p| if p.object == 0 { u64::MAX - page as u64 } else { p.object as u64 })
    }
    fn size(&self, page: usize) -> (f64, f64) {
        let Some(p) = self.document().pages().get(page) else { return (595., 842.) };
        let (w, h) = ((p.crop[2] - p.crop[0]).clamp(1., LARGEST), (p.crop[3] - p.crop[1]).clamp(1., LARGEST));
        if p.rotation % 180 == 90 { (h, w) } else { (w, h) }
    }
    fn version(&self, page: usize) -> u64 {
        let own = self.document().pages().get(page).and_then(|p| self.versions.get(&p.object)).copied().unwrap_or(0);
        self.version << 32 | own & 0xffff_ffff
    }
    fn paint(&self, page: usize, view: [f64; 6], area: Area, on: &mut Surface) {
        let m = join(self.view(page), view);
        libpdfraster::paint_part(&self.drawing(page).commands, m, on, area);
        let lifted = self.lifted();
        for object in self.document().annotations(page).into_iter().filter(|o| Some(*o) != lifted) {
            libpdfraster::paint_part(&self.document().show_annotation(object).commands, m, on, area);
        }
    }

    fn marks(&self, page: usize) -> Vec<Mark> {
        let mut out = Vec::new();
        let m = self.view(page);
        for note in self.editor.notes(page).iter().filter(|n| n.kind == Kind::Field && self.is_fillable(n.object)) {
            out.push(Mark::Fillable(from_page(m, note.area)));
        }
        for (range, now) in self.find.on(page) {
            out.push(Mark::Areas { quads: self.quads(page, range), colour: if now { MarkColour::FoundNow } else { MarkColour::Found } });
        }
        if let Some((_, range)) = self.chosen.as_ref().filter(|c| c.0 == page) {
            out.push(Mark::Areas { quads: self.quads(page, range.clone()), colour: MarkColour::Accent });
        }
        // In the file y grows upwards, so the commands take their view along.
        let mut show = |commands: Vec<Command>| {
            let mut all = vec![Command::Save, Command::Transform(m)];
            all.extend(commands);
            all.push(Command::Restore);
            out.push(Mark::Drawing(all));
        };
        if let Some(commands) = self.on_the_way(page) {
            show(commands);
        }
        if let Some(note) = self.note.filter(|n| n.0 == page && self.open.is_none()).and_then(|n| self.editor.note(n.1)) {
            let area = match &self.drag {
                pointer::Drag::Note { to, .. } => *to,
                _ => note.area,
            };
            out.push(Mark::Frame { area: from_page(m, area), handles: pointer::can_resize(note.kind) && !note.locked });
        }
        out
    }

    fn hint(&self, page: usize) -> Option<&'static str> {
        let object = self.document().pages().get(page)?.object;
        let all = self.drawings.borrow();
        let lacks = &all.get(&object)?.lacks;
        let text = if lacks.contains(&Lack::Picture) {
            "A picture on this page has a format that cannot be shown."
        } else if lacks.iter().any(|l| matches!(l, Lack::Gradient | Lack::Mask)) {
            "Some effects on this page are shown in a simpler way."
        } else if lacks.contains(&Lack::Limit) {
            "This page is too large to be shown completely."
        } else if lacks.contains(&Lack::Characters) {
            "Some characters on this page cannot be shown."
        } else if lacks.iter().any(|l| matches!(l, Lack::Font(_))) {
            "A font is missing in this file and is replaced."
        } else {
            return None;
        };
        Some((self.t)(text))
    }

    fn pointer(&mut self, event: Pointer) -> Reaction {
        self.reach = event.reach;
        self.on_pointer(event)
    }
    fn key(&mut self, event: Key) -> Reaction {
        self.on_key(event)
    }
    fn edited(&mut self, text: &str) -> Reaction {
        if let Some(open) = &mut self.open {
            open.text = text.into();
        }
        Reaction::default()
    }
    fn finish(&mut self) -> Finish {
        self.end_input()
    }
    fn notice(&mut self) -> Option<String> {
        self.notice.take()
    }
    fn answer(&mut self, yes: bool) -> Reaction {
        self.on_answer(yes)
    }

    fn find(&mut self, what: &Search) {
        self.find = find::Find::new(what);
    }
    fn find_step(&mut self) -> Progress {
        self.search_on()
    }
    fn find_next(&mut self, back: bool) -> Reaction {
        self.next_place(back)
    }

    fn subject(&self) -> Subject {
        match self.note.and_then(|n| self.editor.note(n.1)).map(|n| n.kind) {
            Some(Kind::Picture) => Subject::Picture,
            Some(Kind::Note) => Subject::Note,
            Some(Kind::Field) => Subject::Field,
            Some(_) => Subject::Shape,
            None if self.chosen.is_some() => Subject::Text,
            None => Subject::Nothing,
        }
    }
    fn can_arrange(&self) -> bool {
        self.editor.can_change()
    }
    fn arrange(&mut self, change: Arrange) -> Reaction {
        self.change_pages(change)
    }
}
