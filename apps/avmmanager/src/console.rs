//! The running machine: its screen, or its text output for developers.
use crate::{app, clipboard::{self, Clipboard, Way}, look::*};
use anyos_std::{format, i18n::t, String, Vec};
use libanyui_client::{self as ui, theme::colors, Widget};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Started, but nothing to see yet.
    Waiting,
    Screen,
    Text,
}

pub struct Console {
    pub root: ui::View,
    pub backdrop: ui::View,
    pub screen: ui::Canvas,
    waiting: ui::Label,
    hint: ui::Label,
    hint_timer: u32,
    text: ui::View,
    pub output: ui::TextArea,
    entry: ui::View,
    pub input: ui::TextField,
    pub import: crate::import::Import,
    pub key_menu: ui::View,
    pub usb_anchor: ui::View,
    pub usb_menu: ui::ContextMenu,
    pub usb_choices: Vec<Option<crate::devices::Choice>>,
    /// Devices that this machine was to get
    pub lent: Vec<u32>,
    pub power_menu: ui::View,
    pub mode: Mode,
    pub viewing: bool,
    pub wheel_pending: bool,
    /// The mouse is over the picture of the guest.
    pub hovered: bool,
    /// Menus take the focus. The compositor then forgets a hidden pointer.
    pub focused: bool,
    /// The guest shows a pointer, so that of anyOS is hidden.
    pub pointer_hidden: bool,
    pub prefer_screen: bool,
    pub fullscreen: bool,
    /// The machine may use the clipboard of anyOS.
    pub shares_text: bool,
    /// Look at the clipboard as soon as the machine is in front.
    pub text_due: bool,
    /// The text that both sides have
    pub shared: String,
}

const LIGHT: u32 = 0xFFE6E6E8;
const BLACK: u32 = 0xFF000000;

impl Console {
    pub fn new(win: &ui::Window, parent: &ui::Container) -> Self {
        let root = page(parent);
        let backdrop = ui::View::new();
        backdrop.set_color(BLACK);
        backdrop.set_dock(ui::DOCK_FILL);
        let screen = ui::Canvas::new(640, 400);
        attach(&backdrop, &screen, 0, 0, 640, 400);
        let waiting = label(&backdrop, 0, 0, 400, "", 15, LIGHT);
        waiting.set_text_align(ui::TEXT_ALIGN_CENTER);
        let hint = label(&backdrop, 0, 0, 420, t("Alt + Enter leaves full screen"), 13, LIGHT);
        hint.set_text_align(ui::TEXT_ALIGN_CENTER);
        hint.set_color(0xC0202022);
        hint.set_padding(0, 5, 0, 0);
        hint.set_visible(false);
        root.add(&backdrop);
        crate::input::register(win, screen);

        let text = ui::View::new();
        text.set_dock(ui::DOCK_FILL);
        text.set_color(colors().window_bg);
        let entry = ui::View::new();
        entry.set_dock(ui::DOCK_BOTTOM);
        entry.set_size(400, 52);
        entry.set_color(colors().window_bg);
        entry.set_padding(20, 0, 20, 0);
        let send = ui::Button::new(t("Send"));
        send.set_dock(ui::DOCK_RIGHT);
        send.set_size(96, 30);
        send.set_margin(8, 11, 0, 11);
        send.on_click(|_| app().send());
        entry.add(&send);
        let input = ui::TextField::new();
        input.set_dock(ui::DOCK_FILL);
        input.set_margin(0, 11, 0, 11);
        input.set_max_length(232);
        input.set_font_size(13);
        input.set_placeholder(t("Type a command"));
        input.on_submit(|_| app().send());
        entry.add(&input);
        text.add(&entry);
        let output = ui::TextArea::new();
        output.set_dock(ui::DOCK_FILL);
        output.set_margin(20, 16, 20, 4);
        output.set_read_only(true);
        // Wraps long lines.
        output.set_state(3);
        output.set_font(2);
        output.set_font_size(13);
        text.add(&output);
        text.set_visible(false);
        root.add(&text);

        // The keyboard symbol opens a choice. It never sends keys by itself.
        let key_menu = ui::View::new();
        attach(&root, &key_menu, 0, 0, 1, 1);
        let mut keys = String::new();
        for &(name, _) in crate::shortcuts::SHORTCUTS {
            if !keys.is_empty() {
                keys.push('|');
            }
            keys.push_str(t(name));
        }
        let menu = ui::ContextMenu::new(&keys);
        menu.on_item_click(|e| app().guest_shortcut(e.index));
        key_menu.set_context_menu(&menu);
        let usb_anchor = ui::View::new();
        attach(&root, &usb_anchor, 0, 0, 1, 1);
        let usb_menu = ui::ContextMenu::new("");
        usb_menu.on_item_click(|e| app().select_usb(e.index));
        usb_anchor.set_context_menu(&usb_menu);
        let power_menu = ui::View::new();
        attach(&root, &power_menu, 0, 0, 1, 1);
        let menu = ui::ContextMenu::new(&format!("{}|{}", t("Shut down"), t("Turn off…")));
        menu.on_item_click(|e| app().power(e.index));
        power_menu.set_context_menu(&menu);
        Self {
            import: crate::import::Import::new(&root, screen),
            root,
            backdrop,
            screen,
            waiting,
            hint,
            hint_timer: 0,
            text,
            output,
            entry,
            input,
            key_menu,
            usb_anchor,
            usb_menu,
            usb_choices: Vec::new(),
            lent: Vec::new(),
            power_menu,
            mode: Mode::Text,
            viewing: false,
            wheel_pending: false,
            hovered: false,
            focused: true,
            pointer_hidden: false,
            prefer_screen: false,
            shares_text: false,
            text_due: false,
            shared: String::new(),
            fullscreen: false,
        }
    }

    pub fn show(&mut self, mode: Mode, running: bool) {
        self.mode = mode;
        self.viewing = mode == Mode::Screen;
        self.text_due = true;
        self.text.set_visible(mode == Mode::Text);
        self.entry.set_visible(running);
        self.backdrop.set_visible(mode != Mode::Text);
        self.screen.set_visible(mode == Mode::Screen);
        self.waiting.set_visible(mode == Mode::Waiting);
        match mode {
            Mode::Screen => self.screen.focus(),
            Mode::Text if running => self.input.focus(),
            _ => self.root.focus(),
        }
    }

    /// The guest takes part in the clipboard only while people work with it.
    pub fn share_text(&mut self, slot: &Clipboard) {
        let copied = slot.take(Way::FromGuest);
        if !self.shares_text || !self.viewing || !self.focused {
            return;
        }
        if let Some(text) = copied {
            ui::clipboard_set(&text);
            self.shared = text;
        }
        if !self.text_due {
            return;
        }
        let mut data = anyos_std::vec![0; clipboard::LIMIT + 1];
        let bytes = ui::clipboard_get(&mut data) as usize;
        let text = core::str::from_utf8(&data[..bytes]).unwrap_or("");
        // Nothing that the guest could take, or nothing new
        if text.is_empty() || bytes > clipboard::LIMIT || text == self.shared {
            self.text_due = false;
        } else if slot.put(Way::ToGuest, text) {
            self.shared = String::from(text);
            self.text_due = false;
        }
    }

    pub fn wait_for(&self, text: &str) {
        self.waiting.set_text(text);
    }

    pub fn resize(&self, (w, h): (u32, u32)) {
        let (w, h) = (w as i32, h as i32);
        self.waiting.set_position((w - 400) / 2, h / 2 - 14);
        self.hint.set_position((w - 420) / 2, 12);
        self.key_menu.set_position(w - 200, 0);
        self.usb_anchor.set_position(w - 320, 0);
        self.power_menu.set_position(w - 170, 0);
        self.import.center((w, h));
    }

    /// Explains for a few seconds how to get back to the window.
    pub fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.hint.set_visible(on);
        if self.hint_timer != 0 {
            ui::kill_timer(self.hint_timer);
            self.hint_timer = 0;
        }
        if on {
            self.hint_timer = ui::set_timer(4000, || {
                let console = &mut app().console;
                console.hint.set_visible(false);
                ui::kill_timer(core::mem::take(&mut console.hint_timer));
            });
        }
    }
}
