//! Commands of menus, bar and inspector.
use crate::{Kind, PdfPages, Style, Tool};
use alloc::{format, string::String, vec::Vec};
use libpages::{Arrange, Paged, Question, Reaction, Rect};
use libpdf::Picture;
use libpdfedit::{words, Shape};

/// What happens after a yes.
pub(crate) enum Later {
    Nothing,
    Arrange(Arrange),
    Remove(Vec<usize>),
    Fill { page: usize, object: usize },
    Tool(Tool),
    Place { page: usize, object: usize, to: Rect },
    Style { page: usize, object: usize, style: Style },
    Mark(Kind),
    Delete,
    Edit,
    /// The line of a page takes letters from another font.
    Line(crate::input::Open),
}

fn can_style(kind: Kind) -> bool {
    !matches!(kind, Kind::Picture | Kind::Other | Kind::Field | Kind::Link)
}
fn of_kind(kind: Kind) -> usize {
    match kind {
        Kind::Text => 0,
        Kind::Highlight => 1,
        Kind::Underline => 2,
        Kind::Strike => 3,
        Kind::Ink => 4,
        Kind::Note => 6,
        _ => 5,
    }
}

impl PdfPages {
    /// Asks once before a signature is lost, and does `then` after a yes.
    /// Nothing: go on. A file that cannot be changed does nothing at all.
    pub(crate) fn ask_first(&mut self, then: Option<Later>) -> Option<Reaction> {
        if !self.editor.can_change() {
            return Some(Reaction { used: true, ..Default::default() });
        }
        if self.agreed || !self.signed {
            return None;
        }
        self.later = Some(then.unwrap_or(Later::Nothing));
        let t = self.t;
        Some(Reaction {
            ask: Some(Question {
                title: t("Signature…").trim_end_matches(['…', ' ']).into(),
                question: t("Change a signed file?").into(),
                detail: t("The signature does not cover your changes and may become invalid.").into(),
                action: t("Change").into(),
                lost: false,
            }),
            ..Reaction::redraw()
        })
    }

    /// A change would end a signature, and the user was not asked yet.
    pub fn has_to_ask(&self) -> bool {
        self.signed && !self.agreed && self.editor.can_change()
    }
    /// Asks before a command that the program does itself.
    pub fn ask(&mut self) -> Reaction {
        self.ask_first(None).unwrap_or_default()
    }

    pub(crate) fn on_answer(&mut self, yes: bool) -> Reaction {
        let later = match self.later.take() {
            Some(later) if yes => later,
            // What was written is not lost, the user can change it.
            Some(Later::Line(open)) => return self.open_line(open),
            _ => return Reaction::redraw(),
        };
        // Only the question about the signature comes before the first change.
        if !matches!(later, Later::Remove(_) | Later::Line(_)) {
            self.agreed = true;
        }
        match later {
            Later::Nothing => Reaction::redraw(),
            Later::Arrange(change) => self.change_pages(change),
            Later::Remove(pages) => {
                self.editor.remove_pages(&pages);
                self.pages_changed()
            }
            Later::Fill { page, object } => self.fill(page, object),
            Later::Tool(tool) => self.set_tool(tool),
            Later::Place { page, object, to } => self.place(page, object, to),
            Later::Style { page, object, style } => {
                self.editor.change_style(object, style);
                self.touch(page);
                Reaction::subject()
            }
            Later::Mark(kind) => self.mark(kind),
            Later::Delete => self.delete(),
            Later::Edit => self.edit(),
            Later::Line(open) => self.write_line(open, true),
        }
    }

    pub(crate) fn change_pages(&mut self, change: Arrange) -> Reaction {
        if let Some(ask) = self.ask_first(Some(Later::Arrange(change.clone()))) {
            return ask;
        }
        let count = self.pages();
        match change {
            Arrange::Move { pages, to } => {
                let pages: Vec<usize> = pages.into_iter().filter(|p| *p < count).collect();
                if pages.is_empty() {
                    return Reaction::default();
                }
                let to = to.min(count);
                self.editor.move_pages(&pages, to);
                let now = to - pages.iter().filter(|p| **p < to).count();
                self.pages_changed().and(Reaction { reveal: Some((now, self.top(now))), ..Default::default() })
            }
            Arrange::Rotate { pages, quarter } => {
                self.editor.turn_pages(&pages, quarter * 90);
                self.pages_changed()
            }
            Arrange::Insert(at) => {
                let at = at.min(count);
                let (w, h) = self.editor.page_size(at.saturating_sub(1));
                self.editor.insert_page(at, w, h);
                self.pages_changed().and(Reaction { reveal: Some((at, self.top(at))), ..Default::default() })
            }
            Arrange::Delete(pages) => {
                let pages: Vec<usize> = pages.into_iter().filter(|p| *p < count).collect();
                if pages.is_empty() || pages.len() >= count {
                    return Reaction::default();
                }
                let t = self.t;
                let (question, detail) = if let [one] = pages[..] {
                    (t("Delete page {}?").replace("{}", &format!("{}", one + 1)), "The page disappears. Its content stays in the file until you save the other pages as a new file.")
                } else {
                    (t("Delete {} pages?").replace("{}", &format!("{}", pages.len())), "The pages disappear. Their content stays in the file until you save the other pages as a new file.")
                };
                self.later = Some(Later::Remove(pages));
                Reaction {
                    ask: Some(Question {
                        title: t("Delete pages…").trim_end_matches(['…', ' ']).into(),
                        question, detail: t(detail).into(), action: t("Delete").into(), lost: true,
                    }),
                    ..Reaction::redraw()
                }
            }
        }
    }
    fn top(&self, page: usize) -> Rect {
        let (w, h) = self.size(page);
        [0., 0., w, h.min(40.)]
    }
    /// After pages came, went, moved or turned, and after undo.
    fn pages_changed(&mut self) -> Reaction {
        self.touch_all();
        self.drag = crate::pointer::Drag::None;
        self.chosen = None;
        if self.note.is_some_and(|n| n.0 >= self.pages() || !self.document().annotations(n.0).contains(&n.1)) {
            self.note = None;
        }
        self.search_again();
        Reaction::pages()
    }

    /// Adds the pages of another file. Gives their number, or nothing if it
    /// cannot be read.
    pub fn insert_file(&mut self, at: usize, data: Vec<u8>) -> Option<(usize, Reaction)> {
        let count = self.editor.insert_file(at, data)?;
        Some((count, self.pages_changed().and(Reaction { reveal: Some((at, self.top(at))), ..Default::default() })))
    }
    /// These pages as a file of their own.
    pub fn extract(&self, pages: &[usize]) -> Option<Vec<u8>> {
        self.editor.extract(pages)
    }
    /// The whole file as it is now.
    pub fn save(&self) -> Result<Vec<u8>, libpdfedit::Problem> {
        self.editor.save()
    }
    pub fn is_changed(&self) -> bool {
        self.editor.is_changed()
    }
    /// Call it after the bytes of [`PdfPages::save`] are safe on the disk.
    pub fn mark_saved(&mut self) {
        self.editor.mark_saved();
    }
    pub fn undo(&mut self) -> Reaction {
        if self.editor.undo() { self.pages_changed() } else { Reaction::default() }
    }
    pub fn redo(&mut self) -> Reaction {
        if self.editor.redo() { self.pages_changed() } else { Reaction::default() }
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }
    /// Chosen text is marked at once, and no tool stays in the hand.
    pub fn set_tool(&mut self, tool: Tool) -> Reaction {
        if tool != Tool::Select {
            if let Some(ask) = self.ask_first(Some(Later::Tool(tool))) {
                return ask;
            }
        }
        self.drag = crate::pointer::Drag::None;
        self.note = None;
        if let (Tool::Mark(kind), true) = (tool, self.chosen.is_some()) {
            self.tool = Tool::Select;
            return self.mark(kind);
        }
        if !matches!(tool, Tool::Mark(_)) {
            self.chosen = None;
        }
        self.tool = tool;
        Reaction::subject()
    }

    /// The chosen note, for the inspector.
    pub fn note(&self) -> Option<libpdfedit::Note> {
        self.editor.note(self.note?.1)
    }
    pub(crate) fn style_index(&self) -> usize {
        self.index_of(self.tool)
    }
    /// The look that a tool gives to what it makes.
    pub fn style_of(&self, tool: Tool) -> &Style {
        &self.styles[self.index_of(tool)]
    }
    fn index_of(&self, tool: Tool) -> usize {
        match tool {
            Tool::Text => 0,
            Tool::Mark(kind) => of_kind(kind),
            Tool::Pen => 4,
            Tool::Shape(_) => 5,
            Tool::Note => 6,
            Tool::Select => self.note().map_or(0, |n| of_kind(n.kind)),
        }
    }
    /// The look of what is chosen, or of what the tool will make.
    pub fn style(&self) -> Style {
        self.note().filter(|n| can_style(n.kind)).map_or_else(|| self.styles[self.style_index()].clone(), |n| n.style)
    }
    /// Changes the look of what is chosen, and of what comes next.
    pub fn restyle(&mut self, change: impl Fn(&mut Style)) -> Reaction {
        let note = self.note().filter(|n| can_style(n.kind) && !n.locked);
        let index = self.style_index();
        change(&mut self.styles[index]);
        if let (Some(note), Some((page, object))) = (note, self.note) {
            let mut style = note.style;
            change(&mut style);
            if let Some(ask) = self.ask_first(Some(Later::Style { page, object, style: style.clone() })) {
                return ask;
            }
            self.editor.change_style(object, style);
            self.touch(page);
        }
        Reaction::subject()
    }

    /// Moves a note or gives it another size.
    pub(crate) fn place(&mut self, page: usize, object: usize, to: Rect) -> Reaction {
        if let Some(ask) = self.ask_first(Some(Later::Place { page, object, to })) {
            return ask;
        }
        self.editor.place_note(object, to);
        self.touch(page);
        Reaction::subject()
    }

    /// Marks the chosen text.
    pub fn mark(&mut self, kind: Kind) -> Reaction {
        let Some((page, range)) = self.chosen.take() else { return Reaction::redraw() };
        if let Some(ask) = self.ask_first(Some(Later::Mark(kind))) {
            self.chosen = Some((page, range));
            return ask;
        }
        let drawing = self.drawing(page);
        let lines = words::quads(&drawing.letters, range.clone());
        let text = words::text(&drawing.letters, range);
        let style = self.styles[of_kind(kind)].clone();
        let made = self.editor.add_note(page, Shape::Mark { kind, lines, text: &text }, &style);
        self.note = made.filter(|_| self.tool == Tool::Select).map(|n| (page, n));
        self.touch(page);
        Reaction::subject()
    }
    /// Takes away the chosen note.
    pub fn delete(&mut self) -> Reaction {
        let Some((page, object)) = self.note.filter(|n| self.editor.note(n.1).is_some_and(|n| !n.locked)) else { return Reaction::default() };
        if let Some(ask) = self.ask_first(Some(Later::Delete)) {
            return ask;
        }
        self.note = None;
        self.editor.remove_note(page, object);
        self.touch(page);
        Reaction::subject()
    }

    /// Says whether there is something to copy.
    pub fn has_text(&self) -> bool {
        self.chosen.is_some()
    }
    /// The chosen text, for the clipboard.
    pub fn copy(&self) -> Option<String> {
        let (page, range) = self.chosen.clone()?;
        Some(words::text(&self.drawing(page).letters, range))
    }
    pub fn select_all(&mut self, page: usize) -> Reaction {
        let count = self.drawing(page).letters.len();
        self.note = None;
        self.chosen = (count > 0).then_some((page, 0..count));
        Reaction::subject()
    }

    /// A new note is chosen, so that it can be moved at once.
    pub(crate) fn placed(&mut self, page: usize, note: Option<usize>) -> Reaction {
        self.note = note.map(|n| (page, n));
        self.chosen = None;
        self.tool = Tool::Select;
        self.touch(page);
        Reaction::subject()
    }
    /// A box in the middle of what is seen of the page, not larger than a
    /// part of it. All as the page is shown.
    fn middle(&self, page: usize, seen: Rect, w: f64, h: f64, most: f64) -> Rect {
        let (pw, ph) = self.size(page);
        let part = (pw * most / w).min(ph * most / h).min(1.);
        let (w, h) = (w * part, h * part);
        let y = ((seen[1] + seen[3]) / 2. - h / 2.).min(ph - h).max(0.);
        [(pw - w) / 2., y, (pw + w) / 2., y + h]
    }
    /// `seen` is the part of the page in the window.
    pub fn add_picture(&mut self, page: usize, seen: Rect, picture: &Picture) -> Reaction {
        if let Some(ask) = self.ask_first(None) {
            return ask;
        }
        let area = self.middle(page, seen, picture.width as f64 * 0.75, picture.height as f64 * 0.75, 0.6);
        let area = self.box_to_file(page, area);
        let made = self.editor.add_note(page, Shape::Picture { area, picture }, &Style::default());
        self.placed(page, made)
    }
    /// A signature: lines with y downwards, in any size.
    pub fn add_signature(&mut self, page: usize, seen: Rect, lines: &[Vec<[f64; 2]>]) -> Reaction {
        let points = || lines.iter().flatten();
        if points().count() < 2 {
            return Reaction::default();
        }
        if let Some(ask) = self.ask_first(None) {
            return ask;
        }
        let edge = |i: usize| points().fold((f64::MAX, f64::MIN), |s, p| (s.0.min(p[i]), s.1.max(p[i])));
        let ((l, r), (t, b)) = (edge(0), edge(1));
        let (w, h) = ((r - l).max(1.), (b - t).max(1.));
        let part = (170. / w).min(70. / h);
        let area = self.middle(page, seen, w * part, h * part, 0.5);
        let lines = lines.iter().map(|line| line.iter().map(|p| {
            self.to_file(page, [area[0] + (p[0] - l) / w * (area[2] - area[0]), area[1] + (p[1] - t) / h * (area[3] - area[1])])
        }).collect()).collect();
        let style = Style { width: 1.4, ..self.styles[4].clone() };
        let made = self.editor.add_note(page, Shape::Ink(lines), &style);
        self.placed(page, made)
    }
}
