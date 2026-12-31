//! From the mouse and the keys to the document, and back into the window.
use crate::contract::{Arrange, EditKind, Key, Paged, Pointer, PointerKind, Question, Reaction};
use crate::PageView;
use alloc::string::String;
use libanyui_client as ui;
use ui::Widget;

/// How the events of the window find the view and its document.
#[derive(Clone, Copy)]
pub struct Host {
    /// Nothing without an open document.
    pub get: fn() -> Option<(&'static mut PageView, &'static mut dyn Paged)>,
    /// For menus, inspector, status bar and links, after every event that
    /// the document used. The view has done its part before.
    pub after: fn(&Reaction),
    /// The window that a question belongs to.
    pub window: fn() -> &'static ui::Window,
    /// Milliseconds.
    pub clock: fn() -> u32,
}

/// The button of the mouse and the last click.
#[derive(Default)]
pub(crate) struct Press {
    pub down: bool,
    page: usize,
    button: u32,
    at: (i32, i32),
    time: u32,
    count: u32,
}

/// A click soon after another one, at the same place.
const DOUBLE: u32 = 450;

impl Host {
    /// Connects mouse and scrolling. Call it once after both exist.
    pub fn connect(self, view: &mut PageView) {
        view.host = Some(self);
        view.main.canvas.on_mouse_down(move |x, y, button| self.down(x, y, button));
        view.main.canvas.on_mouse_move(move |x, y| self.moved(x, y));
        view.main.canvas.on_mouse_up(move |x, y, _| self.up(x, y));
        view.main.scroll.on_scroll(move |_| {
            if let Some((view, _)) = (self.get)() {
                if view.main.stick() {
                    view.redraw_pages();
                }
            }
        });
        crate::thumbs::connect(self, view);
    }

    /// Takes over what a document wants from the window.
    pub fn react(self, what: Reaction) {
        let Some((view, of)) = (self.get)() else { return };
        view.react(of, &what);
        if let Some(question) = what.ask.clone() {
            self.ask(question);
        }
        self.tell();
        if what.used {
            (self.after)(&what);
        }
    }
    fn tell(self) {
        if let Some(text) = (self.get)().and_then(|(_, of)| of.notice()) {
            ui::MessageBox::show(ui::MessageBoxType::Warning, &text, None);
        }
    }
    fn ask(self, q: Question) {
        let Some((view, _)) = (self.get)() else { return };
        view.asking = true;
        ui::MessageBox::question((self.window)(), &q.title, &q.question, &q.detail, &q.action, q.lost, move |yes| {
            let Some((view, of)) = (self.get)() else { return };
            view.asking = false;
            let next = of.answer(yes);
            self.react(next.and(Reaction::subject()));
        });
    }

    /// Ends an open input before a command. False: a question is open now and
    /// the command must not go on.
    pub fn finish(self) -> bool {
        let Some((view, of)) = (self.get)() else { return true };
        let open = view.has_field();
        match view.finish(of) {
            Ok(()) => {
                self.tell();
                if open {
                    self.react(Reaction::subject());
                }
                true
            }
            Err(question) => {
                if let Some(question) = question {
                    self.ask(question);
                }
                false
            }
        }
    }
    /// Changes the order of the pages, after an open input has ended.
    pub fn arrange(self, change: Arrange) {
        if self.finish() {
            if let Some((_, of)) = (self.get)().filter(|(_, of)| of.can_arrange()) {
                let done = of.arrange(change);
                self.react(done);
            }
        }
    }

    /// Says whether the document used the key. In an open field only Escape
    /// means something here, the field does not get it itself.
    pub fn key(self, e: &ui::KeyEvent) -> bool {
        let Some((view, of)) = (self.get)() else { return false };
        if view.has_field() && e.keycode == ui::KEY_ESCAPE {
            self.finish();
            return true;
        }
        if view.has_field() || view.asking {
            return false;
        }
        let letter = char::from_u32(e.char_code).filter(|c| !c.is_control());
        let done = of.key(Key { code: e.keycode, letter, shift: e.shift(), ctrl: e.ctrl(), alt: e.alt() });
        let used = done.used;
        self.react(done);
        used
    }

    /// Call it with every tick of the program.
    pub fn tick(self) -> crate::News {
        let Some((view, of)) = (self.get)() else { return Default::default() };
        let news = view.tick(of, (self.clock)());
        if view.field.as_ref().is_some_and(|f| f.done) {
            self.finish();
        }
        news
    }

    pub(crate) fn written(self, text: String) {
        let Some((view, of)) = (self.get)() else { return };
        let Some(field) = &mut view.field else { return };
        field.edit.text = text;
        if field.edit.kind == EditKind::Line && field.edit.text.contains('\n') {
            field.edit.text.retain(|c| c != '\n');
            field.done = true;
        }
        let done = of.edited(&field.edit.text);
        self.react(done);
    }
    pub(crate) fn chosen(self, index: usize) {
        let Some((view, of)) = (self.get)() else { return };
        let Some(field) = &mut view.field else { return };
        let EditKind::Choice(options) = &field.edit.kind else { return };
        let Some(text) = options.get(index).cloned() else { return };
        field.edit.text = text;
        field.done = true;
        let done = of.edited(&field.edit.text);
        self.react(done);
    }

    fn down(self, x: i32, y: i32, button: u32) {
        // Bigger numbers are the wheel.
        if !(1..=2).contains(&button.max(1)) {
            return;
        }
        let button = button.max(1);
        let Some((view, _)) = (self.get)() else { return };
        if view.asking || view.has_field() && !self.finish() {
            return;
        }
        view.main.canvas.focus();
        let Some((page, _)) = view.place(x, y) else { return };
        let (now, p) = ((self.clock)(), &mut view.press);
        let same = now.wrapping_sub(p.time) < DOUBLE && (x - p.at.0).abs() < 5 && (y - p.at.1).abs() < 5 && p.button == button && p.count < 3;
        let count = if same { p.count + 1 } else { 1 };
        *p = Press { down: true, page, button, at: (x, y), time: now, count };
        self.pointer(match count {
            1 => PointerKind::Down,
            2 => PointerKind::Double,
            _ => PointerKind::Triple,
        }, x, y);
    }
    fn moved(self, x: i32, y: i32) {
        let Some((view, _)) = (self.get)() else { return };
        if view.asking {
            return;
        }
        // At the edge more of the pages comes into view.
        if view.press.down {
            let (h, (ox, oy)) = (view.main.seen.1 as i32, view.main.offset());
            if y < 0 || y > h {
                view.main.scroll_to(ox, oy + if y < 0 { y.max(-40) } else { (y - h).min(40) });
                view.redraw_pages();
            }
        }
        self.pointer(PointerKind::Move, x, y);
    }
    fn up(self, x: i32, y: i32) {
        let Some((view, _)) = (self.get)() else { return };
        if core::mem::take(&mut view.press.down) {
            self.pointer(PointerKind::Up, x, y);
        }
    }
    fn pointer(self, kind: PointerKind, x: i32, y: i32) {
        let Some((view, of)) = (self.get)() else { return };
        let Some((over, over_at)) = view.place(x, y) else { return };
        let ends = kind == PointerKind::Up;
        let page = if view.press.down || ends { view.press.page } else { over };
        let Some(at) = view.on_page(page, x, y) else { return };
        let keys = ui::get_modifiers();
        let done = of.pointer(Pointer {
            kind, page, at, over, over_at, button: view.press.button, pressed: view.press.down,
            shift: keys & ui::MOD_SHIFT != 0, ctrl: keys & ui::MOD_CTRL != 0, alt: keys & ui::MOD_ALT != 0,
            reach: 1. / view.layout.scale.max(1e-6),
        });
        self.react(done);
    }
}
