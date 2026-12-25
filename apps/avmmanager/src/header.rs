//! Commands in the menu of the window and, for a running machine, as symbols
//! in its title bar. The compositor draws both outside of the guest screen.
use crate::{app, console::Mode, App, Page, Task};
use anyos_std::{format, i18n::{t, tf}, String, Vec};
use libanyui_client::{self as ui, TitleAction as Action, Widget};

const ADD: u32 = 1;
const START: u32 = 2;
const TEST: u32 = 3;
const SETTINGS: u32 = 4;
const LIST: u32 = 5;
const SERIAL: u32 = 6;
const SCREEN: u32 = 7;
const KEYS: u32 = 8;
const STOP: u32 = 9;
const REMOVE: u32 = 10;
const IMPORT: u32 = 12;
const FULL: u32 = 13;
const GAMEPAD: u32 = 14;
const POWER: u32 = 15;
const SHUT_DOWN: u32 = 16;

pub fn menu(win: &ui::Window) {
    let mut menu = ui::MenuBarBuilder::new()
        .menu(t("Machine"))
        .item(ADD, t("New machine…"), 0)
        .separator()
        .item(START, t("Start or open"), 0)
        .item(SETTINGS, t("Settings…"), 0)
        .item(SHUT_DOWN, t("Shut down"), 0)
        .item(STOP, t("Turn off…"), 0)
        .item(REMOVE, t("Remove…"), 0)
        .separator()
        .item(TEST, t("Test hardware"), 0)
        .end_menu()
        .menu(t("View"))
        .item(FULL, t("Full screen"), 0)
        .item(SCREEN, t("Screen"), 0)
        .item(SERIAL, t("Text output"), 0)
        .item(LIST, t("Machines"), 0)
        .end_menu();
    ui::MenuBar::set(win.id(), menu.build()).on_item(|e| app().command(e.item_id));
}

impl App {
    /// Title and symbols of the current page.
    pub fn title(&self) {
        let mut actions = Vec::new();
        if self.page.get() != Page::Console {
            self.win.set_title("Anywhere Virtual Machine");
            self.win.set_title_actions(&actions);
            return;
        }
        let name = self.log_of.as_deref().unwrap_or(t("Hardware test"));
        actions.push(Action::new(LIST, "layout-sidebar", t("Show machines")));
        let guest = self.session.as_ref().filter(|s| s.task == Task::Guest);
        let Some(session) = guest else {
            self.win.set_title(&format!("{}  ·  {}", name, t("Text output")));
            self.win.set_title_actions(&actions);
            return;
        };
        self.win.set_title(name);
        if !session.stopping && session.display.as_ref().is_some_and(|d| d.ready()) {
            if self.console.viewing {
                if self.console.import.enabled {
                    actions.push(Action::new(IMPORT, "file-import", t("Pass on files")));
                }
                if self.console.prefer_screen {
                    actions.push(Action::new(GAMEPAD, "device-gamepad-2", t("USB gamepad")));
                }
                actions.push(Action::new(SERIAL, "terminal", t("Text output")));
                actions.push(Action::new(KEYS, "keyboard", t("Send keys")));
                actions.push(Action::new(FULL, "arrows-maximize", t("Full screen")));
            } else {
                actions.push(Action::new(SCREEN, "device-desktop", t("Screen")));
            }
        }
        let stop = Action::new(POWER, "power", t("Shut down or turn off"));
        actions.push(stop.enabled(!session.stopping));
        self.win.set_title_actions(&actions);
    }

    /// Asks before a running machine loses its power.
    pub fn request_stop(&mut self, close: bool) {
        let running = self.session.as_ref().filter(|s| s.task == Task::Guest);
        if running.is_some_and(|s| !s.stopping) {
            self.release_input();
            let name = self.running.as_deref().unwrap_or("");
            ui::MessageBox::confirm(
                &tf("Turn off \"{}\"?", &[&name]),
                t("Unsaved work in the machine is lost."),
                t("Turn off"),
                move || app().end(close),
            );
        } else if close {
            self.end(true);
        }
    }

    /// Choice in the menu below the power symbol.
    pub fn power(&mut self, index: u32) {
        match index {
            0 => self.shut_down(),
            _ => self.request_stop(false),
        }
    }

    /// Presses the power button of the machine. Its system decides when it
    /// turns off, and may ask the user before.
    fn shut_down(&mut self) {
        if let Some(session) = self.session.as_ref() {
            let _ = session.send(&[libavm::POWER_BUTTON]);
        }
    }

    fn gamepad_menu(&mut self) {
        self.release_input();
        let Some(display) = self.session.as_ref().and_then(|s| s.display.as_ref()) else {
            return;
        };
        let active = display.gamepad();
        let options = &mut self.console.pad_choices;
        options.clear();
        let mut labels = String::new();
        if active != 0 && active != u32::MAX {
            options.push(0);
            labels.push_str(t("Disconnect USB gamepad"));
        } else {
            if active == u32::MAX {
                labels.push_str("\u{1d}");
                labels.push_str(t("Gamepad unavailable"));
                labels.push('|');
                options.push(u32::MAX);
            }
            let mut candidates = [libavm::gamepad::Candidate::default(); 8];
            let n = libavm::gamepad::available(&mut candidates);
            if n == 0 {
                labels.push_str("\u{1d}");
                labels.push_str(t("No compatible USB gamepad"));
            }
            for (i, pad) in candidates[..n].iter().enumerate() {
                if i > 0 {
                    labels.push('|');
                }
                options.push(pad.token);
                labels.push_str(&format!(
                    "{} {}   ·   {:04X}:{:04X}",
                    t("Connect gamepad"),
                    i + 1,
                    pad.vendor,
                    pad.product
                ));
            }
        }
        self.console.pad_menu.set_text(&labels);
        self.console.pad_anchor.open_popup();
    }

    pub fn select_pad(&mut self, index: u32) {
        let Some(token) = self.console.pad_choices.get(index as usize).copied() else {
            return;
        };
        if token == u32::MAX {
            return;
        }
        self.console.pad_choices.clear();
        let mut packet = [0xfc; 5];
        packet[1..].copy_from_slice(&token.to_le_bytes());
        if let Some(session) = self.session.as_mut() {
            let _ = session.send(&packet);
        }
    }

    pub fn command(&mut self, id: u32) {
        let guest = self.running.is_some() && self.page.get() == Page::Console;
        match id {
            // A download keeps its page until it ends or is cancelled.
            _ if self.fetching() => {}
            ADD => self.new_machine(),
            TEST => self.launch(Task::Test, None),
            LIST => self.library(),
            START => self.start_or_open(),
            SETTINGS => self.edit(),
            REMOVE => self.confirm_remove(),
            STOP => self.request_stop(false),
            SHUT_DOWN => self.shut_down(),
            POWER if guest => {
                self.release_input();
                self.console.power_menu.open_popup();
            }
            SERIAL if guest => self.console_mode(Mode::Text),
            SCREEN if guest && self.display_ready() => self.console_mode(Mode::Screen),
            GAMEPAD if guest => self.gamepad_menu(),
            KEYS if guest => {
                self.release_input();
                self.console.key_menu.open_popup();
            }
            FULL if guest && self.console.viewing && !self.console.import.visible => {
                self.release_input();
                self.win.enter_fullscreen_with_escape();
            }
            IMPORT if guest => {
                self.release_input();
                if let Some(path) = ui::FileDialog::open_file() {
                    self.offer_import(alloc::vec![path]);
                }
            }
            _ => {}
        }
    }

    /// Keys of all pages without a running machine.
    pub fn page_key(&mut self, key: &ui::KeyEvent) {
        let page = self.page.get();
        match key.keycode {
            ui::KEY_ESCAPE => match page {
                Page::Create => self.show(Page::Choose),
                Page::NewDisk => self.show(Page::Settings),
                Page::Download => self.cancel_download(false),
                _ => self.library(),
            },
            // The compositor reports printable keys by their position.
            0x31 if key.ctrl() => self.command(ADD),
            ui::KEY_ENTER if page == Page::Machine => self.start_or_open(),
            ui::KEY_UP | ui::KEY_DOWN if page == Page::Machine => {
                let Some(i) = self.selected else { return };
                let next = if key.keycode == ui::KEY_UP {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(self.vms.len() - 1)
                };
                self.select(next);
            }
            _ => {}
        }
    }
}
