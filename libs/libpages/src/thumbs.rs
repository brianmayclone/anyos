//! Small pictures of all pages at the side: go to a page, choose and move pages.
use crate::contract::{Arrange, Paged, Reaction};
use crate::layout::Layout;
use crate::pictures::Pictures;
use crate::pixels::{blend, copy, fill, frame_box};
use crate::{Host, PageView, Pane};
use alloc::{collections::BTreeMap, format, vec, vec::Vec};
use libanyui_client as ui;
use ui::Widget;

const WIDTH: f64 = 104.;
const HEIGHT: f64 = 148.;
const GAP: f64 = 12.;
/// Room for the number of the page.
const BELOW: f64 = 20.;
/// Pixels of the pictures that are kept.
const PIXELS: usize = 10 << 20;
/// Points of the window for the whole list.
pub const SIDE: u32 = 176;

pub struct Thumbs {
    pub pane: Pane,
    visible: bool,
    /// In their order. Empty: the current page.
    chosen: Vec<usize>,
    /// The pages as they were, so that chosen ones are found again.
    order: Vec<u64>,
    pictures: Pictures,
    layout: Layout,
    pub(crate) dirty: bool,
    /// Where the button went down, where the pointer is, and whether it moved.
    drag: Option<(i32, i32, bool)>,
    /// Becomes the only chosen page when the button goes up without a move.
    single: Option<usize>,
}

impl Thumbs {
    pub(crate) fn new() -> Self {
        let pane = Pane::new();
        pane.scroll.set_dock(ui::DOCK_LEFT);
        pane.scroll.set_size(SIDE, 300);
        pane.scroll.set_color(ui::theme::colors().sidebar_bg);
        Thumbs { pane, visible: true, chosen: Vec::new(), order: Vec::new(), pictures: Pictures::new(PIXELS), layout: Layout::default(), dirty: true, drag: None, single: None }
    }
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    pub fn show(&mut self, on: bool) {
        self.visible = on;
        self.pane.scroll.set_visible(on);
        self.dirty = true;
    }
    pub(crate) fn chosen(&self) -> &[usize] {
        &self.chosen
    }
    pub fn choose(&mut self, pages: Vec<usize>) {
        self.chosen = pages;
        self.dirty = true;
    }
    pub(crate) fn clear(&mut self) {
        self.pictures.clear();
        self.chosen.clear();
        (self.drag, self.single) = (None, None);
    }
    /// After pages came, went or moved: the same ones stay chosen.
    pub(crate) fn keep(&mut self, of: &dyn Paged) {
        let order: Vec<u64> = (0..of.pages()).map(|p| of.page_id(p)).collect();
        let places: BTreeMap<u64, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        self.chosen = self.chosen.iter().filter_map(|p| places.get(self.order.get(*p)?).copied()).collect();
        self.chosen.sort_unstable();
        self.order = order;
        (self.drag, self.single) = (None, None);
    }
    pub(crate) fn arrange(&mut self, sizes: &[(f64, f64)]) {
        // Every page is as large as it fits, whatever size it has.
        let small: Vec<(f64, f64)> = sizes.iter().map(|(w, h)| {
            let part = (WIDTH / w).min(HEIGHT / h);
            ((w * part).max(8.), (h * part).max(8.))
        }).collect();
        self.layout = Layout::place(&small, 1., (SIDE - 12) as f64, GAP, BELOW);
        self.dirty = true;
    }
    /// In front of which page something is dropped.
    fn target(&self, y: f64) -> usize {
        self.layout.pages.partition_point(|p| p.y + p.h / 2. < y)
    }

    /// Scrolls to a page if it is out of sight.
    pub(crate) fn reveal(&mut self, page: usize) {
        if self.chosen.len() < 2 {
            self.chosen.clear();
        }
        self.dirty = true;
        let Some(p) = self.layout.pages.get(page) else { return };
        let (y, h) = (self.pane.offset().1 as f64, self.pane.seen.1 as f64);
        if p.y < y || p.y + p.h + BELOW > y + h {
            self.pane.scroll_to(0, (p.y - h / 3.) as i32);
        }
    }

    fn seen(&self, pages: usize) -> core::ops::Range<usize> {
        let y = self.pane.offset().1 as f64;
        let r = self.layout.between(y - BELOW, y + self.pane.seen.1 as f64);
        r.start.min(pages)..r.end.min(pages)
    }
    fn in_pixels(&self, page: usize) -> (i32, i32, usize, usize) {
        let (p, s, y) = (self.layout.pages[page], PageView::scale(), self.pane.offset().1 as f64);
        ((p.x * s) as i32, ((p.y - y) * s) as i32, ((p.w * s) as usize).max(1), ((p.h * s) as usize).max(1))
    }
    /// Makes one picture that is missing. Says whether there was one.
    pub(crate) fn step(&mut self, of: &dyn Paged) -> bool {
        if !self.visible {
            return false;
        }
        for page in self.seen(of.pages()) {
            let (_, _, w, h) = self.in_pixels(page);
            if self.pictures.make(of, page, w, h) {
                self.dirty = true;
                return true;
            }
        }
        false
    }

    /// Says whether there was something to draw.
    pub(crate) fn draw(&mut self, of: &dyn Paged, page: usize) -> bool {
        if !self.visible {
            return false;
        }
        self.dirty |= self.pane.follow(self.layout.size);
        let size = self.pane.pixels();
        if !core::mem::take(&mut self.dirty) || size.0 == 0 || size.1 == 0 {
            return false;
        }
        let (tc, s) = (ui::theme::colors(), PageView::scale());
        let mut frame = vec![tc.sidebar_bg | 0xff00_0000; size.0 * size.1];
        let seen = self.seen(of.pages());
        for i in seen.clone() {
            let (x, y, w, h) = self.in_pixels(i);
            let (r, b) = (x + w as i32, y + h as i32);
            if self.chosen.contains(&i) || self.chosen.is_empty() && i == page {
                let room = (6. * s) as i32;
                fill(&mut frame, size, [x - room, y - room, r + room, b + (BELOW * s) as i32], tc.accent, 60);
            }
            frame_box(&mut frame, size, [x - 1, y - 1, r + 1, b + 1], blend(tc.sidebar_bg, tc.text, 70), 1);
            match self.pictures.get(of.page_id(i)) {
                // One that is a little out of date is better than none.
                Some(p) if (p.width, p.height) == (w, h) => copy(&mut frame, size, &p.pixels, w, h, x, y),
                _ => fill(&mut frame, size, [x, y, r, b], 0xffffff, 255),
            }
        }
        if let Some((_, y, true)) = self.drag {
            let pages = &self.layout.pages;
            let y = pages.get(self.target(y as f64)).map_or_else(|| pages.last().map_or(0., |p| p.y + p.h + BELOW + 2.), |p| p.y - GAP / 2.);
            let (y, edge) = (((y - self.pane.offset().1 as f64) * s) as i32, (14. * s) as i32);
            fill(&mut frame, size, [edge, y - s as i32, size.0 as i32 - edge, y + s as i32 + 1], tc.accent, 255);
        }
        self.pane.canvas.copy_pixels_from(&frame);
        for i in seen {
            let (x, y, w, h) = self.in_pixels(i);
            let text = format!("{}", i + 1);
            let middle = x + w as i32 / 2 - (text.len() as f64 * 3.4 * s) as i32;
            let color = if i == page { tc.text } else { tc.text_secondary };
            self.pane.canvas.draw_text(middle, y + h as i32 + (3. * s) as i32, color, 0, (12. * s) as u16, &text);
        }
        true
    }
}

pub(crate) fn connect(host: Host, view: &mut PageView) {
    view.thumbs.pane.scroll.on_scroll(move |_| {
        if let Some((view, _)) = (host.get)() {
            view.thumbs.dirty |= view.thumbs.pane.stick();
        }
    });
    let canvas = &view.thumbs.pane.canvas;
    canvas.on_mouse_down(move |_, y, button| down(host, y, button));
    canvas.on_mouse_move(move |_, y| {
        let Some((view, of)) = (host.get)() else { return };
        let list = &mut view.thumbs;
        let (all, seen) = (list.pane.offset().1, list.pane.seen.1 as i32);
        let Some(drag) = list.drag.as_mut().filter(|_| of.can_arrange()) else { return };
        drag.1 = y + all;
        drag.2 |= (drag.1 - drag.0).abs() > 6;
        list.dirty = true;
        // At the edge the others come into view.
        if drag.2 && (y < 16 || y > seen - 16) {
            list.pane.scroll_to(0, all + if y < 16 { -24 } else { 24 });
        }
    });
    canvas.on_mouse_up(move |_, _, _| {
        let Some((view, _)) = (host.get)() else { return };
        let single = view.thumbs.single.take();
        let Some((_, y, moved)) = view.thumbs.drag.take() else { return };
        view.thumbs.dirty = true;
        if moved {
            let (pages, to) = (view.chosen(), view.thumbs.target(y as f64));
            host.arrange(Arrange::Move { pages, to });
        } else if let Some(page) = single {
            view.thumbs.chosen = vec![page];
            host.react(Reaction::subject());
        }
    });
}

fn down(host: Host, y: i32, button: u32) {
    let Some((view, _)) = (host.get)() else { return };
    let y = y + view.thumbs.pane.offset().1;
    let page = view.thumbs.layout.page_at(y as f64 - BELOW);
    if button > 1 || page >= view.thumbs.layout.pages.len() || !host.finish() {
        return;
    }
    let keys = ui::get_modifiers();
    let mut chosen = view.chosen();
    view.thumbs.single = None;
    if keys & ui::MOD_CTRL != 0 {
        match chosen.binary_search(&page) {
            Ok(i) if chosen.len() > 1 => {
                chosen.remove(i);
            }
            Ok(_) => {}
            Err(i) => chosen.insert(i, page),
        }
    } else if keys & ui::MOD_SHIFT != 0 {
        let now = view.page();
        chosen = (page.min(now)..page.max(now) + 1).collect();
    } else if chosen.len() > 1 && chosen.contains(&page) {
        // Perhaps all of them are about to be moved.
        view.thumbs.single = Some(page);
    } else {
        chosen = vec![page];
    }
    if keys & ui::MOD_SHIFT == 0 {
        view.go_to(page);
    }
    view.thumbs.chosen = chosen;
    view.thumbs.drag = Some((y, y, false));
    view.thumbs.pane.canvas.focus();
    host.react(Reaction::subject());
}
