//! The cells: a scrolled area with one canvas that always covers just what is seen.
use crate::{app, fonts::Fonts, ui, writing};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use libsheet::{place::{COLUMNS, ROWS}, rules::{Facts, Found}, Area, At, Sheet, Workbook};
use libsheetview::{libchart::Data, paint::{Shown, Source}, Box2, Colours, Extras, Frame, Letters, Selection, View};

/// Width of the scroll bars. Both are always there.
const BAR: u32 = 12;
pub const ZOOM: [u16; 11] = [25, 50, 75, 90, 100, 110, 125, 150, 200, 300, 400];

/// What a sheet looked like when another one was chosen.
#[derive(Clone)]
struct Left {
    selection: Selection,
    scroll: (i64, i64),
    zoom: u16,
}

pub struct Board {
    scroll: ui::ScrollView,
    extent: ui::View,
    pub canvas: ui::Canvas,
    /// To write in a cell
    pub field: ui::TextField,
    /// Where Return goes back to after Tab
    pub home: Option<u32>,
    pub view: View,
    pub selection: Selection,
    pub zoom: u16,
    pub copied: Option<Area>,
    pub filling: Option<Area>,
    pub guide: Option<(bool, i32)>,
    pub charts: Arc<Vec<Data>>,
    pub pictures: crate::pictures::Shown,
    pub store: crate::pictures::Pictures,
    /// The selected chart, and where it is while it is pulled
    pub chart: Option<usize>,
    /// The same for pictures, never both at once
    pub picture: Option<usize>,
    pub pulled: Option<Box2>,
    /// Paint again
    pub dirty: bool,
    /// Sizes of rows and columns may be others
    pub stale: bool,
    left: BTreeMap<u32, Left>,
    frame: Vec<u32>,
    /// For the formats that follow the values
    pub facts: Facts,
    /// Points of the window
    seen: (u32, u32),
    all: (u32, u32),
    place: (i32, i32),
    /// Percent of the display
    scale: u32,
}

pub struct Cells<'a> {
    pub book: &'a Workbook,
    pub sheet: &'a Sheet,
    pub language: &'a str,
    pub facts: &'a Facts,
}
impl Source for Cells<'_> {
    fn shown(&self, at: At) -> Shown {
        let mut s = libsheet::show::cell(self.book, self.sheet, at, self.language);
        // A rule can also ask for another format of the number
        if let Some(format) = self.look(at).and_then(|f| f.look.format) {
            s = libsheet::show::Shown { frozen: s.frozen, ..libsheet::show::value(self.book, self.sheet.value(at), &format, self.language) };
        }
        Shown { text: s.text, colour: s.colour, number: s.number, frozen: s.frozen }
    }
    fn look(&self, at: At) -> Option<Found> {
        self.facts.look(self.book, self.sheet, at)
    }
}

impl Board {
    pub fn new(win: &ui::Window) -> Self {
        let scroll = ui::ScrollView::new();
        scroll.set_dock(ui::DOCK_FILL);
        scroll.set_color(ui::theme::colors().editor_bg);
        let extent = ui::View::new();
        extent.set_position(0, 0);
        extent.set_size(10, 10);
        scroll.add(&extent);
        let canvas = ui::Canvas::new(10, 10);
        canvas.set_position(0, 0);
        // Tab goes to the next cell, not to the next control
        canvas.set_console_input();
        extent.add(&canvas);
        let field = ui::TextField::new();
        field.set_visible(false);
        field.set_capture_tab(true);
        extent.add(&field);
        win.add(&scroll);
        scroll.on_scroll(|_| app().board.scrolled());
        let book = crate::empty_book();
        let view = View::new(&book.sheets()[0], &book.styles, 100, true, &Fonts);
        Board {
            scroll,
            extent,
            canvas,
            field,
            home: None,
            view,
            selection: Selection::default(),
            zoom: 100,
            copied: None,
            filling: None,
            guide: None,
            charts: Default::default(),
            pictures: Default::default(),
            store: Default::default(),
            chart: None,
            picture: None,
            pulled: None,
            dirty: true,
            stale: true,
            left: BTreeMap::new(),
            frame: Vec::new(),
            facts: Facts::default(),
            seen: (0, 0),
            all: (0, 0),
            place: (-1, -1),
            scale: 0,
        }
    }
    /// From points of the window to pixels, and back.
    pub fn pixels(&self, points: i32) -> i32 {
        (points as i64 * self.scale.max(100) as i64 / 100) as i32
    }
    pub fn points(&self, pixels: i32) -> i32 {
        (pixels as i64 * 100 / self.scale.max(100) as i64) as i32
    }
    /// Where the canvas is in `extent`.
    pub fn offset(&self) -> (i32, i32) {
        self.place
    }

    /// Follows the window, the scale of the display and the workbook.
    pub fn follow(&mut self) {
        let (w, h) = self.scroll.get_size();
        let seen = (w.saturating_sub(BAR).max(1), h.saturating_sub(BAR).max(1));
        let scale = ui::theme::get_scale_factor().max(100);
        if scale != self.scale {
            self.scale = scale;
            self.stale = true;
        }
        if seen != self.seen || self.stale {
            self.seen = seen;
            self.canvas.set_size(seen.0, seen.1);
            // Sharp on a fine display too
            self.canvas.set_pixel_size(seen.0 * scale / 100, seen.1 * scale / 100);
            self.rebuild();
        }
    }
    /// Reads the sizes of rows and columns again.
    pub fn rebuild(&mut self) {
        let a = app();
        let (scroll, book) = (self.view.scroll, a.doc.book());
        self.view = View::new(a.sheet(), &book.styles, self.zoom as u32 * self.scale / 100, true, &Fonts);
        self.view.size = (self.canvas.get_stride() as i32, self.canvas.get_height() as i32);
        self.facts = Facts::new(book, a.sheet());
        self.charts = crate::charts::read();
        self.pictures = crate::pictures::read();
        self.chart = self.chart.filter(|&n| n < self.charts.len());
        self.picture = self.picture.filter(|&n| n < self.pictures.len());
        self.stale = false;
        self.scroll_to(scroll);
    }
    /// The scroll bars reach a little further than the filled and the seen cells. For
    /// all million rows their handles would be too small to use.
    fn reach(&mut self) {
        let view = &self.view;
        let used = app().sheet().used().map_or(At::new(0, 0), |u| u.last);
        let (x, y) = view.frozen_end();
        let room = ((view.size.0 - x).max(0) as i64, (view.size.1 - y).max(0) as i64);
        let across = view.across.start(view.frozen.1);
        let down = view.down.start(view.frozen.0);
        let far_column = view.across.at(across + view.scroll.0 + room.0).max(used.column) + 10;
        let far_row = view.down.at(down + view.scroll.1 + room.1).max(used.row) + 50;
        let furthest = view.furthest();
        let most = (
            (view.across.start(far_column.min(COLUMNS)) - across - room.0).clamp(0, furthest.0),
            (view.down.start(far_row.min(ROWS)) - down - room.1).clamp(0, furthest.1),
        );
        let points = |room: u32, most: i64| room + 1 + ((most * 100 + self.scale as i64 - 1) / self.scale as i64) as u32;
        let all = (points(self.seen.0, most.0), points(self.seen.1, most.1));
        if all != self.all {
            self.all = all;
            self.extent.set_size(all.0, all.1);
        }
    }
    /// The scroll bars or the wheel moved.
    fn scrolled(&mut self) {
        let (x, y) = self.scroll.scroll_offsets();
        let (x, y) = (x.clamp(0, (self.all.0 - self.seen.0) as i32), y.clamp(0, (self.all.1 - self.seen.1) as i32));
        if (x, y) == self.place {
            return;
        }
        self.place = (x, y);
        self.canvas.set_position(x, y);
        let furthest = self.view.furthest();
        let scale = self.scale.max(100) as i64;
        self.view.scroll = ((x as i64 * scale / 100).min(furthest.0), (y as i64 * scale / 100).min(furthest.1));
        self.view.fit_head(&Fonts);
        self.reach();
        self.dirty = true;
    }
    pub fn scroll_to(&mut self, to: (i64, i64)) {
        let furthest = self.view.furthest();
        self.view.scroll = (to.0.clamp(0, furthest.0), to.1.clamp(0, furthest.1));
        self.view.fit_head(&Fonts);
        self.reach();
        let scale = self.scale.max(100) as i64;
        // Rounded up, so that a cell at the edge is seen whole
        let points = |pixels: i64| ((pixels * 100 + scale - 1) / scale) as i32;
        self.scroll.set_scroll_offsets(points(self.view.scroll.0), points(self.view.scroll.1));
        self.scrolled();
        self.dirty = true;
    }
    pub fn reveal(&mut self, at: At) {
        self.follow();
        let to = self.view.reveal(at);
        if to != self.view.scroll {
            self.scroll_to(to);
        }
    }
    /// How many rows and columns a page has.
    pub fn page(&self) -> (u32, u32) {
        let part = self.view.parts().last().map_or(Area::cell(At::new(0, 0)), |p| p.area);
        ((part.rows()).saturating_sub(2).max(1), part.columns().saturating_sub(2).max(1))
    }
    pub fn set_zoom(&mut self, zoom: u16) {
        self.zoom = zoom.clamp(ZOOM[0], ZOOM[ZOOM.len() - 1]);
        self.view.scroll = (0, 0);
        self.rebuild();
        self.reveal(self.selection.active);
        app().bars_stale = true;
    }

    /// Keeps what was seen of the old sheet and brings back that of the new one.
    pub fn switch(&mut self, from: Option<u32>, to: &Sheet) {
        if let Some(from) = from {
            self.left.insert(from, Left { selection: self.selection.clone(), scroll: self.view.scroll, zoom: self.zoom });
        }
        let left = self.left.get(&to.id().0).cloned().unwrap_or_else(|| Left {
            selection: {
                // A merged cell is selected as a whole
                let mut chosen = Selection::area(to.selected);
                chosen.areas[0] = to.merged.iter().filter(|m| m.common(&to.selected).is_some()).fold(to.selected, |a, m| a.with(m));
                chosen
            },
            scroll: (0, 0),
            zoom: to.zoom.clamp(ZOOM[0], ZOOM[ZOOM.len() - 1]),
        });
        self.selection = left.selection;
        (self.chart, self.picture) = (None, None);
        self.zoom = left.zoom;
        self.view.scroll = left.scroll;
        self.stale = true;
    }
    /// For another workbook.
    pub fn forget(&mut self) {
        self.left.clear();
        (self.chart, self.picture) = (None, None);
        self.copied = None;
    }
}

fn colours() -> Colours {
    let c = ui::theme::colors();
    let light = ui::theme::is_light();
    let paper = if light { 0xffff_ffff } else { c.editor_bg };
    Colours {
        paper,
        ink: if light { 0xff1a_1a1a } else { c.text },
        quiet: c.text_secondary,
        grid: libsheetview::frame::mix(paper, c.text, 32),
        head: c.sidebar_bg,
        head_chosen: libsheetview::frame::mix(c.sidebar_bg, c.accent, 56),
        accent: c.accent,
    }
}

pub fn paint() {
    let a = app();
    let board = &mut a.board;
    let (width, height) = (board.canvas.get_stride() as i32, board.canvas.get_height() as i32);
    board.view.size = (width, height);
    let extras = Extras {
        selection: Some(board.selection.clone()),
        copied: board.copied.filter(|_| a.clip.as_ref().is_some_and(|c| c.sheet == a.sheet)),
        named: writing::named(),
        filling: board.filling,
        written: a.writing.as_ref().filter(|w| w.sheet == a.sheet && !w.in_bar).map(|w| w.at),
        guide: board.guide,
        charts: board.charts.clone(),
        pictures: board.pictures.clone(),
        chart: board.chart.map(|n| (n, board.pulled)),
        picture: board.picture.map(|n| (n, board.pulled)),
    };
    let mut pixels = core::mem::take(&mut board.frame);
    pixels.clear();
    pixels.resize(width as usize * height as usize, 0);
    let book = a.doc.book();
    let Some(sheet) = book.sheet(a.sheet) else { return };
    let cells = Cells { book, sheet, language: a.language, facts: &board.facts };
    libsheetview::paint(&mut Frame::new(&mut pixels, width, height, &Fonts), &board.view, sheet, &book.styles, &cells, &colours(), &extras);
    board.canvas.copy_pixels_from(&pixels);
    board.frame = pixels;
}

/// How wide a column has to be for what it says, in EMU.
pub fn fitting(column: u32) -> Option<u32> {
    // The first rows are enough for very long tables
    let rows = app().sheet().rows().filter(|(_, r)| !r.hidden && r.get(column).is_some_and(|c| !c.is_blank())).take(5000);
    rows.filter_map(|(row, _)| fitting_cell(app().doc.book(), app().sheet(), At::new(row, column))).max()
}
pub fn fitting_cell(book: &Workbook, sheet: &Sheet, at: At) -> Option<u32> {
    let a = app();
    let view = &a.board.view;
    if sheet.merged_at(at).is_some() {
        return None;
    }
    let text = libsheet::show::cell(book, sheet, at, a.language).text;
    let face = view.face(book.styles.get(sheet.style(at)), 100);
    let width = text.lines().map(|line| Fonts.width(face, line)).max().filter(|w| *w > 0)?;
    Some(view.emu(width + 3 * view.gap()))
}
