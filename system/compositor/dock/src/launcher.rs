//! The app launcher: system and personal programs with a search field.
//! It opens above the Dock from its first icon or with the Windows key.
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as anyui;
use anyui::Widget;

use crate::config::is_launcher;
use crate::fan_layout::{margins, Edge, Rect};
use crate::framebuffer::{Framebuffer, Panel, Pointer, Tone};
use crate::launcher_layout::*;
use crate::programs::{self, News, Program};
use crate::settings::{POS_BOTTOM, POS_LEFT};
use crate::theme::*;
use crate::types::Icon;
use crate::window_previews::Request;
use crate::{motion, DockApp};

const OPEN_MS: u32 = 220;
const CLOSE_MS: u32 = 160;
const AFTER_MENU_MS: u32 = 150;
/// The panel rises by this distance while it appears.
const RISE: i32 = 18;
const MARGIN: i32 = 42;
/// Progress of the opening from which the text field takes over.
const TYPE_FROM: i32 = 500;
const RADIUS: i32 = 24;
const SEARCH_FONT: u16 = 16;
const GLYPH: i32 = 18;
/// Height of a line under an icon.
const LINE: i32 = 16;
/// Start of the text behind the magnifying glass.
const TEXT_X: i32 = 40;
/// One notch of the wheel.
const NOTCH: i32 = 78;
const SCROLL_MS: u32 = 140;
/// Leave the start of the desktop to other programs.
const PREPARE_AFTER_MS: u32 = 1000;
/// Programs can be installed or removed while the panel is open.
const LOOK_AGAIN_MS: u32 = 2000;
/// Before the list is known, the panel takes the space it may have.
const UNKNOWN: i32 = 1 << 20;

struct App {
    path: String,
    /// The title on one or two lines as wide as a cell.
    label: (String, Option<String>),
    names: [String; 2],
    keywords: String,
    icon: Option<Icon>,
    /// The icon has arrived, or there is none.
    settled: bool,
}

/// The installed programs. Kept between two openings, with their icons.
#[derive(Default)]
pub struct Catalog {
    apps: Vec<App>,
    /// Title and programs. The first section has no title.
    sections: Vec<(String, Vec<usize>)>,
    scale: u32,
    started: u32,
    /// The last look at the disk.
    looked: u32,
}

impl Catalog {
    pub fn complete(&self) -> bool { !self.apps.is_empty() && self.apps.iter().all(|a| a.settled) }

    /// Look at the disk again. Known icons stay.
    fn refresh(&mut self) {
        self.looked = anyos_std::sys::uptime();
        let scale = anyui::theme::get_scale_factor();
        if scale != self.scale {
            for app in &mut self.apps { (app.icon, app.settled) = (None, false); }
            self.scale = scale;
        }
        let known = self.apps.iter().filter(|a| a.settled).map(|a| a.path.clone()).collect();
        programs::request(known, ICON as u32, scale);
    }

    /// Take over what the reader has found. True if something changed.
    fn receive(&mut self) -> bool {
        let mut changed = false;
        for (scale, news) in programs::news() {
            match news {
                News::Programs(found) => changed |= self.replace(found),
                News::Icon(path, icon) if scale == self.scale => {
                    if let Some(app) = self.apps.iter_mut().find(|a| a.path == path) {
                        (app.icon, app.settled) = (icon, true);
                        changed = true;
                    }
                }
                // The display has changed meanwhile.
                News::Icon(..) => {}
            }
        }
        changed
    }

    fn replace(&mut self, found: Vec<Program>) -> bool {
        if found.len() == self.apps.len() && found.iter().zip(&self.apps).all(|(f, a)| f.path == a.path && f.names == a.names) {
            return false;
        }
        let mut old = core::mem::take(&mut self.apps);
        self.sections = alloc::vec![(String::new(), Vec::new())];
        for (i, p) in found.into_iter().enumerate() {
            match self.sections.iter_mut().find(|s| s.0 == p.folder) {
                Some(section) => section.1.push(i),
                None => self.sections.push((p.folder, alloc::vec![i])),
            }
            let (icon, settled) = old.iter().position(|a| a.path == p.path)
                .map_or((None, false), |i| {
                    let known = old.swap_remove(i);
                    (known.icon, known.settled)
                });
            self.apps.push(App {
                label: crate::caption::lines(&p.title, |line| width(line) <= CELL.0 - 6),
                path: p.path, names: p.names, keywords: p.keywords, icon, settled,
            });
        }
        self.sections[1..].sort_by(|a, b| t(&a.0).cmp(t(&b.0)));
        true
    }
}

pub struct Launcher {
    win: anyui::Window,
    canvas: anyui::Canvas,
    field: u32,
    fb: Framebuffer,
    /// The scrolled programs, clipped by the size of this layer.
    list: Framebuffer,
    frame: Frame,
    page: Page,
    shown: Vec<usize>,
    titles: Vec<String>,
    query: String,
    empty: bool,
    selected: Option<usize>,
    pressed: Option<usize>,
    chosen: Option<String>,
    inside: bool,
    pointer: (i32, i32),
    /// Distance between the pointer and the top of the scroll bar's thumb.
    grabbed: Option<i32>,
    scroll: i32,
    scroll_from: i32,
    scroll_to: i32,
    scroll_since: u32,
    /// The programs move below the pointer, and the selection with them.
    wheeled: bool,
    front: Option<Request>,
    /// Gets the keyboard back when nothing was chosen.
    front_owner: u32,
    give_back: bool,
    dirty: bool,
    light: bool,
    progress: i32,
    from: i32,
    target: i32,
    since: u32,
}

impl Launcher {
    pub fn busy(&self) -> bool {
        self.dirty || self.progress != self.target || self.target == 0
            || self.scroll != self.scroll_to || self.chosen.is_some() || self.front.is_some()
    }

    /// From the window to the content of the list.
    fn cell_at(&self, x: i32, y: i32) -> Option<usize> {
        let v = self.view();
        if !v.contains(x, y) || self.target == 0 { return None; }
        let (x, y) = (x - v.x, y - v.y + self.scroll);
        // The gaps between the cells belong to nobody.
        self.page.cells.iter().position(|c| Rect::new(c.x + 4, c.y + 2, c.w - 8, c.h - 4).contains(x, y))
    }

    fn view(&self) -> Rect {
        let (v, p) = (self.frame.view, self.frame.panel);
        let (left, top) = margins(p, MARGIN);
        Rect::new(v.x - p.x + left, v.y - p.y + top, v.w, v.h)
    }

    fn select(&mut self, cell: Option<usize>) {
        self.dirty |= self.selected != cell;
        self.selected = cell;
    }

    fn furthest(&self) -> i32 { (self.page.height - self.frame.view.h).max(0) }

    fn scroll_towards(&mut self, to: i32, animate: bool) {
        self.scroll_to = to.clamp(0, self.furthest());
        self.scroll_from = self.scroll;
        self.scroll_since = anyos_std::sys::uptime();
        if !animate { self.scroll = self.scroll_to; }
        self.dirty = true;
    }

    /// Track and thumb in window coordinates, if there is something to scroll.
    fn thumb(&self) -> Option<Rect> {
        if self.furthest() == 0 { return None; }
        let v = self.view();
        let track = v.h - 16;
        let h = (track * v.h / self.page.height).max(32);
        Some(Rect::new(v.x + v.w - 10, v.y + 4 + (track - h) * self.scroll / self.furthest(), 5, h))
    }

    fn drag(&mut self, y: i32) {
        let (Some(at), Some(thumb)) = (self.grabbed, self.thumb()) else { return };
        let v = self.view();
        let way = (v.h - 16 - thumb.h).max(1);
        self.scroll_towards((y - at - v.y - 4) * self.furthest() / way, false);
    }

    fn arrow(&mut self, dx: i32, dy: i32) {
        let next = step(self.selected, &self.page.cells, dx, dy);
        self.select(next);
        if let Some(i) = next {
            let to = reveal(self.page.cells[i], self.scroll_to, self.frame.view.h, self.page.height);
            self.scroll_towards(to, true);
        }
    }

    fn choose(&mut self, cell: Option<usize>) {
        self.chosen = cell.and_then(|i| self.shown.get(i))
            .and_then(|i| crate::app().catalog.apps.get(*i)).map(|a| a.path.clone());
    }

    fn cancel(&mut self) {
        self.give_back = true;
        self.fold_away();
    }

    fn fold_away(&mut self) {
        if self.target != 0 {
            self.from = self.progress;
            self.target = 0;
            self.since = anyos_std::sys::uptime();
            anyui::Control::from_id(self.field).set_visible(false);
        }
    }

    fn fill(&mut self, catalog: &Catalog) {
        self.shown.clear();
        self.titles.clear();
        let query = fold(&self.query);
        let sections: Vec<(usize, bool)> = if query.is_empty() {
            catalog.sections.iter().map(|(title, apps)| {
                self.shown.extend(apps);
                self.titles.push(t(title).into());
                (apps.len(), !title.is_empty())
            }).collect()
        } else {
            let mut hits: Vec<(u8, usize)> = catalog.apps.iter().enumerate()
                .filter_map(|(i, a)| Some((rank(&query, &a.names, &a.keywords)?, i))).collect();
            hits.sort();
            self.shown.extend(hits.iter().map(|h| h.1));
            self.titles.push(String::new());
            alloc::vec![(hits.len(), false)]
        };
        self.page = page(&sections, self.frame.columns);
        self.empty = !query.is_empty() && self.shown.is_empty();
        self.pressed = None;
    }

    fn search(&mut self, catalog: &Catalog) {
        let mut buf = [0u8; 256];
        let len = anyui::Control::from_id(self.field).get_text(&mut buf) as usize;
        let query = core::str::from_utf8(&buf[..len.min(buf.len())]).unwrap_or("");
        if query == self.query { return; }
        self.query = query.into();
        self.fill(catalog);
        self.selected = (!self.query.trim().is_empty() && !self.shown.is_empty()).then_some(0);
        self.scroll_towards(0, false);
    }
}

/// Events of an older window can still arrive after the next one opened.
fn with(id: u32, act: impl FnOnce(&mut Launcher)) {
    if let Some(l) = crate::app().launcher.as_mut().filter(|l| l.win.id() == id) {
        act(l);
        crate::ensure_fast_timer();
    }
}

pub fn toggle(a: &mut DockApp) {
    if a.launcher.as_ref().is_some_and(|l| l.target != 0) { close(a) } else { open(a) }
}

/// A closing menu hands the focus back to the Dock and would fold the panel.
pub fn open_after_menu(a: &mut DockApp) {
    a.open_launcher_at = Some(anyos_std::sys::uptime());
    crate::ensure_fast_timer();
}

/// Fold the launcher and return to the window in front.
pub fn close(a: &mut DockApp) {
    if let Some(l) = &mut a.launcher { l.cancel(); }
    crate::ensure_fast_timer();
}

/// Remove it at once, for example when the screen changes.
pub fn dismiss(a: &mut DockApp) {
    if let Some(l) = a.launcher.take() {
        l.win.destroy();
        a.needs_redraw = true;
    }
}

pub fn dock_edge() -> Edge {
    match geometry().position {
        POS_BOTTOM => Edge::Bottom,
        POS_LEFT => Edge::Left,
        _ => Edge::Right,
    }
}

/// The programs have other names now, so they also have another order.
pub fn language_changed(a: &mut DockApp) {
    dismiss(a);
    if a.catalog.scale != 0 {
        a.catalog.refresh();
    }
}

pub fn open(a: &mut DockApp) {
    dismiss(a);
    crate::fan::dismiss(a);
    a.catalog.refresh();
    let front = Request::send(a.compositor_chan, &[anyos_std::process::getpid()], 1, 1);
    let edge = dock_edge();
    let screen = (a.screen_width as i32, a.screen_height as i32);
    let (along, inset) = crate::render::slot_centre(0, a.items.len(), a.screen_width, a.screen_height);
    let icon = a.items.first().is_some_and(is_launcher).then_some(along);
    let sizes: Vec<(usize, bool)> = a.catalog.sections.iter().map(|s| (s.1.len(), !s.0.is_empty())).collect();
    let content = page(&sizes, columns(edge, inset, screen)).height;
    let content = if a.catalog.apps.is_empty() { UNKNOWN } else { content };
    let frame = frame(edge, inset, screen, content, icon);

    let p = frame.panel;
    let (left, top) = margins(p, MARGIN);
    let (w, h) = ((left + p.w + MARGIN) as u32, (top + p.h + MARGIN) as u32);
    let win = anyui::Window::new_with_flags("App Launcher", p.x - left, p.y - top, w, h,
        anyui::WIN_FLAG_BORDERLESS | anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_ALWAYS_ON_TOP
            | anyui::WIN_FLAG_SKIP_TASKBAR | anyui::WIN_FLAG_ALPHA_HIT_TEST);
    win.set_color(0);
    // Blur the desktop behind the panel even without a hardware glass effect.
    anyui::set_blur_behind(&win, 18);
    let canvas = anyui::Canvas::new(w, h);
    canvas.set_position(0, 0);
    canvas.set_interactive(true);
    win.add(&canvas);
    let field = anyui::TextField::new();
    field.set_position(left + PAD + TEXT_X - 8, top + PAD + 2);
    field.set_size((frame.search.w - TEXT_X) as u32, SEARCH_H as u32 - 4);
    field.set_color(0);
    field.set_text_color(tooltip_text());
    field.set_font_size(SEARCH_FONT as u32);
    field.set_max_length(200);
    win.add(&field);
    let fb = Framebuffer::new(&canvas, w, h);
    let list = fb.layer(frame.view.w as u32, frame.view.h as u32);
    listen(&win, &canvas, &field);
    // The caret must not stand there before its panel.
    field.set_visible(false);

    let mut launcher = Launcher {
        win, canvas, field: field.id(), fb, list, frame, page: page(&[], 1),
        shown: Vec::new(), titles: Vec::new(), query: String::new(), empty: false,
        selected: None, pressed: None, chosen: None, inside: false, pointer: (0, 0), grabbed: None,
        scroll: 0, scroll_from: 0, scroll_to: 0, scroll_since: 0, wheeled: false,
        front, front_owner: 0, give_back: false, dirty: true, light: is_light(),
        progress: 0, from: 0, target: 1000, since: anyos_std::sys::uptime(),
    };
    launcher.fill(&a.catalog);
    a.launcher = Some(launcher);
    a.needs_redraw = true;
    crate::ensure_fast_timer();
}

fn listen(win: &anyui::Window, canvas: &anyui::Canvas, field: &anyui::TextField) {
    let id = win.id();
    canvas.on_mouse_move(move |x, y| with(id, |l| {
        l.dirty |= !l.inside;
        l.inside = true;
        l.pointer = (x, y);
        if l.grabbed.is_some() { return l.drag(y); }
        // While a search has hits, one of them always stays selected.
        let cell = l.cell_at(x, y).or(l.selected.filter(|_| !l.query.is_empty()));
        l.select(cell);
    }));
    canvas.on_mouse_leave(move |_| with(id, |l| {
        l.inside = false;
        l.dirty = true;
        if l.query.is_empty() { l.select(None); }
    }));
    canvas.on_mouse_down(move |x, y, button| with(id, |l| {
        // The shadow belongs to this window too, but it looks like outside.
        let p = l.frame.panel;
        let (left, top) = margins(p, MARGIN);
        if !Rect::new(left, top, p.w, p.h).contains(x, y) { return l.cancel(); }
        if button == 1 {
            let thumb = l.thumb().filter(|r| Rect::new(r.x - 5, r.y, r.w + 12, r.h).contains(x, y));
            if let Some(thumb) = thumb {
                l.grabbed = Some(y - thumb.y);
            } else {
                l.pressed = l.cell_at(x, y);
                if l.pressed.is_some() { l.selected = l.pressed; }
                l.dirty = true;
            }
        }
        // Typing goes on after a click beside the programs.
        anyui::Control::from_id(l.field).focus();
    }));
    canvas.on_mouse_up(move |x, y, _| with(id, |l| {
        l.grabbed = None;
        if let Some(cell) = l.pressed.take() {
            l.dirty = true;
            if l.cell_at(x, y) == Some(cell) { l.choose(Some(cell)); }
        }
    }));
    canvas.on_wheel(move |dz| with(id, |l| {
        l.wheeled = true;
        let to = l.scroll_to - dz * NOTCH;
        l.scroll_towards(to, true);
    }));
    win.on_blur(move |_| with(id, Launcher::fold_away));
    field.on_text_changed(move |_| with(id, |l| l.search(&crate::app().catalog)));
    field.on_submit(move |_| with(id, |l| { let cell = l.selected; l.choose(cell) }));
    // The field keeps the keys it uses itself and passes on all others.
    field.on_key_down(move |e| with(id, |l| match e.keycode {
        anyui::KEY_LEFT => l.arrow(-1, 0),
        anyui::KEY_RIGHT => l.arrow(1, 0),
        _ => {}
    }));
    win.on_key_down(move |e| with(id, |l| match e.keycode {
        anyui::KEY_UP => l.arrow(0, -1),
        anyui::KEY_DOWN => l.arrow(0, 1),
        anyui::KEY_PAGE_UP => l.scroll_towards(l.scroll_to - l.frame.view.h, true),
        anyui::KEY_PAGE_DOWN => l.scroll_towards(l.scroll_to + l.frame.view.h, true),
        anyui::KEY_ESCAPE if !l.query.is_empty() => {
            anyui::Control::from_id(l.field).set_text("");
            l.search(&crate::app().catalog);
        }
        anyui::KEY_ESCAPE => l.cancel(),
        _ => {}
    }));
}

/// Bring a running program forward, or start it.
fn start(a: &mut DockApp, path: String) {
    if let Some(item) = a.items.iter().find(|i| i.bin_path == path && i.tid != 0) {
        crate::fan::focus(a, item.tid);
    } else if !a.items.iter().any(|i| i.bin_path == path && i.start.is_some()) {
        crate::launch_path(path);
    }
}

pub fn tick(now: u32, hz: u32) {
    let a = crate::app();
    let ms = |since: u32| now.wrapping_sub(since).saturating_mul(1000) / hz;
    if a.open_launcher_at.is_some_and(|since| ms(since) >= AFTER_MENU_MS) {
        a.open_launcher_at = None;
        open(a);
        return;
    }
    let selected = a.launcher.as_ref().and_then(|l| l.shown.get(l.selected?))
        .and_then(|i| a.catalog.apps.get(*i)).map(|app| app.path.clone());
    let changed = a.catalog.receive();
    let Some(l) = &mut a.launcher else {
        // Get ready before the first opening.
        let c = &mut a.catalog;
        if c.started == 0 {
            c.started = now.max(1);
        } else if c.scale == 0 && ms(c.started) >= PREPARE_AFTER_MS {
            c.refresh();
        }
        return;
    };
    if l.target != 0 && a.catalog.complete() && ms(a.catalog.looked) >= LOOK_AGAIN_MS {
        a.catalog.refresh();
    }
    if changed {
        let before = core::mem::take(&mut l.shown).len();
        l.fill(&a.catalog);
        if l.shown.len() != before { l.pressed = None; }
        // The same program stays selected at its new place.
        l.selected = selected.and_then(|path| l.shown.iter().position(|i| a.catalog.apps[*i].path == path))
            .or((!l.query.trim().is_empty() && !l.shown.is_empty()).then_some(0));
        l.dirty = true;
    }
    if let Some((_, front)) = l.front.as_ref().and_then(Request::poll) {
        l.front = None;
        l.front_owner = front;
    }
    if let Some(path) = l.chosen.take() {
        l.give_back = false;
        l.fold_away();
        start(a, path);
        crate::ensure_fast_timer();
        return;
    }
    let animations = anyui::theme::animations_enabled();
    let moving = l.progress != l.target;
    if moving {
        let duration = if !animations { 0 } else if l.target == 0 { CLOSE_MS } else { OPEN_MS };
        let before = l.progress;
        l.progress = motion::ease(l.from, l.target, ms(l.since), duration);
        if l.target != 0 && before < TYPE_FROM && l.progress >= TYPE_FROM {
            let field = anyui::Control::from_id(l.field);
            field.set_visible(true);
            field.focus();
        }
    }
    if l.target == 0 && l.progress == 0 {
        let front = if l.give_back { l.front_owner } else { 0 };
        dismiss(a);
        if front != 0 { crate::fan::focus(a, front); }
        return;
    }
    if l.scroll != l.scroll_to {
        l.scroll = motion::ease(l.scroll_from, l.scroll_to, ms(l.scroll_since), if animations { SCROLL_MS } else { 0 });
        l.dirty = true;
        if l.wheeled && l.inside {
            let cell = l.cell_at(l.pointer.0, l.pointer.1).or(l.selected.filter(|_| !l.query.is_empty()));
            l.select(cell);
        }
        l.wheeled &= l.scroll != l.scroll_to;
    }
    if l.light != is_light() {
        l.light = is_light();
        anyui::Control::from_id(l.field).set_text_color(tooltip_text());
        l.dirty = true;
    }
    if l.dirty {
        l.dirty = false;
        draw(l, &a.catalog);
    } else if !moving {
        return;
    }
    if l.progress == 1000 {
        l.canvas.copy_pixels_from(&l.fb.pixels);
    } else {
        // It comes from the Dock and returns to it.
        let away = RISE * (1000 - l.progress) / 1000;
        let (dx, dy) = match geometry().position {
            POS_BOTTOM => (0, away),
            POS_LEFT => (-away, 0),
            _ => (away, 0),
        };
        l.canvas.copy_pixels_from(&l.fb.moved(dx, dy, l.progress));
    }
}

/// Is this press on the launcher icon the one that closes it?
pub fn belongs_to(a: &DockApp, index: usize) -> bool {
    a.launcher.is_some() && a.items.get(index).is_some_and(is_launcher)
}

fn faint(share: u32) -> u32 {
    (if is_light() { 0x000000 } else { 0xFFFFFF }) | share << 24
}

fn width(text: &str) -> i32 {
    anyos_std::ui::window::font_measure(FONT_ID, FONT_SIZE, text).0 as i32
}

fn text_dim() -> u32 { faint(if is_light() { 0x8C } else { 0x99 }) }

fn draw_list(l: &mut Launcher, catalog: &Catalog) {
    let Launcher { list, page, shown, titles, selected, pressed, scroll, .. } = l;
    list.clear();
    let (scroll, height) = (*scroll, list.height as i32);
    for (title, y) in titles.iter().zip(&page.headers).filter_map(|(t, y)| Some((t, (*y)?))) {
        let y = y - scroll;
        if y + HEADER_H <= 0 || y >= height { continue; }
        list.draw_text_sized(PAD + 10, y + 14, title, 13, text_dim());
    }
    for (i, (c, index)) in page.cells.iter().zip(shown.iter()).enumerate() {
        let y = c.y - scroll;
        if y + c.h <= 0 || y >= height { continue; }
        let app = &catalog.apps[*index];
        if *selected == Some(i) {
            list.fill_rounded_rect(c.x + 4, y + 2, c.w as u32 - 8, c.h as u32 - 4, 14, faint(if is_light() { 0x14 } else { 0x1F }));
        }
        let (x, top) = (c.x + (c.w - ICON) / 2, y + 10);
        match &app.icon {
            Some(icon) => {
                let tone = if *pressed == Some(i) { Tone::Pressed } else { Tone::Normal };
                list.blit_icon(icon, x, top, ICON as u32, tone);
            }
            None => list.fill_rounded_rect(x + 3, top + 3, ICON as u32 - 6, ICON as u32 - 6, 14, faint(0x18)),
        }
        for (line, row) in [Some(&app.label.0), app.label.1.as_ref()].into_iter().flatten().zip(0..) {
            list.draw_text(c.x + (c.w - width(line)) / 2, top + ICON + 7 + row * LINE, line, tooltip_text());
        }
    }
}

fn draw(l: &mut Launcher, catalog: &Catalog) {
    draw_list(l, catalog);
    let (panel, search, view, thumb) = (l.frame.panel, l.frame.search, l.view(), l.thumb());
    let (left, top) = margins(panel, MARGIN);
    let (ox, oy) = (left - panel.x, top - panel.y);
    let fb = &mut l.fb;
    fb.clear();
    let pointer = l.frame.pointer.map(|at| Pointer { edge: dock_edge(), at });
    // No shadow: the desktop would blur what is behind it as well.
    fb.panel(left, top, panel.w as u32, panel.h as u32, RADIUS,
        &Panel { fill: (tooltip_bg() & 0x00FFFFFF) | 0xB8000000, shadow: 0, pointer, ..tooltip_panel() });

    let (sx, sy) = (search.x + ox, search.y + oy);
    fb.fill_rounded_rect(sx, sy, search.w as u32, search.h as u32, 12, faint(if is_light() { 0x10 } else { 0x1A }));
    let size = fb.device(GLYPH as u32);
    if let Some(glyph) = anyui::Icon::system("search", anyui::IconType::Outline, text_dim() | 0xFF000000, size) {
        let icon = Icon { width: glyph.width, height: glyph.height, pixels: glyph.pixels };
        fb.draw_picture(&icon, sx + 12, sy + (search.h - GLYPH) / 2, GLYPH as u32, GLYPH as u32, 0);
    }
    if l.query.is_empty() {
        let hint = t("Search apps");
        let (_, th) = anyos_std::ui::window::font_measure(FONT_ID, SEARCH_FONT, hint);
        fb.draw_text_sized(sx + TEXT_X, sy + (search.h - th as i32) / 2, hint, SEARCH_FONT, text_dim());
    }
    if l.empty {
        let text = t("No apps found");
        let (tw, _) = anyos_std::ui::window::font_measure(FONT_ID, 14, text);
        fb.draw_text_sized(view.x + (view.w - tw as i32) / 2, view.y + view.h * 2 / 5, text, 14, text_dim());
    }
    // Programs fade out below the search field and at the lower corners.
    let soft = |hidden: i32| hidden.clamp(0, 16);
    let left = (l.page.height - view.h - l.scroll).max(0);
    fb.overlay(&l.list, view.x, view.y, soft(l.scroll), soft(left));
    if let Some(r) = thumb.filter(|_| l.inside || l.grabbed.is_some() || l.scroll != l.scroll_to) {
        fb.fill_rounded_rect(r.x, r.y, r.w as u32, r.h as u32, 2, faint(if l.grabbed.is_some() { 0x90 } else { 0x55 }));
    }
}
