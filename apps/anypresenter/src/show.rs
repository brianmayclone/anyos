// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The show: one slide after the other, as large as the display.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use anyos_std::i18n::t;
use libanyui_client as ui;
use libslides::play::Script;
use libslides::{change, Desk, Transition};
use libtypeset::slides::Slides;

use crate::pace::Pace;
use crate::play::Running;
use crate::speaker::Speaker;
use crate::{app, changed, paint};

/// The pointer goes away after this time without a move.
const IDLE: u32 = 2500;
const BLACK: u32 = 0xFF00_0000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// A place in the order of the show.
    Slide(usize),
    Even(u32),
    /// After the last slide.
    End,
}

/// A slide that is coming in.
struct Coming {
    how: Transition,
    /// The display before it.
    before: Vec<u32>,
    after: Vec<u32>,
    pace: Pace,
}

pub struct Show {
    /// Has the keys and fills the first display.
    win: ui::Window,
    /// The second display, for the audience.
    stage: Option<ui::Window>,
    speaker: Option<Speaker>,
    canvas: ui::Canvas,
    /// Places of the slides that are not skipped.
    order: Vec<usize>,
    at: usize,
    seen: Seen,
    drawn: Option<(Seen, usize, (usize, usize))>,
    /// The display as it is now.
    frame: Vec<u32>,
    coming: Option<Coming>,
    /// The next slide comes in with its effect. Going back never does.
    forward: bool,
    /// Since when this slide is seen completely.
    rests: u32,
    /// Pictures of this slide and its neighbours, with the clicks that are over on them.
    ready: BTreeMap<(usize, usize), (usize, usize, Vec<u32>)>,
    /// Clicks that are over on this slide.
    clicks: usize,
    running: Option<Running>,
    size: (usize, usize),
    /// The place whose notes the speaker sees.
    told: Option<usize>,
    /// Digits of the number of a slide.
    number: usize,
    moved: (i32, i32, u32),
    pointer: bool,
    /// It ends with the next tick, never inside of an event of its own window.
    over: bool,
}

/// A window for the audience beside the display of the speaker. It never gets the keys,
/// as another active window ends full screen. None if the system refuses one so large.
fn stage(screen: &ui::Screen) -> Option<(ui::Window, u32, u32)> {
    // Windows are measured with the scale of the first display, screens in their own pixels.
    let (pixels, points) = (ui::Screen::primary()?.width.max(1) as u64, ui::screen_size().0 as u64);
    let scaled = |v: u32| (v as u64 * points).div_ceil(pixels) as u32;
    let (w, h) = (scaled(screen.width), scaled(screen.height));
    let flags = ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_ACTIVATE | ui::WIN_FLAG_NO_FOCUS_ON_CLICK | ui::WIN_FLAG_SKIP_TASKBAR;
    let win = ui::Window::new_with_flags(crate::NAME, scaled(screen.virtual_x.max(0) as u32) as i32, scaled(screen.virtual_y.max(0) as u32) as i32, w, h, flags);
    if ui::Widget::id(&win) == 0 {
        return None;
    }
    win.set_color(BLACK);
    Some((win, w, h))
}

/// Shows the slides from this one on. With a second display the first one is for the
/// speaker, otherwise only if `practice` asks for it.
pub fn begin(from: usize, practice: bool) {
    let a = app();
    if a.show.is_some() {
        return;
    }
    a.inspector.finish();
    a.desk.choose(Vec::new());
    let order: Vec<usize> = a.desk.deck().slides.iter().enumerate().filter(|(_, s)| !s.hidden).map(|(n, _)| n).collect();
    if order.is_empty() {
        return crate::dialogs::complain(t("All slides are skipped. Show at least one again first."));
    }
    let at = order.iter().position(|n| *n >= from).unwrap_or(order.len() - 1);
    let (w, h) = ui::screen_size();
    let second = ui::Screen::list().into_iter().find(|s| !s.primary);
    let stage = second.as_ref().and_then(stage);
    let win = ui::Window::new_with_flags(crate::NAME, 0, 0, w, h, ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE);
    win.set_color(BLACK);
    let deck = a.desk.deck();
    let speaker = (practice || stage.is_some()).then(|| Speaker::new(&win, (w, h), (deck.width, deck.height)));
    let canvas = match (&stage, &speaker) {
        (None, Some(speaker)) => speaker.now,
        _ => {
            let (to, w, h) = stage.as_ref().map_or((&win, w, h), |(stage, w, h)| (stage, *w, *h));
            let canvas = ui::Canvas::new(w, h);
            canvas.set_dock(ui::DOCK_FILL);
            canvas.set_interactive(true);
            to.add(&canvas);
            canvas
        }
    };
    let stage = stage.map(|(stage, ..)| stage);
    win.on_key_down(|e| key(e));
    canvas.on_mouse_down(|_, _, button| click(button));
    // The speaker can click the smaller picture as well.
    if let Some(speaker) = speaker.as_ref().filter(|_| stage.is_some()) {
        speaker.now.on_mouse_down(|_, _, button| click(button));
    }
    canvas.on_mouse_move(|x, y| with(|show| {
        if (x, y) != (show.moved.0, show.moved.1) {
            let first = show.moved.2 == 0;
            show.moved = (x, y, anyos_std::sys::uptime_ms().max(1));
            // The window opens under the pointer, which is no move.
            if !first && !show.pointer {
                show.pointer = true;
                show.win.set_cursor_visible(true);
            }
        }
    }));
    canvas.on_wheel(|delta| with(|show| show.go(if delta > 0 { -1 } else { 1 })));
    // The system can end full screen by itself.
    win.on_fullscreen_exit(|_| with(|show| show.over = true));
    win.on_close_request(|_| with(|show| show.over = true));
    win.enter_fullscreen_with_escape();
    // Without the pointer, the mouse still has to reach the slide.
    if speaker.is_none() {
        win.use_software_cursor();
    }
    speaker.as_ref().map_or(canvas, |s| s.now).focus();
    a.show = Some(Show {
        win, stage, speaker, canvas, order, at, seen: Seen::Slide(at), drawn: None, ready: BTreeMap::new(),
        clicks: 0, running: None, told: None,
        frame: Vec::new(), coming: None, forward: false, rests: 0, size: (0, 0), number: 0,
        moved: (0, 0, 0), pointer: false, over: false,
    });
}

fn click(button: u32) {
    with(|show| match button {
        2 => show.go(-1),
        // Shapes still come with a click if the slide itself goes on by time only.
        _ => if !show.proceed() && show.how().is_none_or(|how| how.on_click) {
            show.turn(1);
        },
    });
}

fn with(change: impl FnOnce(&mut Show)) {
    if let Some(show) = &mut app().show {
        change(show);
    }
}

/// Draws what is new, and goes back to the editor after the end.
pub fn tick() {
    let a = app();
    match &mut a.show {
        Some(show) if !show.over => show.tick(&a.desk, &mut a.supply),
        _ => end(),
    }
}

/// The editor shows the slide that was seen last.
fn end() {
    let a = app();
    let Some(show) = a.show.take() else { return };
    a.desk.go_to(show.order[show.at]);
    show.win.set_cursor_visible(true);
    show.win.exit_fullscreen();
    show.win.destroy();
    if let Some(stage) = &show.stage {
        stage.destroy();
    }
    a.list.choose(Vec::new());
    changed();
    a.focus();
}

fn key(e: &ui::KeyEvent) {
    let letter = char::from_u32(e.char_code).unwrap_or(' ').to_ascii_lowercase();
    let Some(show) = &mut app().show else { return };
    if let Some(digit) = letter.to_digit(10) {
        show.number = (show.number * 10 + digit as usize).min(99_999);
        return;
    }
    let number = core::mem::take(&mut show.number);
    match (e.keycode, letter) {
        (ui::KEY_ESCAPE, _) => show.over = true,
        (ui::KEY_ENTER, _) if number > 0 => {
            // Skipped slides can be reached with their number only through the next one.
            let place = show.order.iter().position(|n| *n + 1 >= number).unwrap_or(show.order.len() - 1);
            show.turn_to(place);
        }
        (ui::KEY_RIGHT | ui::KEY_DOWN | ui::KEY_PAGE_DOWN | ui::KEY_ENTER | ui::KEY_SPACE, _) | (_, 'n') => show.go(1),
        (ui::KEY_LEFT | ui::KEY_UP | ui::KEY_PAGE_UP | ui::KEY_BACKSPACE, _) | (_, 'p') => show.go(-1),
        (ui::KEY_HOME, _) => show.turn_to(0),
        (ui::KEY_END, _) => show.turn_to(show.order.len() - 1),
        (_, 'b' | '.') => show.blank(BLACK),
        (_, 'w' | ',') => show.blank(0xFFFF_FFFF),
        _ if e.char_code == ' ' as u32 => show.go(1),
        _ => {}
    }
}

impl Show {
    /// How the slide that is seen came in, and when it goes on.
    fn how(&self) -> Option<Transition> {
        let Seen::Slide(at) = self.seen else { return None };
        Some(app().desk.deck().slides.get(self.order[at])?.change)
    }

    fn turn_to(&mut self, at: usize) {
        (self.forward, self.clicks, self.running) = (false, 0, None);
        self.at = at;
        self.seen = Seen::Slide(at);
    }

    /// The same key shows the slide again.
    fn blank(&mut self, colour: u32) {
        self.settle();
        self.seen = if self.seen == Seen::Even(colour) { Seen::Slide(self.at) } else { Seen::Even(colour) };
    }

    /// The slide as it was before something else was seen.
    fn resume(&mut self) {
        self.seen = Seen::Slide(self.at);
    }

    /// What moves is at its end at once.
    fn settle(&mut self) {
        if let Some(running) = self.running.take() {
            running.pace.report(self.size);
            self.clicks += 1;
        }
    }

    fn script(&self, at: usize) -> Script {
        app().desk.deck().slides.get(self.order[at]).map(|s| Script::new(s)).unwrap_or_default()
    }

    /// Starts what comes after the next click. Says whether there is something.
    fn play(&mut self) -> bool {
        let a = app();
        let size = self.size;
        self.running = Running::new(a.desk.deck(), self.order[self.at], &self.script(self.at), self.clicks, &mut a.supply, size);
        self.running.is_some()
    }

    fn back(&mut self, at: usize) {
        // Builds that start by themselves belong to the slide.
        let first = self.script(at).by_itself as usize;
        // What moves now has not been seen yet.
        if self.running.take().is_some() && self.clicks >= first {
            self.drawn = None;
            return;
        }
        if self.clicks > first {
            self.clicks -= 1;
        } else if at > 0 {
            self.turn_to(at - 1);
            self.clicks = self.script(at - 1).clicks.len();
        }
    }

    fn go(&mut self, by: i32) {
        if by < 0 || !self.proceed() {
            self.turn(by);
        }
    }

    /// Goes on within the slide that is seen. Says whether there was something.
    fn proceed(&mut self) -> bool {
        // The first key ends a movement, the slide itself is not left out.
        if self.coming.is_some() {
            self.arrive();
        } else if self.running.is_some() {
            self.settle();
        } else {
            return self.seen == Seen::Slide(self.at) && self.play();
        }
        true
    }

    fn turn(&mut self, by: i32) {
        match self.seen {
            Seen::Even(_) => self.resume(),
            Seen::End if by > 0 => self.over = true,
            Seen::End => self.resume(),
            Seen::Slide(at) if by < 0 => self.back(at),
            Seen::Slide(at) if at + 1 < self.order.len() => self.turn_on(at + 1),
            Seen::Slide(_) if app().desk.deck().repeat => self.turn_on(0),
            Seen::Slide(_) => self.seen = Seen::End,
        }
    }

    fn turn_on(&mut self, at: usize) {
        self.turn_to(at);
        self.forward = true;
    }

    /// Brings the frame to the audience and to the speaker.
    fn put(&self) {
        self.canvas.copy_pixels_from(&self.frame);
        if let (Some(speaker), true) = (&self.speaker, self.stage.is_some()) {
            speaker.mirror(&self.frame, self.size);
        }
    }

    /// Shows the slide that is coming in at once.
    fn arrive(&mut self) {
        if let Some(coming) = self.coming.take() {
            coming.pace.report(self.size);
            self.frame = coming.after;
            self.put();
            self.rests = anyos_std::sys::uptime_ms();
        }
    }

    /// The next picture of a movement.
    fn advance(&mut self) {
        let Some(coming) = &mut self.coming else { return };
        let step = change::step(coming.pace.passed(), coming.how.time);
        if step == change::WHOLE {
            return self.arrive();
        }
        change::mix(coming.how.effect, step, &coming.before, &coming.after, &mut self.frame, self.size.0);
        self.put();
        if let Some(coming) = &mut self.coming {
            coming.pace.shown();
        }
    }

    fn tick(&mut self, desk: &Desk, supply: &mut Slides) {
        if let Some(speaker) = &mut self.speaker {
            speaker.tick();
        }
        if self.pointer && self.speaker.is_none() && anyos_std::sys::uptime_ms().wrapping_sub(self.moved.2) > IDLE {
            self.pointer = false;
            self.win.use_software_cursor();
        }
        let size = (self.canvas.get_stride() as usize, self.canvas.get_height() as usize);
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        if size != self.size {
            self.size = size;
            self.ready.clear();
        }
        if self.drawn != Some((self.seen, self.clicks, size)) {
            self.running = None;
            // Before the next one is made, however fast somebody turns the slides.
            self.tidy();
            if let Seen::Slide(at) = self.seen {
                self.make((at, self.clicks), desk, supply);
            }
            self.drawn = Some((self.seen, self.clicks, size));
            self.present();
            if let Some(speaker) = self.speaker.as_ref().filter(|_| self.told != Some(self.at)) {
                let next = self.order.get(self.at + 1).or(self.order.first().filter(|_| desk.deck().repeat));
                speaker.turn(desk, self.order[self.at], next.copied(), supply);
                self.told = Some(self.at);
            }
            return;
        }
        if self.coming.is_some() {
            return self.advance();
        }
        if self.running.is_some() {
            return self.move_shapes();
        }
        if self.seen != Seen::Slide(self.at) {
            return;
        }
        let script = self.script(self.at);
        if self.clicks == 0 && script.by_itself && self.play() {
            return;
        }
        // Nothing to do: the neighbours are made, so that they come at once.
        let (at, last) = (self.at, self.order.len() - 1);
        self.tidy();
        let before = at.saturating_sub(1);
        let before = (before, if at > 0 { self.script(before).clicks.len() } else { self.clicks });
        for near in [if at < last { (at + 1, 0) } else { (at, self.clicks) }, before] {
            if self.make(near, desk, supply) {
                return;
            }
        }
        let after = self.how().and_then(|how| how.after);
        if after.is_some_and(|after| anyos_std::sys::uptime_ms().wrapping_sub(self.rests) >= after) {
            self.go(1);
        }
    }

    /// Only this slide and its neighbours stay, pictures of a whole display are large.
    fn tidy(&mut self) {
        let at = self.at;
        let clicks = self.clicks;
        self.ready.retain(|(n, c), _| n.abs_diff(at) == 1 || *n == at && *c == clicks);
    }

    /// Says whether there was something to make.
    fn make(&mut self, (at, clicks): (usize, usize), desk: &Desk, supply: &mut Slides) -> bool {
        if self.ready.contains_key(&(at, clicks)) {
            return false;
        }
        let script = self.script(at);
        let picture = paint::fitted(desk.deck(), self.order[at], supply, self.size.0, self.size.1, false, &|id| script.hides(id, clicks));
        self.ready.insert((at, clicks), picture);
        true
    }

    fn move_shapes(&mut self) {
        let script = self.script(self.at);
        let (w, h) = self.size;
        let Some(running) = &mut self.running else { return };
        if !running.advance(&script) {
            // The slide itself follows with the next tick.
            return self.settle();
        }
        let (pw, ph) = running.size();
        libpages::pixels::copy(&mut self.frame, (w, h), &running.picture, pw, ph, (w - pw) as i32 / 2, (h - ph) as i32 / 2);
        self.put();
        if let Some(running) = &mut self.running {
            running.pace.shown();
        }
    }

    fn present(&mut self) {
        let (w, h) = self.size;
        let ground = if let Seen::Even(colour) = self.seen { colour } else { BLACK };
        let mut frame = alloc::vec![ground; w * h];
        if let Seen::Slide(at) = self.seen {
            if let Some((pw, ph, pixels)) = self.ready.get(&(at, self.clicks)) {
                libpages::pixels::copy(&mut frame, (w, h), pixels, *pw, *ph, (w - pw) as i32 / 2, (h - ph) as i32 / 2);
            }
        }
        let now = anyos_std::sys::uptime_ms();
        // A change that is not over yet starts from what is seen of it.
        self.coming = None;
        let forward = core::mem::take(&mut self.forward);
        let how = self.how().filter(|how| forward && how.effect != libslides::Effect::None && how.time > 0);
        if let Some(how) = how.filter(|_| self.frame.len() == frame.len()) {
            self.coming = Some(Coming { how, before: self.frame.clone(), after: frame, pace: Pace::default() });
            return;
        }
        self.frame = frame;
        self.put();
        self.rests = now;
        if self.seen == Seen::End {
            let text = t("End of the show. Click to leave it.");
            let wide = ui::measure_text(text, 0, 16).0 as i32;
            self.canvas.draw_text((w as i32 - wide) / 2, 24, 0xFFB0_B0B0, 0, 16, text);
        }
    }
}
