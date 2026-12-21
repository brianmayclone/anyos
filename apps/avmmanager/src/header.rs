//! Commands belong to the page that published them. The compositor keeps
//! all icon geometry, scaling and pointer capture outside the guest canvas.
use crate::{model::MAX_MACHINES, App, Task};
use anyos_std::{format, i18n::t, Vec};
use libanyui_client::{self as ui, TitleAction as Action, Widget};

const ADD: u32 = 1;
const BACK: u32 = 2;
const TEST: u32 = 3;
const PREV: u32 = 4;
const NEXT: u32 = 5;
const SERIAL: u32 = 6;
const SCREEN: u32 = 7;
const KEYS: u32 = 8;
const STOP: u32 = 9;
const DONE: u32 = 10;
const EJECT: u32 = 11;
const IMPORT: u32 = 12;
const ZOOM: u32 = 13;

impl App {
    // Older AnyUI builds and clients out of SHM can still operate through
    // the desktop menu. Keep the same actions and enabled states in both.
    pub fn set_commands(&self, actions: &[Action]) {
        if self.menu_fallback.get().is_none() && self.win.set_title_actions(actions) {
            return;
        }
        let mut menu = ui::MenuBarBuilder::new().menu("AVM");
        let mut enabled = 0;
        for action in actions {
            let flags = if action.is_enabled() {
                enabled |= 1 << action.id;
                0
            } else {
                ui::MENU_FLAG_DISABLED
            };
            menu = menu.item(action.id, action.hint(), flags);
        }
        let menu = ui::MenuBar::set(self.win.id(), menu.end_menu().build());
        if self.menu_fallback.replace(Some(enabled)).is_none() {
            menu.on_item(|event| {
                let s = crate::app();
                if event.item_id < 32
                    && s.menu_fallback.get().unwrap_or(0) & (1 << event.item_id) != 0
                {
                    s.command(event.item_id);
                }
            });
        }
    }

    pub fn request_stop(&mut self, close: bool) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.task == Task::Guest && !s.stopping)
        {
            self.release_input();
            self.console.close_after_stop = close;
            self.console.power_menu.open_popup();
        } else if close {
            self.end(true);
        }
    }

    pub fn library_bar(&self) {
        let pages = self.vms.len().div_ceil(crate::PAGE_SIZE);
        let mut actions = Vec::new();
        let name = t(if self.choosing {
            "Create a virtual machine"
        } else {
            "Virtual machines"
        });
        let caption = if !self.choosing && pages > 1 {
            actions.push(Action::new(PREV, "chevron-left", t("Previous")).enabled(self.offset > 0));
            actions.push(
                Action::new(NEXT, "chevron-right", t("Next"))
                    .enabled(self.offset + crate::PAGE_SIZE < self.vms.len()),
            );
            format!(
                "AVM  ·  {}  ·  {} / {}",
                name,
                self.offset / crate::PAGE_SIZE + 1,
                pages
            )
        } else {
            format!("AVM  ·  {}", name)
        };
        self.win.set_title(&caption);
        let test = if self.online {
            format!("{}  ·  {}", t("Test hardware"), self.backend)
        } else {
            t(self.backend).into()
        };
        actions
            .push(Action::new(TEST, "cpu", &test).enabled(self.online && self.session.is_none()));
        if !self.choosing {
            actions.push(
                Action::new(ADD, "plus", t("New machine"))
                    .enabled(self.available && self.vms.len() < MAX_MACHINES),
            );
        } else if !self.vms.is_empty() {
            actions.push(Action::new(BACK, "arrow-left", t("Cancel")));
        }
        self.set_commands(&actions);
    }

    pub fn console_bar(&self) {
        let Some(session) = self.session.as_ref() else {
            let done = Action::new(DONE, "arrow-left", t("Done"));
            if self.console.ejectable.is_some() {
                self.set_commands(&[
                    Action::new(EJECT, "player-eject", t("Eject ISO and start from disk")),
                    done,
                ]);
            } else {
                self.set_commands(&[done]);
            }
            return;
        };
        let mut actions = Vec::new();
        if session.task == Task::Guest {
            if !session.stopping && session.display.as_ref().is_some_and(|d| d.ready()) {
                if self.console.viewing {
                    actions.push(
                        if self.console.area == (crate::CONSOLE_W, crate::CONSOLE_H) {
                            Action::new(ZOOM, "arrows-maximize", t("Expand guest display"))
                        } else {
                            Action::new(ZOOM, "arrows-minimize", t("Restore guest display"))
                        },
                    );
                    if self.console.import.enabled {
                        actions.push(Action::new(
                            IMPORT,
                            "file-import",
                            t("Import as a data DVD"),
                        ));
                    }
                    actions.push(Action::new(SERIAL, "terminal", t("Serial console")));
                    actions.push(Action::new(KEYS, "keyboard", t("Keyboard Shortcuts")));
                } else {
                    actions.push(Action::new(SCREEN, "device-desktop", t("Screen")));
                }
            }
            actions.push(
                Action::new(
                    STOP,
                    "power",
                    t(if session.stopping {
                        "Stopping…"
                    } else {
                        "Turn off virtual machine"
                    }),
                )
                .enabled(!session.stopping),
            );
        }
        self.set_commands(&actions);
    }

    pub fn command(&mut self, id: u32) {
        match id {
            ADD => self.library(true),
            BACK | DONE => self.library(false),
            TEST => self.launch(Task::Test, None),
            PREV | NEXT => self.page(id == NEXT),
            SERIAL | SCREEN => self.console_tab(id == SCREEN),
            KEYS => {
                self.release_input();
                self.console.key_menu.open_popup();
            }
            STOP => self.request_stop(false),
            EJECT => self.console.eject_menu.open_popup(),
            ZOOM if self.console.viewing && !self.console.import.visible => {
                self.size_console(self.console.area == (crate::CONSOLE_W, crate::CONSOLE_H));
                self.console_bar();
            }
            IMPORT => {
                self.release_input();
                if let Some(path) = ui::FileDialog::open_file() {
                    self.offer_import(alloc::vec![path]);
                }
            }
            _ => {}
        }
    }

    pub fn header_key(&mut self, key: &ui::KeyEvent) {
        if self.active.get() == self.console.root.id()
            && self.session.is_none()
            && matches!(key.keycode, ui::KEY_ENTER | ui::KEY_ESCAPE)
        {
            return self.command(DONE);
        }
        if self.active.get() != self.lib.root.id() {
            return;
        }
        match key.keycode {
            ui::KEY_ESCAPE if self.choosing && !self.vms.is_empty() => self.command(BACK),
            ui::KEY_PAGE_UP if !self.choosing && self.offset > 0 => self.command(PREV),
            ui::KEY_PAGE_DOWN
                if !self.choosing && self.offset + crate::PAGE_SIZE < self.vms.len() =>
            {
                self.command(NEXT)
            }
            0x31 if key.ctrl()
                && !self.choosing
                && self.available
                && self.vms.len() < MAX_MACHINES =>
            {
                self.command(ADD)
            }
            _ => {}
        }
    }
}
