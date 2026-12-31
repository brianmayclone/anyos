//! Finds text in all pages, a few of them in each turn.
use crate::{app, layout, status};
use anyos_std::i18n::{t, tf};
use anyos_std::{String, Vec};
use core::ops::Range;
use libpdfedit::words;

#[derive(Default)]
pub struct Search {
    what: String,
    /// The next page to look at.
    next: usize,
    hits: Vec<(usize, Range<usize>)>,
    now: Option<usize>,
    done: bool,
}

impl Search {
    pub fn on(&self, page: usize) -> Vec<(Range<usize>, bool)> {
        let first = self.hits.partition_point(|h| h.0 < page);
        self.hits[first..].iter().enumerate().take_while(|h| h.1 .0 == page).map(|(i, h)| (h.1.clone(), self.now == Some(first + i))).collect()
    }
    pub fn found(&self) -> usize {
        self.hits.len()
    }
    pub fn status(&self) -> Option<String> {
        if self.what.trim().is_empty() {
            None
        } else if let Some(now) = self.now {
            Some(tf("Match {} of {}", &[&(now + 1), &self.hits.len()]))
        } else {
            Some(t(if self.done { "Nothing found" } else { "Searching…" }).into())
        }
    }
}

pub fn start(what: &str) {
    let a = app();
    a.search = Search { what: what.into(), done: what.trim().is_empty(), ..Search::default() };
    a.dirty = true;
    crate::commands::show_state();
    status();
}
/// After the pages changed.
pub fn again() {
    let what = core::mem::take(&mut app().search.what);
    app().search = Search { done: what.trim().is_empty(), what, ..Search::default() };
}

/// Looks at more pages. Says whether there was something to do.
pub fn step() -> bool {
    let a = app();
    let Some(doc) = a.doc.as_ref().filter(|_| !a.search.done) else { return false };
    let document = doc.editor.document();
    let begin = anyos_std::sys::uptime_ms();
    while a.search.next < document.pages().len() {
        let page = a.search.next;
        a.search.next += 1;
        let found = words::find(&document.show(page).letters, &a.search.what);
        // A large file with a frequent letter would fill the memory.
        if a.search.hits.len() < 100_000 {
            a.search.hits.extend(found.into_iter().map(|r| (page, r)));
        }
        if a.search.now.is_none() && page >= a.page {
            if let Some(i) = a.search.hits.iter().position(|h| h.0 >= a.page) {
                a.search.now = Some(i);
                reveal();
            }
        }
        if anyos_std::sys::uptime_ms().wrapping_sub(begin) > 12 {
            status();
            return true;
        }
    }
    a.search.done = true;
    if a.search.now.is_none() && !a.search.hits.is_empty() {
        a.search.now = Some(0);
        reveal();
    }
    a.dirty = true;
    crate::commands::show_state();
    status();
    true
}

pub fn next(by: i32) {
    let a = app();
    let count = a.search.hits.len() as i32;
    if count == 0 {
        return;
    }
    let now = a.search.now.map_or(0, |n| n as i32 + by);
    a.search.now = Some(now.rem_euclid(count) as usize);
    reveal();
    status();
}

/// Scrolls so that the current place is seen.
fn reveal() {
    let a = app();
    let (Some(doc), Some((page, range))) = (&a.doc, a.search.now.map(|n| a.search.hits[n].clone())) else { return };
    let drawing = a.paint.drawing(doc, page);
    let (Some(q), Some(p)) = (words::quads(&drawing.letters, range).first().copied(), a.layout.pages.get(page)) else { return };
    let m = layout::view(doc.editor.document(), page, p.x, p.y, p.w, p.h);
    let b = layout::from_page(m, layout::around(q[0], q[2]));
    let (x, y) = a.main.offset();
    let (w, h) = (a.main.seen.0 as f64, a.main.seen.1 as f64);
    let inside = b[1] > y as f64 + 20. && b[3] < y as f64 + h - 20. && b[0] > x as f64 && b[2] < x as f64 + w;
    if !inside {
        a.main.scroll_to((b[0] - w / 2.) as i32, (b[1] - h / 3.) as i32);
    }
    a.dirty = true;
}
