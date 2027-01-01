//! MenuBar — macOS-like global menu bar with per-app menus, dropdowns, and status icons.

mod dropdown;
mod layout;
use libpixel::panel;
pub(crate) mod rendering;
pub(crate) mod types;

pub use types::{
    MENU_BYTES, Menu, MenuBarDef, MenuBarHit, MenuItem, OpenDropdown, StatusIcon, APP_MENU_ABOUT,
    APP_MENU_HIDE, APP_MENU_QUIT, MENU_FLAG_SEPARATOR, SYS_MENU_ABOUT, SYS_MENU_LOGOUT,
    SYS_MENU_RESTART, SYS_MENU_SETTINGS, SYS_MENU_SHUTDOWN, SYS_MENU_SLEEP,
};

use crate::desktop::theme::{scale, scaled_font_size};
use alloc::string::String;
use alloc::vec::Vec;
use types::*;

// ── MenuBar ──────────────────────────────────────────────────────────────────

pub struct MenuBar {
    /// Per-window menu definitions: (window_id, MenuBarDef)
    pub(crate) window_menus: Vec<(u32, MenuBarDef)>,

    /// Layout of current menu titles (recomputed on focus change)
    pub(crate) title_layouts: Vec<MenuTitleLayout>,

    /// Bounds of the logo or its fallback text, including both margins.
    pub(crate) system_width: u32,
    screen_width: u32,
    system_items: Vec<MenuItem>,

    /// Currently open dropdown (if any)
    pub open_dropdown: Option<OpenDropdown>,
    /// The menus that lead to it, if it is a submenu.
    pub(crate) parents: Vec<OpenDropdown>,
    /// Last place of the pointer, for the way into a submenu.
    pointer: (i32, i32),

    /// Registered status icons (right side of menubar, left of clock)
    pub(crate) status_icons: Vec<StatusIcon>,

    /// Layout positions of status icons (computed when icons change)
    pub(crate) status_icon_x: Vec<i32>,

    /// The window_id whose menus are currently displayed
    pub(crate) active_window_id: Option<u32>,

    /// A dialog of that window has the focus. The menu bar then shows only
    /// the name of the program, and its menus stay closed.
    pub(crate) dialog: bool,

    /// Layer of a menu that has just opened and may fade in.
    pub(crate) opened: Option<u32>,
    closed_at: u32,

    /// Whether the system menu (logo dropdown) is currently open.
    pub system_menu_open: bool,
}

impl MenuBar {
    pub fn new(screen_width: u32) -> Self {
        MenuBar {
            window_menus: Vec::new(),
            title_layouts: Vec::new(),
            system_width: scale(36),
            screen_width,
            system_items: Self::system_menu_items(),
            open_dropdown: None,
            opened: None,
            closed_at: 0,
            parents: Vec::new(),
            pointer: (0, 0),
            status_icons: Vec::with_capacity(8),
            status_icon_x: Vec::new(),
            active_window_id: None,
            dialog: false,
            system_menu_open: false,
        }
    }

    /// The language changed.
    pub fn reload_texts(&mut self) {
        self.system_items = Self::system_menu_items();
    }

    /// The windows whose first menu has the name of their program.
    pub fn named_after_program(&self) -> Vec<u32> {
        self.window_menus.iter().filter(|(_, def)| def.names_program).map(|(id, _)| *id).collect()
    }

    /// Show the texts that the desktop added to a menu in a new language.
    pub fn translate(&mut self, window_id: u32, program: &str) {
        let Some((_, def)) = self.window_menus.iter_mut().find(|(id, _)| *id == window_id) else { return };
        let Some(menu) = def.menus.first_mut() else { return };
        menu.title = String::from(program);
        for &(id, text) in &def.supplied {
            if let Some(item) = menu.items.iter_mut().find(|item| item.item_id == id) {
                item.label = String::from(anyos_std::i18n::t(text));
            }
        }
        if self.active_window_id == Some(window_id) {
            self.recompute_title_layout();
        }
    }

    /// Whether the visible menus name `keys` as the keys of an item. The
    /// desktop then leaves them to the program.
    pub fn names_keys(&self, keys: &str) -> bool {
        self.window_menus
            .iter()
            .filter(|(id, _)| !self.dialog && Some(*id) == self.active_window_id)
            .flat_map(|(_, def)| &def.menus)
            .flat_map(|menu| &menu.items)
            .any(|item| item.keys() == Some(keys))
    }

    /// The visible menu that Alt and this character open.
    pub fn menu_of_letter(&self, typed: char) -> Option<usize> {
        self.active_def().filter(|_| !self.dialog)?.menu_of_letter(typed)
    }

    // ── Menu Registration ────────────────────────────────────────────────

    /// Register/update menu bar for a window.
    /// Supply the app menu unless the window already defines its own. It has
    /// the name of the program. Only a window of an unknown one shows its title.
    pub fn set_menu(
        &mut self,
        window_id: u32,
        mut def: MenuBarDef,
        program: Option<&str>,
        window_title: &str,
    ) {
        let own = def.menus.first().and_then(|menu| menu.items.first()).is_some_and(|item| item.flags & MENU_FLAG_PROGRAM != 0);
        let app_name = program.unwrap_or(window_title);
        def.follows_title = program.is_none() && !own;
        def.names_program = program.is_some() && !own;
        match def.menus.first_mut() {
            Some(_) if own => {}
            Some(menu) if menu.title == app_name || menu.title == window_title => {
                menu.title = String::from(app_name);
            }
            _ => def.menus.insert(
                0,
                Menu {
                    title: String::from(app_name),
                    by_letter: false,
                    items: Vec::new(),
                },
            ),
        }
        // Keep application-specific commands and IDs such as Shell's Clear.
        // Both "Quit" and "Quit Calculator" already provide the Quit action.
        let items = &mut def.menus[0].items;
        for (command, item_id) in [
            ("About", APP_MENU_ABOUT),
            ("Hide", APP_MENU_HIDE),
            ("Quit", APP_MENU_QUIT),
        ] {
            if own {
                break;
            }
            let translated = anyos_std::i18n::t(command);
            // "Taschenrechner beenden": other languages have another order.
            let verb = translated.to_lowercase();
            let names_both = |text: &str| {
                text.split_once(app_name).is_some_and(|(before, after)| {
                    before.trim().to_lowercase() == verb || after.trim().to_lowercase() == verb
                })
            };
            if items.iter().any(|item| {
                item.item_id == item_id
                    || item.text() == command
                    || item.text() == translated
                    || names_both(item.text())
                    || item
                        .text()
                        .strip_prefix(command)
                        .and_then(|s| s.strip_prefix(' '))
                        == Some(app_name)
            }) {
                continue;
            }
            if items.last().is_some_and(|item| !item.is_separator()) {
                items.push(MenuItem {
                    item_id: 0,
                    flags: MENU_FLAG_SEPARATOR,
                    label: String::new(),
                });
            }
            items.push(MenuItem {
                item_id,
                flags: 0,
                label: String::from(translated),
            });
            def.supplied.push((item_id, command));
        }

        if let Some(entry) = self
            .window_menus
            .iter_mut()
            .find(|(id, _)| *id == window_id)
        {
            entry.1 = def;
        } else {
            self.window_menus.push((window_id, def));
        }
        if self.active_window_id == Some(window_id) {
            self.recompute_title_layout();
        }
    }

    /// The menu of a program that has none: its name with Hide and Quit.
    /// "About" is left out, because the program does not answer it.
    pub fn set_plain_menu(&mut self, window_id: u32, program: &str) {
        let def = MenuBarDef::new(Vec::new());
        self.set_menu(window_id, def, Some(program), program);
        if let Some((_, def)) = self.window_menus.iter_mut().find(|(id, _)| *id == window_id) {
            let items = &mut def.menus[0].items;
            items.retain(|item| item.item_id != APP_MENU_ABOUT);
            while items.first().is_some_and(|item| item.is_separator()) {
                items.remove(0);
            }
        }
    }

    pub fn has_menu(&self, window_id: u32) -> bool {
        self.window_menus.iter().any(|(id, _)| *id == window_id)
    }

    /// The first menu of an unknown program follows the title of its window.
    /// False if the menu bar stays as it is.
    pub fn rename_app(&mut self, window_id: u32, old: &str, new: &str) -> bool {
        let Some(menu) = self
            .window_menus
            .iter_mut()
            .find(|(id, def)| *id == window_id && def.follows_title)
            .and_then(|(_, def)| def.menus.first_mut())
            .filter(|menu| menu.title == old)
        else {
            return false;
        };
        menu.title = String::from(new);
        if self.active_window_id == Some(window_id) {
            self.recompute_title_layout();
        }
        true
    }

    /// Remove all menus associated with a window.
    pub fn remove_menu(&mut self, window_id: u32) {
        self.window_menus.retain(|(id, _)| *id != window_id);
        if self.active_window_id == Some(window_id) {
            self.active_window_id = None;
            self.title_layouts.clear();
        }
    }

    /// Update the flags for a specific item_id in a window's menu.
    /// Returns true if the item was found and flags changed.
    pub fn update_item_flags(&mut self, window_id: u32, item_id: u32, new_flags: u32) -> bool {
        if let Some(entry) = self
            .window_menus
            .iter_mut()
            .find(|(id, _)| *id == window_id)
        {
            for menu in &mut entry.1.menus {
                if let Some(item) = menu.items.iter_mut().find(|i| i.item_id == item_id) {
                    let new_flags = item.flags & !MENU_FLAGS_STATE | new_flags & MENU_FLAGS_STATE;
                    if item.flags != new_flags {
                        item.flags = new_flags;
                        return true;
                    }
                    return false;
                }
            }
        }
        false
    }

    /// Called when focused window changes. Returns true if menubar needs redraw.
    /// `dialog` says that a dialog of `window_id` has the focus.
    pub fn on_focus_change(&mut self, window_id: Option<u32>, dialog: bool) -> bool {
        if self.active_window_id == window_id && self.dialog == dialog {
            return false;
        }
        self.active_window_id = window_id;
        self.dialog = dialog;
        self.recompute_title_layout();
        true
    }

    /// Get the active MenuBarDef (for the focused window), if any.
    pub(crate) fn active_def(&self) -> Option<&MenuBarDef> {
        let wid = self.active_window_id?;
        self.window_menus
            .iter()
            .find(|(id, _)| *id == wid)
            .map(|(_, def)| def)
    }

    pub(crate) fn set_logo_width(&mut self, width: u32) {
        let system_width = (scale(20) + width).max(scale(36));
        if self.system_width != system_width {
            self.system_width = system_width;
            self.recompute_title_layout();
        }
    }

    fn recompute_title_layout(&mut self) {
        self.title_layouts.clear();
        let wid = match self.active_window_id {
            Some(w) => w,
            None => return,
        };
        let def = match self.window_menus.iter().find(|(id, _)| *id == wid) {
            Some((_, d)) => d,
            None => return,
        };

        let end = self.status_icon_x.first().copied()
            .unwrap_or(self.screen_width.saturating_sub(clock_width()) as i32);
        let budget = (end.max(0) as u32).saturating_sub(self.system_width + scale(8));
        let pad = scale(18);
        let fs = scaled_font_size();
        let measure = |i, text: &str| {
            let font = if i == 0 { FONT_ID_BOLD } else { FONT_ID };
            anyos_std::ui::window::font_measure(font, fs, text).0
        };
        let widths: Vec<_> = def.menus.iter().enumerate()
            .map(|(i, m)| measure(i, &m.title) + pad).collect();
        let cap = layout::title_limit(&widths, budget);
        let mut x = self.system_width as i32;
        let shown = if self.dialog { 1 } else { def.menus.len() };
        for (i, menu) in def.menus.iter().enumerate().take(shown) {
            let width = widths[i].min(cap);
            let mut caption = menu.title.clone();
            let mut text_width = widths[i] - pad;
            if widths[i] > width {
                let room = width.saturating_sub(scale(4));
                while text_width > room {
                    if caption.pop().is_none() {
                        text_width = 0;
                        break;
                    }
                    caption.push('…');
                    text_width = measure(i, &caption);
                    if text_width <= room { break; }
                    caption.pop();
                }
            }
            self.title_layouts.push(MenuTitleLayout {
                x, width, menu_idx: i, caption, text_width,
            });
            x += width as i32;
        }
    }

    // ── Status Icons ─────────────────────────────────────────────────────

    /// Add a status icon. Returns true if added.
    pub fn add_status_icon(
        &mut self,
        owner_tid: u32,
        icon_id: u32,
        pixel_data: &[u32],
        side: u32,
        screen_width: u32,
    ) -> bool {
        // Upsert: if icon already exists, update its pixels in-place
        if let Some(existing) = self
            .status_icons
            .iter_mut()
            .find(|i| i.owner_tid == owner_tid && i.icon_id == icon_id)
        {
            if existing.pixels != pixel_data {
                existing.pixels = pixel_data.to_vec();
                existing.side = side;
                existing.scaled.clear();
                existing.refresh_raster();
            }
            return true;
        }
        if self.status_icons.len() >= 8 {
            return false;
        }

        self.status_icons.push(StatusIcon {
            owner_tid,
            icon_id,
            pixels: pixel_data.to_vec(),
            side,
            scaled: Vec::new(),
        });
        self.recompute_status_positions(screen_width);
        true
    }

    /// Remove a status icon. Returns true if removed.
    pub fn remove_status_icon(&mut self, owner_tid: u32, icon_id: u32, screen_width: u32) -> bool {
        let before = self.status_icons.len();
        self.status_icons
            .retain(|i| !(i.owner_tid == owner_tid && i.icon_id == icon_id));
        if self.status_icons.len() != before {
            self.recompute_status_positions(screen_width);
            true
        } else {
            false
        }
    }

    pub fn recompute_status_positions(&mut self, screen_width: u32) {
        self.screen_width = screen_width;
        self.status_icon_x.clear();
        let icon_spacing = crate::desktop::theme::scale(10) as i32;
        let icon_size = status_icon_size();
        let mut x = screen_width as i32 - clock_width() as i32 - icon_spacing;

        // Layout right-to-left
        for icon in self.status_icons.iter_mut().rev() {
            icon.refresh_raster();
            x -= icon_size;
            self.status_icon_x.push(x);
            x -= icon_spacing;
        }
        self.status_icon_x.reverse();
        self.recompute_title_layout();
    }
}
