//! Small pictures of all pages at the side: go to a page, choose and move pages.
use crate::layout::{self, Layout};
use crate::{app, changed, commands, go_to, paint, ui};
use alloc::collections::BTreeMap;
use anyos_std::{format, vec, Vec};

const WIDTH: f64 = 104.;
const HEIGHT: f64 = 148.;
const GAP: f64 = 12.;
/// Room for the number of the page.
const BELOW: f64 = 20.;
/// Pictures that are kept.
const MOST: usize = 160;

struct Small {
    width: usize,
    height: usize,
    turned: u32,
    pixels: Vec<u32>,
}

pub struct Thumbs {
    pub visible: bool,
    chosen: Vec<usize>,
    pictures: BTreeMap<usize, Small>,
    layout: Layout,
    /// Where the button went down, where the pointer is, and whether it moved.
    pub drag: Option<(i32, i32, bool)>,
    /// Becomes the only chosen page when the button goes up without a move.
    single: Option<usize>,
}
impl Default for Thumbs {
    fn default() -> Self {
        Thumbs { visible: true, chosen: Vec::new(), pictures: BTreeMap::new(), layout: Layout::default(), drag: None, single: None }
    }
}

impl Thumbs {
    pub fn forget(&mut self, object: usize) {
        self.pictures.remove(&object);
        app().side_dirty = true;
    }
    pub fn pages_changed(&mut self) {
        self.pictures.clear();
        self.layout.pages.clear();
        let count = app().doc.as_ref().map_or(0, |d| d.editor.document().pages().len());
        self.chosen.retain(|p| *p < count);
    }
    pub fn choose(&mut self, pages: Vec<usize>) {
        self.chosen = pages;
    }
    /// The chosen pages in their order, or the current one.
    pub fn chosen(&self, page: usize) -> Vec<usize> {
        if self.chosen.is_empty() { vec![page] } else { self.chosen.clone() }
    }
    pub fn size(&mut self) -> (u32, u32) {
        if let (true, Some(doc)) = (self.layout.pages.is_empty(), &app().doc) {
            let document = doc.editor.document();
            // Every page is as large as it fits, whatever size it has.
            let sizes: Vec<(f64, f64)> = (0..document.pages().len()).map(|i| {
                let (w, h) = layout::size(document, i);
                let part = (WIDTH / w).min(HEIGHT / h);
                ((w * part).max(8.), (h * part).max(8.))
            }).collect();
            self.layout = Layout::place(&sizes, 1., (crate::SIDE - 12) as f64, GAP, BELOW);
        }
        self.layout.size
    }
    /// In front of which page something is dropped.
    fn target(&self, y: f64) -> usize {
        self.layout.pages.partition_point(|p| p.y + p.h / 2. < y)
    }
}

pub fn connect() {
    let a = app();
    a.side.scroll.set_visible(false);
    a.side.scroll.on_scroll(|_| {
        let a = app();
        a.side_dirty |= a.side.stick();
    });
    let canvas = &a.side.canvas;
    canvas.on_mouse_down(|_, y, button| {
        let a = app();
        let y = y + a.side.offset().1;
        let page = a.thumbs.layout.page_at(y as f64 - BELOW);
        if button > 1 || page >= a.thumbs.layout.pages.len() {
            return;
        }
        crate::writing::finish();
        let keys = ui::get_modifiers();
        let mut chosen = a.thumbs.chosen(a.page);
        a.thumbs.single = None;
        if keys & ui::MOD_CTRL != 0 {
            match chosen.binary_search(&page) {
                Ok(i) if chosen.len() > 1 => {
                    chosen.remove(i);
                }
                Ok(_) => {}
                Err(i) => chosen.insert(i, page),
            }
        } else if keys & ui::MOD_SHIFT != 0 {
            chosen = (page.min(a.page)..page.max(a.page) + 1).collect();
        } else if chosen.len() > 1 && chosen.contains(&page) {
            // Perhaps all of them are about to be moved.
            a.thumbs.single = Some(page);
        } else {
            chosen = vec![page];
        }
        a.thumbs.chosen = chosen;
        a.thumbs.drag = Some((y, y, false));
        a.side.canvas.focus();
        if keys & ui::MOD_SHIFT == 0 {
            go_to(page);
        }
        changed();
    });
    canvas.on_mouse_move(|_, y| {
        let a = app();
        let (all, seen) = (a.side.offset().1, a.side.seen.1 as i32);
        let Some(drag) = &mut a.thumbs.drag else { return };
        drag.1 = y + all;
        drag.2 |= (drag.1 - drag.0).abs() > 6;
        a.side_dirty = true;
        // At the edge the others come into view.
        if y < 16 || y > seen - 16 {
            a.side.scroll_to(0, all + if y < 16 { -24 } else { 24 });
        }
    });
    canvas.on_mouse_up(|_, _, _| {
        let a = app();
        let Some((_, y, moved)) = a.thumbs.drag.take() else { return };
        if moved {
            let to = a.thumbs.target(y as f64);
            if commands::may_change(move || commands::move_pages(to)) {
                commands::move_pages(to);
            }
        } else if let Some(page) = a.thumbs.single.take() {
            a.thumbs.chosen = vec![page];
            changed();
        }
        a.side_dirty = true;
    });
}

/// Scrolls to a page if it is out of sight.
pub fn reveal(page: usize) {
    let a = app();
    if a.thumbs.chosen.len() < 2 {
        a.thumbs.chosen = Vec::new();
    }
    a.side_dirty = true;
    let Some(p) = a.thumbs.layout.pages.get(page) else { return };
    let y = a.side.offset().1 as f64;
    let h = a.side.seen.1 as f64;
    if p.y < y || p.y + p.h + BELOW > y + h {
        a.side.scroll_to(0, (p.y - h / 3.) as i32);
    }
}

fn seen() -> core::ops::Range<usize> {
    let a = app();
    let y = a.side.offset().1 as f64;
    a.thumbs.layout.between(y - BELOW, y + a.side.seen.1 as f64)
}
fn in_pixels(page: usize) -> (i32, i32, usize, usize) {
    let a = app();
    let (p, s, y) = (a.thumbs.layout.pages[page], paint::scale(), a.side.offset().1 as f64);
    ((p.x * s) as i32, ((p.y - y) * s) as i32, ((p.w * s) as usize).max(1), ((p.h * s) as usize).max(1))
}

/// Makes one picture that is missing. Says whether there was one.
pub fn step() -> bool {
    let a = app();
    let Some(doc) = a.doc.as_ref().filter(|_| a.thumbs.visible) else { return false };
    for page in seen() {
        let p = &doc.editor.document().pages()[page];
        let (_, _, width, height) = in_pixels(page);
        if a.thumbs.pictures.get(&p.object).is_some_and(|s| (s.width, s.height, s.turned) == (width, height, p.rotation)) {
            continue;
        }
        if a.thumbs.pictures.len() >= MOST {
            a.thumbs.pictures.clear();
        }
        let pixels = paint::small(doc, page, width, height);
        a.thumbs.pictures.insert(p.object, Small { width, height, turned: p.rotation, pixels });
        a.side_dirty = true;
        return true;
    }
    false
}

pub fn draw() {
    let a = app();
    let Some(doc) = a.doc.as_ref().filter(|_| a.thumbs.visible) else { return };
    let size = a.side.pixels();
    if size.0 == 0 || size.1 == 0 {
        return;
    }
    let tc = ui::theme::colors();
    let s = paint::scale();
    let mut frame = vec![tc.sidebar_bg | 0xff00_0000; size.0 * size.1];
    let chosen = a.thumbs.chosen(a.page);
    let seen = seen();
    for page in seen.clone() {
        let (x, y, w, h) = in_pixels(page);
        let (r, b) = (x + w as i32, y + h as i32);
        if chosen.contains(&page) {
            let room = (6. * s) as i32;
            paint::fill(&mut frame, size, [x - room, y - room, r + room, b + (BELOW * s) as i32], tc.accent, 60);
        }
        paint::frame_box(&mut frame, size, [x - 1, y - 1, r + 1, b + 1], paint::blend(tc.sidebar_bg, tc.text, 70), 1);
        match a.thumbs.pictures.get(&doc.editor.document().pages()[page].object) {
            Some(p) if (p.width, p.height) == (w, h) => paint::copy(&mut frame, size, &p.pixels, w, h, x, y),
            _ => paint::fill(&mut frame, size, [x, y, r, b], 0xffffff, 255),
        }
    }
    if let Some((_, y, true)) = a.thumbs.drag {
        let to = a.thumbs.target(y as f64);
        let pages = &a.thumbs.layout.pages;
        let y = pages.get(to).map_or_else(|| pages.last().map_or(0., |p| p.y + p.h + BELOW + 2.), |p| p.y - GAP / 2.);
        let y = ((y - a.side.offset().1 as f64) * s) as i32;
        paint::fill(&mut frame, size, [(14. * s) as i32, y - s as i32, size.0 as i32 - (14. * s) as i32, y + s as i32 + 1], tc.accent, 255);
    }
    a.side.canvas.copy_pixels_from(&frame);
    for page in seen {
        let (x, y, w, h) = in_pixels(page);
        let text = format!("{}", page + 1);
        let middle = x + w as i32 / 2 - (text.len() as f64 * 3.4 * s) as i32;
        let color = if page == a.page { tc.text } else { tc.text_secondary };
        a.side.canvas.draw_text(middle, y + h as i32 + (3. * s) as i32, color, 0, (12. * s) as u16, &text);
    }
}
