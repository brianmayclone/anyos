//! What a document has to do so that a window can show its pages.
//!
//! Lengths are points (1/72 inch), y grows downwards from the top left corner
//! of the page as it is shown, and pages count from 0.
use alloc::{string::String, vec::Vec};
pub use libpdf::{Command, Rect};
pub use libpdfraster::{Area, Surface};

pub type Point = [f64; 2];

pub trait Paged {
    fn pages(&self) -> usize;
    /// Stays with the page when pages are moved. Kept pictures belong to it.
    fn page_id(&self, page: usize) -> u64;
    /// As it is shown, after turning.
    fn size(&self, page: usize) -> (f64, f64);
    /// Another number means that the picture of the page is out of date.
    fn version(&self, page: usize) -> u64;
    /// Draws the page onto white paper, only inside of `area`. `view` leads
    /// from the page to the pixels of `on`.
    fn paint(&self, page: usize, view: [f64; 6], area: Area, on: &mut Surface);

    /// Selection, caret and handles, drawn over the picture on every change.
    fn marks(&self, page: usize) -> Vec<Mark>;
    /// What the page does not show as it should, in one sentence.
    fn hint(&self, _page: usize) -> Option<&'static str> {
        None
    }
    fn pointer(&mut self, event: Pointer) -> Reaction;
    fn key(&mut self, event: Key) -> Reaction;

    /// The text of the field that [`Reaction::edit`] asked for, after each
    /// change. `finish` follows when the user is done.
    fn edited(&mut self, _text: &str) -> Reaction {
        Reaction::default()
    }
    /// Ends an open input. Every command calls it first and stops at `Ask`.
    fn finish(&mut self) -> Finish {
        Finish::Done
    }
    /// Something that the user has to know, once. The window asks after every
    /// event and shows it.
    fn notice(&mut self) -> Option<String> {
        None
    }
    /// The answer to a [`Question`] of `finish` or of a reaction.
    fn answer(&mut self, _yes: bool) -> Reaction {
        Reaction::default()
    }

    /// Begins a search. An empty text ends it and takes away its marks.
    fn find(&mut self, what: &Search);
    /// Searches on for a moment, so that the window stays alive.
    fn find_step(&mut self) -> Progress;
    /// Goes to the next place that was found, or to the one before.
    fn find_next(&mut self, back: bool) -> Reaction;

    /// Headings with their pages, for the list on the left.
    fn outline(&self) -> Vec<Heading> {
        Vec::new()
    }
    fn subject(&self) -> Subject;

    /// Text documents say no, their pages come from the text.
    fn can_arrange(&self) -> bool {
        false
    }
    fn arrange(&mut self, _change: Arrange) -> Reaction {
        Reaction::default()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MarkColour {
    /// The colour that the user chose for the system.
    Accent,
    /// Places that a search found, and the current one of them.
    Found,
    FoundNow,
    Rgb(u32),
}

/// Something above the picture of a page.
#[derive(Clone, Debug)]
pub enum Mark {
    /// Selected text, one shape with four corners for each piece.
    Areas { quads: Vec<[Point; 4]>, colour: MarkColour },
    /// A place where the user can fill something in.
    Fillable(Rect),
    /// The caret from its top to its bottom. The window lets it blink.
    Caret { top: Point, bottom: Point },
    /// A frame around a selected thing, with handles to change its size.
    Frame { area: Rect, handles: bool },
    /// A line such as the edge of a table cell or a guide.
    Line { from: Point, to: Point, colour: MarkColour },
    /// What a tool is drawing at the moment, y grows downwards here too.
    Drawing(Vec<Command>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PointerKind {
    Down,
    /// The second click at the same place. It comes instead of `Down`.
    Double,
    Triple,
    /// Also without a pressed button, see [`Pointer::pressed`].
    Move,
    Up,
}

#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub kind: PointerKind,
    /// Stays the page of `Down` until `Up`, also beyond its edges.
    pub page: usize,
    /// May lie outside of the page.
    pub at: Point,
    /// The page under the pointer, for dragging from one page to another.
    pub over: usize,
    pub over_at: Point,
    /// 1 is the main button, 2 the one for menus.
    pub button: u32,
    pub pressed: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Points of the page for one point of the window. Handles keep their
    /// size on the display with it.
    pub reach: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    /// `KEY_...` of libanyui.
    pub code: u32,
    /// The letter, if the key writes one.
    pub letter: Option<char>,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// What the window has to do after an event.
#[derive(Clone, Debug, Default)]
pub struct Reaction {
    /// False: the event meant nothing here, the window may use it, for
    /// example to scroll.
    pub used: bool,
    /// Marks or pictures have changed. Pictures only where `version` did.
    pub redraw: bool,
    /// Number, order or size of pages has changed.
    pub pages: bool,
    /// Another thing is selected, or its values have changed.
    pub subject: bool,
    /// This part of a page has to be seen.
    pub reveal: Option<(usize, Rect)>,
    pub cursor: Option<Cursor>,
    pub edit: Option<Edit>,
    /// The open field needs this place now, because its text has grown.
    pub edit_area: Option<Rect>,
    /// The open field is no longer needed.
    pub close_edit: bool,
    pub ask: Option<Question>,
    /// A link was chosen. The window asks before it opens one.
    pub link: Option<String>,
}

impl Reaction {
    /// Marks have changed.
    pub fn redraw() -> Self {
        Reaction { used: true, redraw: true, ..Default::default() }
    }
    pub fn subject() -> Self {
        Reaction { subject: true, ..Self::redraw() }
    }
    pub fn pages() -> Self {
        Reaction { pages: true, ..Self::subject() }
    }
    /// Both, for example the end of an input and what comes after it.
    pub fn and(self, next: Reaction) -> Self {
        Reaction {
            used: self.used | next.used,
            redraw: self.redraw | next.redraw,
            pages: self.pages | next.pages,
            subject: self.subject | next.subject,
            close_edit: self.close_edit | next.close_edit,
            reveal: next.reveal.or(self.reveal),
            cursor: next.cursor.or(self.cursor),
            edit: next.edit.or(self.edit),
            edit_area: next.edit_area.or(self.edit_area),
            ask: next.ask.or(self.ask),
            link: next.link.or(self.link),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cursor {
    Arrow,
    Text,
    Hand,
    Move,
    Cross,
    /// Handles at the corners: `\` and `/`.
    ResizeDown,
    ResizeUp,
    ResizeAcross,
    ResizeUpright,
}

/// A field of the user interface above the page.
#[derive(Clone, Debug)]
pub struct Edit {
    pub page: usize,
    pub area: Rect,
    pub text: String,
    /// Size of the letters in points of the page. 0: as in the window.
    pub size: f64,
    pub kind: EditKind,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum EditKind {
    /// Enter ends it.
    Line,
    Lines,
    /// One of these. The text of the edit is the chosen one.
    Choice(Vec<String>),
}

#[derive(Clone, Debug)]
pub enum Finish {
    Done,
    /// The field closes, and the command that wanted to go on waits. After a
    /// no the document can open the field again with [`Reaction::edit`].
    Ask(Question),
}

/// In the language of the user.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Question {
    pub title: String,
    pub question: String,
    pub detail: String,
    pub action: String,
    /// Something goes away with it.
    pub lost: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Search {
    pub text: String,
    /// Capital letters count.
    pub exact: bool,
    pub words: bool,
    /// The page to begin at.
    pub from: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub done: bool,
    pub found: usize,
    /// Counts from 0.
    pub now: Option<usize>,
    /// Set once, when the first place is found.
    pub reveal: Option<(usize, Rect)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Heading {
    pub text: String,
    /// 0 is the highest.
    pub level: u8,
    pub page: usize,
    pub y: f64,
}

/// What is selected. The inspector shows the panels for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Subject {
    Nothing,
    Text,
    Table,
    Picture,
    Shape,
    Note,
    Field,
    Pages,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Arrange {
    /// In front of the page that is `to` now.
    Move { pages: Vec<usize>, to: usize },
    /// Quarters clockwise.
    Rotate { pages: Vec<usize>, quarter: i32 },
    Delete(Vec<usize>),
    /// An empty page in front of this one.
    Insert(usize),
}

/// Keys without a letter, with the numbers that the user interface uses.
pub mod keys {
    pub const ENTER: u32 = 0x100;
    pub const BACKSPACE: u32 = 0x101;
    pub const TAB: u32 = 0x102;
    pub const ESCAPE: u32 = 0x103;
    pub const UP: u32 = 0x105;
    pub const DOWN: u32 = 0x106;
    pub const LEFT: u32 = 0x107;
    pub const RIGHT: u32 = 0x108;
    pub const DELETE: u32 = 0x120;
    pub const HOME: u32 = 0x121;
    pub const END: u32 = 0x122;
    pub const PAGE_UP: u32 = 0x123;
    pub const PAGE_DOWN: u32 = 0x124;
}
