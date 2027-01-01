//! The pages of a document in a window.
use crate::contract::{Finish, Paged, Reaction, Surface};
use crate::field::Field;
use crate::layout::{Layout, Place, Zoom, FULL, GAP};
use crate::pictures::Pictures;
use crate::pixels::{blend, copy, frame_box};
use crate::{marks, thumbs::Thumbs, Pane};
use alloc::{vec, vec::Vec};
use libanyui_client as ui;
use ui::Widget;

/// Pixels of all pictures of pages together.
const PIXELS: usize = 48 << 20;
/// Milliseconds for which the caret is seen, and then is not.
const BLINK: u32 = 530;

/// Shows the pages of one document. The program owns both and calls
/// [`crate::connect`] once, and [`PageView::tick`] many times in a second.
pub struct PageView {
    pub main: Pane,
    pub thumbs: Thumbs,
    pub(crate) layout: Layout,
    zoom: Zoom,
    /// The current page, which is the one in the middle.
    page: usize,
    pictures: Pictures,
    frame: Vec<u32>,
    window: (u32, u32),
    dirty: bool,
    pub(crate) field: Option<Field>,
    /// A question about the document is open. No command may go on.
    pub(crate) asking: bool,
    pub(crate) press: crate::events::Press,
    pub(crate) host: Option<crate::Host>,
    searching: bool,
    /// When the caret began to be seen.
    caret: u32,
    caret_seen: bool,
    now: u32,
}

/// What the program has to look at after a [`PageView::tick`].
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct News {
    /// Page, zoom or hint: the status bar.
    pub status: bool,
    /// The search has gone on.
    pub found: bool,
}

impl PageView {
    pub fn new() -> Self {
        let main = Pane::new();
        main.scroll.set_dock(ui::DOCK_FILL);
        main.scroll.set_color(ui::theme::colors().editor_bg);
        PageView {
            main, thumbs: Thumbs::new(), layout: Layout::default(), zoom: Zoom::Width, page: 0, pictures: Pictures::new(PIXELS),
            frame: Vec::new(), window: (0, 0), dirty: true, field: None, asking: false, press: Default::default(), host: None,
            searching: false, caret: 0, caret_seen: true, now: 0,
        }
    }

    pub fn page(&self) -> usize {
        self.page
    }
    pub fn zoom(&self) -> Zoom {
        self.zoom
    }
    /// The zoom as it is, also when it follows the window.
    pub fn percent(&self) -> u32 {
        (self.layout.scale / FULL * 100. + 0.5) as u32
    }
    pub(crate) fn redraw_pages(&mut self) {
        self.dirty = true;
    }
    pub fn redraw(&mut self) {
        self.dirty = true;
        self.thumbs.dirty = true;
    }

    /// Another document is shown from now on.
    pub fn opened(&mut self, of: &dyn Paged) {
        self.close_field();
        self.pictures.clear();
        self.thumbs.clear();
        self.thumbs.keep(of);
        self.press = Default::default();
        (self.page, self.asking, self.searching) = (0, false, false);
        self.layout = Layout::default();
        self.arrange(of, None);
        self.main.scroll_to(0, 0);
    }

    pub fn set_zoom(&mut self, of: &dyn Paged, zoom: Zoom, at: Option<(i32, i32)>) {
        self.zoom = zoom;
        self.arrange(of, at);
    }
    /// The next round size, larger or smaller.
    pub fn zoom_by(&mut self, of: &dyn Paged, larger: bool, at: Option<(i32, i32)>) {
        const STEPS: [u32; 15] = [10, 25, 33, 50, 67, 75, 90, 100, 125, 150, 200, 300, 400, 600, 800];
        let now = self.layout.scale / FULL * 100.;
        let next = if larger { STEPS.iter().find(|s| **s as f64 > now + 0.6) } else { STEPS.iter().rev().find(|s| (**s as f64) < now - 0.6) };
        if let Some(step) = next {
            self.set_zoom(of, Zoom::Percent(*step), at);
        }
    }

    /// Lays out the pages and keeps the same part of them in the middle, or
    /// the place under the pointer.
    pub fn arrange(&mut self, of: &dyn Paged, at: Option<(i32, i32)>) {
        let room = self.main.room();
        if room.0 < 20 {
            return;
        }
        let (x, y) = self.main.offset();
        let (px, py) = at.map_or((self.main.seen.0 as f64 / 2., self.main.seen.1 as f64 / 2.), |p| (p.0 as f64, p.1 as f64));
        let page = self.layout.page_at(y as f64 + py);
        let part = self.layout.pages.get(page).map(|p| ((x as f64 + px - p.x) / p.w, (y as f64 + py - p.y) / p.h));
        let sizes: Vec<(f64, f64)> = (0..of.pages()).map(|p| of.size(p)).collect();
        self.layout = Layout::new(&sizes, self.zoom, room);
        self.main.follow(self.layout.size);
        if let (Some((u, v)), Some(p)) = (part, self.layout.pages.get(page)) {
            // At the start it stays there, also when the room changes.
            let start = at.is_none() && y == 0;
            self.main.scroll_to((p.x + u * p.w - px) as i32, if start { 0 } else { (p.y + v * p.h - py) as i32 });
        }
        self.page = self.page.min(of.pages().saturating_sub(1));
        self.thumbs.arrange(&sizes);
        self.dirty = true;
        self.place_field();
    }

    pub fn go_to(&mut self, page: usize) {
        let Some(p) = self.layout.pages.get(page).copied() else { return };
        let x = self.main.offset().0;
        self.main.scroll_to(x, (p.y - GAP) as i32);
        self.page = page;
        self.dirty = true;
        self.thumbs.reveal(page);
    }
    /// Scrolls so that a part of a page is seen, and not farther than needed.
    pub fn reveal(&mut self, page: usize, area: [f64; 4]) {
        let Some(p) = self.layout.pages.get(page) else { return };
        let s = self.layout.scale;
        let b = [p.x + area[0] * s, p.y + area[1] * s, p.x + area[2] * s, p.y + area[3] * s];
        let (x, y) = self.main.offset();
        let (w, h) = (self.main.seen.0 as f64, self.main.seen.1 as f64);
        // Far away it goes to the upper third, close by it follows the text.
        let along = |from: f64, to: f64, now: f64, room: f64, edge: f64| {
            if from >= now + edge && to <= now + room - edge {
                now
            } else if from < now - room || to > now + 2. * room {
                from - room / 3.
            } else if from < now + edge {
                from - edge
            } else {
                (to - room + edge).min(from - edge)
            }
        };
        let to = (along(b[0], b[2], x as f64, w, 4.), along(b[1], b[3], y as f64, h, 20.));
        if (to.0 as i32, to.1 as i32) != (x, y) {
            self.main.scroll_to(to.0 as i32, to.1 as i32);
        }
        self.dirty = true;
    }

    /// Does what a document asked for. Questions and links are for the program.
    pub fn react(&mut self, of: &dyn Paged, what: &Reaction) {
        if what.pages {
            self.press = Default::default();
            self.arrange(of, None);
            self.thumbs.keep(of);
        }
        if what.close_edit {
            self.close_field();
        }
        if what.redraw || what.pages {
            self.redraw();
            self.show_caret();
        }
        if let Some(edit) = &what.edit {
            self.open_field(edit);
        }
        if let (Some(area), Some(field)) = (what.edit_area, &mut self.field) {
            field.edit.area = area;
            self.place_field();
        }
        match what.reveal {
            // Pages that came or moved are shown from their top.
            Some((page, _)) if what.pages => self.go_to(page),
            Some((page, area)) => self.reveal(page, area),
            None => {}
        }
        // A change of the text or of the pages can begin the search again.
        self.searching |= what.subject;
    }

    /// Ends an open input. False: a question is open, and the command that
    /// asked must not go on. The question is in the answer.
    pub fn finish(&mut self, of: &mut dyn Paged) -> Result<(), Option<crate::Question>> {
        if self.asking {
            return Err(None);
        }
        self.press = Default::default();
        let done = of.finish();
        self.close_field();
        self.redraw();
        match done {
            Finish::Done => Ok(()),
            Finish::Ask(question) => Err(Some(question)),
        }
    }

    pub fn searches(&mut self) {
        self.searching = true;
        self.dirty = true;
    }
    pub fn is_searching(&self) -> bool {
        self.searching
    }
    /// A question about the document is open.
    pub fn is_asking(&self) -> bool {
        self.asking
    }
    /// The colours of the system are others now.
    pub fn theme_changed(&mut self) {
        let tc = ui::theme::colors();
        self.main.scroll.set_color(tc.editor_bg);
        self.thumbs.pane.scroll.set_color(tc.sidebar_bg);
        self.redraw();
    }

    fn show_caret(&mut self) {
        (self.caret, self.caret_seen) = (self.now, true);
    }

    /// Everything that takes time happens here in small pieces. `now` counts
    /// milliseconds.
    pub fn tick(&mut self, of: &mut dyn Paged, now: u32) -> News {
        let mut news = News::default();
        self.now = now;
        let window = self.main.scroll.get_size();
        if self.layout.pages.is_empty() || window != self.window {
            self.window = window;
            self.arrange(of, None);
            news.status = true;
        }
        self.dirty |= self.main.follow(self.layout.size);
        let seen = now.wrapping_sub(self.caret) / BLINK % 2 == 0;
        if seen != self.caret_seen {
            self.caret_seen = seen;
            let (first, last) = self.seen();
            self.dirty |= (first..last).any(|p| of.marks(p).iter().any(|m| matches!(m, crate::Mark::Caret { .. })));
        }
        if core::mem::take(&mut self.dirty) {
            news.status |= self.draw(of);
            let (_, y) = self.main.offset();
            let page = self.layout.page_at(y as f64 + self.main.seen.1 as f64 * 0.4);
            if page != self.page && !self.press.down {
                self.page = page;
                self.thumbs.reveal(page);
                news.status = true;
            }
            self.thumbs.dirty |= news.status;
        }
        if self.thumbs.draw(of, self.page) {
            return news;
        }
        if self.searching {
            let progress = of.find_step();
            self.searching = !progress.done;
            if let Some((page, area)) = progress.reveal {
                self.reveal(page, area);
            }
            self.dirty |= progress.found > 0;
            news.found = true;
        } else if !self.thumbs.step(of) {
            self.ahead(of);
        }
        news
    }

    fn seen(&self) -> (usize, usize) {
        let top = self.main.offset().1 as f64;
        let r = self.layout.between(top, top + self.main.seen.1 as f64);
        (r.start, r.end)
    }
    pub(crate) fn scale() -> f64 {
        ui::theme::get_scale_factor().max(100) as f64 / 100.
    }
    fn in_pixels(&self, page: usize) -> (i32, i32, usize, usize) {
        let (Place { x, y, w, h }, s, o) = (self.layout.pages[page], Self::scale(), self.main.offset());
        let whole = |v: f64| ((v * s + 0.5) as i64).max(1) as usize;
        (((x - o.0 as f64) * s) as i32, ((y - o.1 as f64) * s) as i32, whole(w), whole(h))
    }

    /// Says whether a page was drawn for the first time.
    fn draw(&mut self, of: &dyn Paged) -> bool {
        let size = self.main.pixels();
        if size.0 == 0 || size.1 == 0 {
            return false;
        }
        let tc = ui::theme::colors();
        let mut frame = core::mem::take(&mut self.frame);
        frame.clear();
        frame.resize(size.0 * size.1, tc.editor_bg | 0xff00_0000);
        let mut new = false;
        let look = marks::Look { accent: tc.accent, scale: Self::scale(), caret: self.caret_seen };
        let (first, last) = self.seen();
        for page in first..last.min(of.pages()) {
            let (x, y, w, h) = self.in_pixels(page);
            new |= self.pictures.make(of, page, w, h);
            // A soft edge, so that white pages end somewhere on a light ground.
            frame_box(&mut frame, size, [x - 1, y - 1, x + w as i32 + 1, y + h as i32 + 1], blend(tc.editor_bg, tc.text, 60), 1);
            if let Some(p) = self.pictures.get(of.page_id(page)) {
                copy(&mut frame, size, &p.pixels, w, h, x, y);
            }
            let (pw, ph) = of.size(page);
            let view = [w as f64 / pw.max(1e-3), 0., 0., h as f64 / ph.max(1e-3), x as f64, y as f64];
            let area = [x.max(0), y.max(0), (x + w as i32).min(size.0 as i32), (y + h as i32).min(size.1 as i32)];
            marks::draw(&of.marks(page), view, area, &look, &mut Surface { pixels: &mut frame, width: size.0, height: size.1 });
        }
        self.main.canvas.copy_pixels_from(&frame);
        self.frame = frame;
        new
    }
    /// Prepares the pages around the ones that are seen.
    fn ahead(&mut self, of: &dyn Paged) {
        let (first, last) = self.seen();
        for page in [last, first.wrapping_sub(1)] {
            if page < self.layout.pages.len().min(of.pages()) {
                let (_, _, w, h) = self.in_pixels(page);
                if w * h < PIXELS / 4 && self.pictures.make(of, page, w, h) {
                    return;
                }
            }
        }
    }

    /// The part of a page that is seen, or all of it.
    pub fn seen_part(&self, page: usize) -> [f64; 4] {
        let Some(p) = self.layout.pages.get(page) else { return [0., 0., 595., 842.] };
        let (o, s) = (self.main.offset(), self.layout.scale);
        let (x, y) = (o.0 as f64 - p.x, o.1 as f64 - p.y);
        let part = [x.max(0.), y.max(0.), (x + self.main.seen.0 as f64).min(p.w), (y + self.main.seen.1 as f64).min(p.h)];
        if part[2] > part[0] && part[3] > part[1] { part.map(|v| v / s) } else { [0., 0., p.w / s, p.h / s] }
    }

    /// The page and the place on it for a point of the canvas.
    pub fn place(&self, x: i32, y: i32) -> Option<(usize, [f64; 2])> {
        let page = self.layout.page_at((y + self.main.offset().1) as f64);
        Some((page, self.on_page(page, x, y)?))
    }
    pub(crate) fn on_page(&self, page: usize, x: i32, y: i32) -> Option<[f64; 2]> {
        let (p, o) = (self.layout.pages.get(page)?, self.main.offset());
        Some([((x + o.0) as f64 - p.x) / self.layout.scale, ((y + o.1) as f64 - p.y) / self.layout.scale])
    }
    /// The chosen thumbnails, or the current page.
    pub fn chosen(&self) -> Vec<usize> {
        let chosen = self.thumbs.chosen();
        if chosen.is_empty() { vec![self.page] } else { chosen.to_vec() }
    }
}
