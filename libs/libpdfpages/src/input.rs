//! What is written in a field above the page.
use crate::change::Later;
use crate::{Kind, PdfPages, Tool};
use alloc::{format, string::String, vec::Vec};
use libpages::layout::from_page;
use libpages::{Edit, EditKind, Finish, Paged, Question, Reaction, Rect};
use libpdfedit::{FieldKind, Line, Shape};

pub(crate) struct Open {
    page: usize,
    what: What,
    /// As the page is shown.
    area: Rect,
    pub text: String,
}
enum What {
    /// A line of the page itself.
    Line(Line),
    /// A field of a form. A list has values with their labels.
    Field(usize, Vec<(String, String)>),
    /// Text on the page, a new one without an object.
    Text(Option<usize>),
    /// The text behind the sign of a note. A new one has a place for its sign.
    Note(Option<usize>, [f64; 2]),
}

impl Open {
    /// What lies below the field and is not drawn meanwhile.
    pub fn covered(&self) -> Option<usize> {
        match self.what {
            What::Field(object, _) | What::Text(Some(object)) => Some(object),
            _ => None,
        }
    }
}

/// The field for the text of a note, in points of the window.
const NOTE: (f64, f64) = (240., 110.);

impl PdfPages {
    fn begin(&mut self, open: Open, size: f64, kind: EditKind) -> Reaction {
        let edit = Edit { page: open.page, area: open.area, text: open.text.clone(), size, kind };
        self.touch(open.page);
        self.open = Some(open);
        Reaction { edit: Some(edit), ..Reaction::subject() }
    }

    pub(crate) fn begin_text(&mut self, page: usize, p: [f64; 2]) -> Reaction {
        let ((w, h), size) = (self.size(page), self.styles[0].size);
        let height = size * 1.25 + 6.;
        let x = p[0].min(w - 60.).max(0.);
        let y = (p[1] - height / 2.).min(h - height).max(0.);
        let area = [x, y, (x + 240.).min(w - 6.).max(x + 20.), y + height];
        self.begin(Open { page, what: What::Text(None), area, text: String::new() }, size, EditKind::Lines)
    }
    /// The place for the text of a note beside its sign.
    fn beside(&self, sign: Rect) -> Rect {
        let x = sign[2] + 6. * self.reach;
        [x, sign[1], x + NOTE.0 * self.reach, sign[1] + NOTE.1 * self.reach]
    }
    pub(crate) fn begin_note(&mut self, page: usize, p: [f64; 2]) -> Reaction {
        let area = self.beside([p[0], p[1], p[0] + 20., p[1] + 20.]);
        self.begin(Open { page, what: What::Note(None, p), area, text: String::new() }, 0., EditKind::Lines)
    }

    pub(crate) fn write(&mut self, text: &str) -> Reaction {
        let size = self.note().map_or(self.styles[0].size, |n| n.style.size);
        let Some(open) = &mut self.open else { return Reaction::default() };
        open.text = text.into();
        if !matches!(open.what, What::Text(_)) {
            return Reaction::default();
        }
        let mut area = open.area;
        area[3] = area[3].max(area[1] + self.editor.text_height(text, area[2] - area[0], size));
        Reaction { edit_area: Some(area), ..Default::default() }
    }

    /// The line of the page with the chosen text, if it can be changed.
    fn chosen_line(&self) -> Option<(usize, Line)> {
        let (page, range) = self.chosen.as_ref()?;
        let line = self.editor.line_at(&self.drawing(*page), range.start)?;
        (range.end <= line.letters.end).then_some((*page, line))
    }
    pub fn can_edit(&self) -> bool {
        self.editor.can_change() && self.note().map_or_else(|| self.chosen_line().is_some(), |n| matches!(n.kind, Kind::Text | Kind::Note) && !n.locked)
    }
    /// Writes in what is chosen: a note, a text or a line of the page.
    pub fn edit(&mut self) -> Reaction {
        if !self.can_edit() {
            return Reaction::default();
        }
        if let Some(ask) = self.ask_first(Some(Later::Edit)) {
            return ask;
        }
        if let (Some((page, object)), Some(note)) = (self.note, self.note()) {
            let shown = from_page(self.view(page), note.area);
            return if note.kind == Kind::Text {
                self.begin(Open { page, what: What::Text(Some(object)), area: shown, text: note.text }, note.style.size, EditKind::Lines)
            } else {
                let area = self.beside(shown);
                self.begin(Open { page, what: What::Note(Some(object), [0.; 2]), area, text: note.text }, 0., EditKind::Lines)
            };
        }
        let Some((page, line)) = self.chosen_line() else { return Reaction::default() };
        self.chosen = None;
        let b = from_page(self.view(page), line.area);
        let right = (b[2] + (b[2] - b[0]) * 0.4 + 40.).min(self.size(page).0).max(b[2]);
        let text = line.text.clone();
        self.open_line(Open { page, what: What::Line(line), area: [b[0], b[1], right, b[3]], text })
    }
    pub(crate) fn open_line(&mut self, open: Open) -> Reaction {
        let What::Line(line) = &open.what else { return Reaction::default() };
        let size = line.size;
        self.begin(open, size, EditKind::Line)
    }

    /// Fills in the field of a form that was clicked.
    pub(crate) fn fill(&mut self, page: usize, object: usize) -> Reaction {
        if let Some(ask) = self.ask_first(Some(Later::Fill { page, object })) {
            return ask;
        }
        let (Some(field), Some(note)) = (self.editor.field(object), self.editor.note(object)) else { return Reaction::default() };
        let area = from_page(self.view(page), note.area);
        match field.kind {
            _ if field.read_only => Reaction::default(),
            FieldKind::Text { lines } => {
                let kind = if lines { EditKind::Lines } else { EditKind::Line };
                self.begin(Open { page, what: What::Field(object, Vec::new()), area, text: field.value }, 0., kind)
            }
            FieldKind::Choice(options) => {
                let labels: Vec<String> = options.iter().map(|o| o.1.clone()).collect();
                let text = options.iter().find(|o| o.0 == field.value).map_or(field.value, |o| o.1.clone());
                self.begin(Open { page, what: What::Field(object, options), area, text }, 0., EditKind::Choice(labels))
            }
            FieldKind::Check | FieldKind::Radio => {
                if self.editor.tick(object) {
                    self.touch_notes();
                }
                Reaction::subject()
            }
            FieldKind::Other => Reaction::default(),
        }
    }
    /// The same field can be on other pages too.
    fn touch_notes(&mut self) {
        self.version += 1;
    }

    /// Takes over what was written.
    pub(crate) fn end_input(&mut self) -> Finish {
        if let crate::pointer::Drag::Note { page, moved: true, .. } = self.drag {
            self.touch(page);
        }
        self.drag = crate::pointer::Drag::None;
        let Some(open) = self.open.take() else { return Finish::Done };
        let page = open.page;
        self.touch(page);
        let text: String = open.text.trim_end().into();
        match &open.what {
            What::Line(line) => {
                if text == line.text.trim_end() {
                    return Finish::Done;
                }
                if let Some(question) = self.write_line(open, false).ask {
                    return Finish::Ask(question);
                }
            }
            What::Field(object, options) => {
                let value = options.iter().find(|o| o.1 == open.text).map_or(&open.text, |o| &o.0);
                if self.editor.field(*object).is_some_and(|f| f.value != *value) {
                    self.warn_letters(value);
                    self.editor.fill(*object, value);
                    self.touch_notes();
                }
            }
            What::Text(None) | What::Note(None, _) if text.trim().is_empty() => self.tool = Tool::Select,
            What::Text(None) => {
                self.warn_letters(&text);
                let (style, b) = (self.styles[0].clone(), open.area);
                // As wide as the text, or as wide as the field for more lines.
                let width = self.editor.text_width(&text, style.size).min(b[2] - b[0]);
                let height = self.editor.text_height(&text, width, style.size);
                let area = self.box_to_file(page, [b[0], b[1], b[0] + width, b[1] + height]);
                let made = self.editor.add_note(page, Shape::Text { area, text: &text }, &style);
                self.placed(page, made);
            }
            What::Note(None, sign) => {
                let at = self.to_file(page, *sign);
                let made = self.editor.add_note(page, Shape::Note { at, text: &text }, &self.styles[6].clone());
                self.placed(page, made);
            }
            What::Text(Some(object)) if text.is_empty() => {
                self.editor.remove_note(page, *object);
                self.note = None;
            }
            What::Text(Some(object)) | What::Note(Some(object), _) => {
                if self.editor.note(*object).is_some_and(|n| n.text != text) {
                    if matches!(open.what, What::Text(_)) {
                        self.warn_letters(&text);
                    }
                    self.editor.change_text(*object, &text);
                }
            }
        }
        Finish::Done
    }
    fn warn_letters(&mut self, text: &str) {
        if let Some(letter) = self.editor.unknown_letter(text) {
            self.notice = Some((self.t)("The fonts of the system have no “{}”. A question mark takes its place.").replace("{}", &format!("{letter}")));
        }
    }

    /// `other` takes the font of the system for letters that are missing.
    pub(crate) fn write_line(&mut self, open: Open, other: bool) -> Reaction {
        let What::Line(line) = &open.what else { return Reaction::default() };
        let (page, text) = (open.page, open.text.trim_end());
        let drawing = self.drawing(page);
        // The page may have changed since the question.
        if self.editor.line_at(&drawing, line.letters.start).is_none_or(|l| l.letters != line.letters || l.text != line.text) {
            return Reaction::redraw();
        }
        if let Some(letter) = self.editor.lacking(page, &drawing, line, text).filter(|_| !other) {
            let t = self.t;
            self.later = Some(Later::Line(open));
            return Reaction {
                ask: Some(Question {
                    title: t("Edit text").into(),
                    question: t("Use another font?").into(),
                    detail: t("The font of this text has no “{}”. Another font can take its place.").replace("{}", &format!("{letter}")),
                    action: t("Use another font").into(),
                    lost: false,
                }),
                ..Reaction::redraw()
            };
        }
        if self.editor.rewrite(page, &drawing, line, text, other) {
            let object = self.document().pages().get(page).map_or(0, |p| p.object);
            self.drawings.borrow_mut().remove(&object);
            self.touch(page);
            self.search_again();
        } else {
            self.notice = Some((self.t)("This line could not be changed.").into());
        }
        Reaction::subject()
    }
}
