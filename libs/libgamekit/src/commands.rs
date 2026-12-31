//! Keeps the menu in step with what is possible: grey or not, checked or not.

use alloc::vec::Vec;
use anyos_std::{format, i18n::t, String};
use libanyui_client as ui;

/// Text of a menu item with its keys, such as Ctrl+N, or Strg+N in German.
pub fn with_ctrl(text: &str, key: &str) -> String {
    format!("{text}\t{}+{key}", t("Ctrl"))
}

pub struct Commands {
    menu: ui::MenuBar,
    /// What the menu shows, so that only changes are sent.
    sent: Vec<(u32, u32)>,
}

impl Commands {
    pub fn new(menu: ui::MenuBar) -> Self {
        Self { menu, sent: Vec::new() }
    }

    pub fn on_item(&self, mut run: impl FnMut(u32) + 'static) {
        self.menu.on_item(move |event| run(event.item_id));
    }

    pub fn enable(&mut self, item: u32, on: bool) {
        self.show(item, if on { 0 } else { ui::MENU_FLAG_DISABLED });
    }

    pub fn check(&mut self, item: u32, on: bool) {
        self.show(item, if on { ui::MENU_FLAG_CHECKED } else { 0 });
    }

    fn show(&mut self, item: u32, flags: u32) {
        match self.sent.iter_mut().find(|(known, _)| *known == item) {
            Some((_, now)) if *now == flags => return,
            Some((_, now)) => *now = flags,
            None => self.sent.push((item, flags)),
        }
        self.menu.update_item(item, flags);
    }
}
