//! The menu of an icon in the menu bar. The LXE tray helper reads its rows
//! from the program and leaves them as a property of the icon's window.
use super::protocol::tray::menu_rows;
use alloc::rc::Rc;
use core::cell::Cell;
use libanyui_client::{self as ui, Widget};

#[derive(Default)]
pub(crate) struct TrayMenu {
    native: Option<ui::ContextMenu>,
    chosen: Rc<Cell<Option<i32>>>,
    /// The user has asked for it. A program cannot open a menu by itself.
    wanted: bool,
}

impl TrayMenu {
    pub(crate) fn want(&mut self) {
        self.wanted = true;
    }

    pub(crate) fn show(&mut self, bytes: &[u8]) {
        if !core::mem::take(&mut self.wanted) {
            return;
        }
        let Some((text, numbers)) = menu_rows(bytes) else { return };
        self.close();
        let menu = ui::ContextMenu::new(&text);
        let chosen = self.chosen.clone();
        menu.on_item_click(move |event| chosen.set(numbers.get(event.index as usize).copied()));
        menu.open_at_tray();
        self.native = Some(menu);
    }

    /// The number of the chosen row. It may open a submenu.
    pub(crate) fn chosen(&mut self) -> Option<i32> {
        let row = self.chosen.take()?;
        self.wanted = true;
        Some(row)
    }

    pub(crate) fn close(&mut self) {
        self.chosen.set(None);
        if let Some(menu) = self.native.take() {
            menu.remove();
        }
    }
}

impl Drop for TrayMenu {
    fn drop(&mut self) {
        self.close();
    }
}
