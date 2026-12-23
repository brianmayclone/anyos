//! The cards of a grouped program: one per instance, with the title and a
//! small picture of its window. Lives in a window of its own above the Dock.
use alloc::string::String;
use alloc::vec::Vec;

use libanyui_client as anyui;
use anyui::Widget;

use crate::fan_layout::{arrange, margins, step, Anchor, Edge, Layout, Rect};
use crate::framebuffer::{Framebuffer, Panel, Pointer};
use crate::theme::*;
use crate::types::Icon;
use crate::window_previews::{Preview, Request};
use crate::{motion, DockApp};

const OPEN_MS: u32 = 220;
const CLOSE_MS: u32 = 160;
/// Without an answer the cards show the program icon instead.
const ANSWER_MS: u32 = 300;
/// A closing menu hands the focus back to the Dock and would fold new cards.
const AFTER_MENU_MS: u32 = 150;
const PICTURE: (u32, u32) = (144, 90);
const LABEL_MAX: u32 = 220;
/// Room for shadows and the frame of the selection.
const MARGIN: i32 = 28;
const RADIUS: i32 = 8;

/// Waiting for the titles, as they decide about the layout.
pub struct Pending { request: Option<Request>, owners: Vec<u32>, since: u32, keyboard: bool, delay: u32 }

struct Card { tid: u32, title: String, picture: Option<Icon> }

pub struct Fan {
    win: anyui::Window,
    canvas: anyui::Canvas,
    fb: Framebuffer,
    layout: Layout,
    /// Centre of the icon along the Dock.
    along: i32,
    cards: Vec<Card>,
    icon: Option<Icon>,
    selected: Option<usize>,
    pressed: Option<usize>,
    chosen: Option<u32>,
    /// Gets the keyboard back when nothing was chosen.
    front: u32,
    give_back: bool,
    dirty: bool,
    progress: i32,
    from: i32,
    target: i32,
    since: u32,
}

impl Fan {
    pub fn busy(&self) -> bool {
        self.dirty || self.chosen.is_some() || self.progress != self.target || self.target == 0
    }

    fn on_screen(&self, x: i32, y: i32) -> (i32, i32) {
        let b = self.layout.bounds;
        let (left, top) = margins(b, MARGIN);
        (x + b.x - left, y + b.y - top)
    }

    fn at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.on_screen(x, y);
        self.layout.slots.iter().position(|s| s.card.contains(x, y) || s.label.contains(x, y))
    }

    fn select(&mut self, card: Option<usize>) {
        self.dirty |= self.selected != card;
        self.selected = card;
    }

    fn cancel(&mut self) {
        self.give_back = true;
        self.fold();
    }

    fn fold(&mut self) {
        if self.target != 0 {
            self.from = self.progress;
            self.target = 0;
            self.since = anyos_std::sys::uptime();
        }
    }
}

fn owned_by(a: &DockApp, index: usize, tid: u32) -> bool {
    a.items.get(index).is_some_and(|i| i.owners().any(|t| t == tid))
}

/// True while the cards of this slot are open, closing or on their way.
pub fn belongs_to(a: &DockApp, index: usize) -> bool {
    a.fan.as_ref().is_some_and(|f| f.cards.iter().any(|c| owned_by(a, index, c.tid)))
        || a.fan_request.as_ref().is_some_and(|p| p.owners.iter().any(|t| owned_by(a, index, *t)))
}

pub fn open_after_menu(a: &mut DockApp, index: usize) {
    open(a, index);
    if let Some(p) = &mut a.fan_request { p.delay = AFTER_MENU_MS; }
}

pub fn open(a: &mut DockApp, index: usize) {
    dismiss(a);
    let Some(item) = a.items.get(index) else { return };
    let owners: Vec<u32> = item.owners().collect();
    let (w, h) = (a.fb.device(PICTURE.0), a.fb.device(PICTURE.1));
    a.fan_request = Some(Pending {
        request: Request::send(a.compositor_chan, &owners, w, h),
        owners,
        since: anyos_std::sys::uptime(),
        keyboard: a.kb_focus,
        delay: 0,
    });
    crate::ensure_fast_timer();
}

/// Fold the cards back and return to the window in front.
pub fn close(a: &mut DockApp) {
    a.fan_request = None;
    if let Some(fan) = &mut a.fan { fan.cancel(); }
    crate::ensure_fast_timer();
}

/// Remove the cards at once, for example when the screen changes.
pub fn dismiss(a: &mut DockApp) {
    a.fan_request = None;
    if let Some(fan) = a.fan.take() {
        fan.win.destroy();
        a.needs_redraw = true;
    }
}

/// An instance has ended. Its card must not lead to nowhere.
pub fn forget(a: &mut DockApp, tid: u32) {
    let shown = a.fan.as_ref().is_some_and(|f| f.cards.iter().any(|c| c.tid == tid));
    if shown || a.fan_request.as_ref().is_some_and(|p| p.owners.contains(&tid)) {
        close(a);
    }
}

pub fn shorten(text: &str, room: u32) -> String {
    let width = |t: &str| anyos_std::ui::window::font_measure(FONT_ID, FONT_SIZE, t).0;
    if width(text) <= room { return text.into(); }
    let mut kept = String::from(text);
    while kept.pop().is_some() {
        let short = alloc::format!("{}…", kept.trim_end());
        if width(&short) <= room { return short; }
    }
    kept
}

fn show(a: &mut DockApp, pending: Pending, (previews, front): (Vec<Preview>, u32)) {
    let Some(index) = a.items.iter().position(|i| i.owners().any(|t| t == pending.owners[0])) else { return };
    let item = &a.items[index];
    if !item.owners().eq(pending.owners.iter().copied()) { return; }
    let mut previews = previews.into_iter();
    let mut cards: Vec<Card> = pending.owners.iter().map(|tid| {
        let p = previews.next();
        let title = p.as_ref().map(|p| p.title.trim()).filter(|t| !t.is_empty())
            .unwrap_or(anyos_std::i18n::t(&item.name)).into();
        let picture = p.filter(|p| p.width > 0)
            .map(|p| Icon { width: p.width, height: p.height, pixels: p.pixels });
        Card { tid: *tid, title, picture }
    }).collect();

    let (along, inset) = crate::render::slot_centre(index, a.items.len(), a.screen_width, a.screen_height);
    let edge = crate::launcher::dock_edge();
    for card in &mut cards { card.title = shorten(&card.title, LABEL_MAX); }
    let widths: Vec<i32> = cards.iter().map(|c| {
        (anyos_std::ui::window::font_measure(FONT_ID, FONT_SIZE, &c.title).0 + 20) as i32
    }).collect();
    let layout = arrange(&widths, &Anchor { edge, along, inset }, (a.screen_width as i32, a.screen_height as i32));
    if layout.panel.is_some() {
        for (card, slot) in cards.iter_mut().zip(&layout.slots) {
            card.title = shorten(&card.title, (slot.label.w - 12).max(8) as u32);
        }
    }

    let b = layout.bounds;
    let (left, top) = margins(b, MARGIN);
    let (w, h) = ((left + b.w + MARGIN) as u32, (top + b.h + MARGIN) as u32);
    let win = anyui::Window::new_with_flags("Dock Windows", b.x - left, b.y - top, w, h,
        anyui::WIN_FLAG_BORDERLESS | anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_ALWAYS_ON_TOP
            | anyui::WIN_FLAG_SKIP_TASKBAR | anyui::WIN_FLAG_ALPHA_HIT_TEST);
    win.set_color(0);
    let canvas = anyui::Canvas::new(w, h);
    canvas.set_dock(anyui::DOCK_FILL);
    canvas.set_interactive(true);
    win.add(&canvas);
    let fb = Framebuffer::new(&canvas, w, h);
    listen(&win, &canvas);
    a.fan = Some(Fan {
        win, canvas, fb, layout, along, cards,
        icon: item.icon_hires.clone().or_else(|| item.icon.clone()),
        selected: pending.keyboard.then_some(0),
        pressed: None, chosen: None, front, give_back: false, dirty: true,
        progress: 0, from: 0, target: 1000, since: anyos_std::sys::uptime(),
    });
    a.needs_redraw = true;
}

/// Events of an older window can still arrive after the next one opened.
fn with(id: u32, act: impl FnOnce(&mut Fan)) {
    if let Some(fan) = crate::app().fan.as_mut().filter(|f| f.win.id() == id) {
        act(fan);
        crate::ensure_fast_timer();
    }
}

fn listen(win: &anyui::Window, canvas: &anyui::Canvas) {
    let id = win.id();
    canvas.on_mouse_move(move |x, y| with(id, |f| { let card = f.at(x, y); f.select(card) }));
    canvas.on_mouse_leave(move |_| with(id, |f| f.select(None)));
    canvas.on_mouse_down(move |x, y, button| with(id, |f| {
        // The shadow around the grid looks like outside.
        let (px, py) = f.on_screen(x, y);
        if f.layout.panel.is_some_and(|p| !p.contains(px, py)) { return f.cancel(); }
        if button == 1 {
            f.pressed = f.at(x, y);
            let card = f.pressed;
            f.select(card);
        }
    }));
    canvas.on_mouse_up(move |x, y, _| with(id, |f| {
        if let Some(card) = f.pressed.take() {
            if f.at(x, y) == Some(card) { f.chosen = f.cards.get(card).map(|c| c.tid); }
        }
    }));
    win.on_blur(move |_| with(id, Fan::fold));
    win.on_key_down(move |e| with(id, |f| {
        let (dx, dy) = match e.keycode {
            anyui::KEY_LEFT => (-1, 0),
            anyui::KEY_RIGHT => (1, 0),
            anyui::KEY_UP => (0, -1),
            anyui::KEY_DOWN => (0, 1),
            anyui::KEY_ENTER | anyui::KEY_SPACE => {
                f.chosen = f.selected.and_then(|i| f.cards.get(i)).map(|c| c.tid);
                return;
            }
            anyui::KEY_ESCAPE => return f.cancel(),
            _ => return,
        };
        let next = step(f.selected, f.cards.len(), &f.layout, dx, dy);
        f.select(next);
    }));
}

pub fn focus(a: &DockApp, tid: u32) {
    anyos_std::ipc::evt_chan_emit(a.compositor_chan, &[0x100A, tid, 0, 0, 0]); // CMD_FOCUS_BY_TID
}

pub fn tick(now: u32, hz: u32) {
    let a = crate::app();
    let ms = |since: u32| now.wrapping_sub(since).saturating_mul(1000) / hz;
    if let Some(p) = &a.fan_request {
        let answer = p.request.as_ref().and_then(Request::poll);
        if ms(p.since) >= p.delay && (answer.is_some() || p.request.is_none() || ms(p.since) > ANSWER_MS) {
            // The cards start their own clock, which is ahead of this tick's.
            if let Some(p) = a.fan_request.take() { show(a, p, answer.unwrap_or_default()); }
            return;
        }
    }
    let Some(fan) = &mut a.fan else { return };
    if let Some(tid) = fan.chosen.take() {
        // The window comes forward while the cards fold back beneath the pointer.
        fan.give_back = false;
        fan.fold();
        focus(a, tid);
        crate::ensure_fast_timer();
        return;
    }
    if fan.progress != fan.target {
        let duration = if !anyui::theme::animations_enabled() { 0 } else if fan.target == 0 { CLOSE_MS } else { OPEN_MS };
        fan.progress = motion::ease(fan.from, fan.target, ms(fan.since), duration);
        fan.dirty = true;
    }
    if fan.target == 0 && fan.progress == 0 {
        let front = if fan.give_back { fan.front } else { 0 };
        dismiss(a);
        if front != 0 { focus(a, front); }
        return;
    }
    if fan.dirty {
        fan.dirty = false;
        draw(fan);
        fan.canvas.copy_pixels_from(&fan.fb.pixels);
    }
}

fn draw(fan: &mut Fan) {
    let Fan { fb, layout, along, cards, icon, selected, progress, .. } = fan;
    fb.clear();
    let (left, top) = margins(layout.bounds, MARGIN);
    let (ox, oy) = (left - layout.bounds.x, top - layout.bounds.y);
    let grid = layout.panel.is_some();
    if let Some(p) = layout.panel {
        let edge = crate::launcher::dock_edge();
        let (at, length) = if edge == Edge::Bottom { (*along - p.x, p.w) } else { (*along - p.y, p.h) };
        // Not where it would meet a rounded corner.
        let pointer = (46..=length - 46).contains(&at).then_some(Pointer { edge, at });
        fb.panel(p.x + ox, p.y + oy, p.w as u32, p.h as u32, 18, &Panel { spread: 16, pointer, ..tooltip_panel() });
    }
    // A fan unfolds from its lowest card, a grid only fades in.
    let first = layout.slots[0].card;
    let glide = |r: Rect| {
        let part = |from: i32, to: i32| if grid { to } else { from + (to - from) * *progress / 1000 };
        let dx = part(first.x - r.x, 0);
        let dy = part(first.y - r.y, 0);
        (dx + ox, dy + oy)
    };
    // The first card lies on top while they move.
    for (i, (slot, card)) in layout.slots.iter().zip(cards.iter()).enumerate().rev() {
        let (dx, dy) = glide(slot.card);
        let active = *selected == Some(i);
        let c = slot.card;
        let (w, h) = card.picture.as_ref().map_or((c.w, c.h), |p| {
            let (pw, ph) = (fb.logical(p.width) as i32, fb.logical(p.height) as i32);
            // The grid can use smaller cards than the picture was made for.
            if pw <= c.w && ph <= c.h { (pw, ph) }
            else if pw * c.h >= ph * c.w { (c.w, (ph * c.w / pw).max(1)) }
            else { ((pw * c.h / ph).max(1), c.h) }
        });
        let (x, y) = (c.x + dx + (c.w - w) / 2, c.y + dy + (c.h - h) / 2);
        if active {
            fb.fill_rounded_rect(x - 3, y - 3, w as u32 + 6, h as u32 + 6, RADIUS + 3, indicator_color());
        }
        let mut look = tooltip_panel();
        if !grid { look.spread = 12; }
        fb.panel(x, y, w as u32, h as u32, RADIUS, &look);
        if !active {
            // A dark window over a dark window still needs an edge.
            let line = if is_light() { 0x50000000 } else { 0x70FFFFFF };
            fb.fill_rounded_rect(x - 1, y - 1, w as u32 + 2, h as u32 + 2, RADIUS + 1, line);
        }
        if let Some(p) = &card.picture {
            fb.draw_picture(p, x, y, w as u32, h as u32, RADIUS);
        } else if let Some(icon) = icon {
            let size = h * 3 / 5;
            fb.blit_icon(icon, x + (w - size) / 2, y + (h - size) / 2, size as u32, crate::framebuffer::Tone::Normal);
        }

        let l = slot.label;
        let (tw, th) = anyos_std::ui::window::font_measure(FONT_ID, FONT_SIZE, &card.title);
        let (tw, th) = (tw as i32, th as i32);
        let (lx, ly) = (l.x + dx, l.y + dy);
        if !grid {
            let mut look = tooltip_panel();
            if active { look.fill = indicator_color(); }
            fb.panel(lx, ly, l.w as u32, l.h as u32, l.h / 2, &look);
        }
        let color = match (active && !grid, is_light()) {
            (true, true) => 0xFFFFFFFF,
            (true, false) => 0xFF1D1D1F,
            _ => tooltip_text(),
        };
        fb.draw_text(lx + (l.w - tw) / 2, ly + (l.h - th) / 2, &card.title, color);
    }
    fb.fade(*progress);
}
