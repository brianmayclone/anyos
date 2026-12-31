//! Dropdown management and hit testing.

use alloc::vec::Vec;

use crate::compositor::{Compositor, Rect};

use super::types::*;
use super::MenuBar;
use crate::desktop::theme::{scale, scaled_font_size};

impl OpenDropdown {
    fn contains(&self, mx: i32, my: i32) -> bool {
        mx >= self.x && mx < self.x + self.width as i32 && my >= self.y && my < self.y + self.height as i32
    }
}

impl MenuBar {
    // ── Hit Testing ──────────────────────────────────────────────────────

    /// Hit test a click in the menubar region.
    pub fn hit_test_menubar(&self, mx: i32, my: i32) -> MenuBarHit {
        if my < 0 || my >= menubar_height() as i32 {
            return MenuBarHit::None;
        }

        // Check status icons first
        for (i, icon) in self.status_icons.iter().enumerate() {
            if let Some(&ix) = self.status_icon_x.get(i) {
                let size = status_icon_size();
                let pad = scale(5) as i32;
                if mx >= ix - pad && mx < ix + size + pad {
                    return MenuBarHit::StatusIcon {
                        owner_tid: icon.owner_tid,
                        icon_id: icon.icon_id,
                    };
                }
            }
        }

        // Check system menu (logo area at far left)
        if mx >= 0 && mx < self.system_width as i32 {
            return MenuBarHit::SystemMenu;
        }

        // Check menu titles
        if self.dialog {
            return MenuBarHit::None;
        }
        for layout in &self.title_layouts {
            if mx >= layout.x && mx < layout.x + layout.width as i32 {
                return MenuBarHit::MenuTitle {
                    menu_idx: layout.menu_idx,
                };
            }
        }

        MenuBarHit::None
    }

    pub(crate) fn menu_items(&self, menu_idx: usize) -> Option<&[MenuItem]> {
        if menu_idx == SYSTEM_MENU_INDEX {
            Some(&self.system_items)
        } else {
            Some(&self.active_def()?.menus.get(menu_idx)?.items)
        }
    }

    /// Use the same row boundaries for hover, click and paint. A short
    /// separator must not steal the top of the following command.
    fn item_at(&self, dd: &OpenDropdown, mx: i32, my: i32) -> Option<usize> {
        if !dd.contains(mx, my) {
            return None;
        }
        let y = my - dd.y + dd.scroll;
        let row = dd.items_y.partition_point(|top| *top <= y).checked_sub(1)?;
        let i = *dd.rows.get(row)?;
        let item = self.menu_items(dd.menu_idx)?.get(i)?;
        (y < dd.items_y[row] + item.height() as i32 && !item.is_separator() && !item.is_disabled())
            .then_some(i)
    }

    /// The open menu under the pointer, the deepest first.
    fn dropdown_at(&self, mx: i32, my: i32) -> Option<&OpenDropdown> {
        self.open_dropdown.iter().chain(self.parents.iter().rev()).find(|dd| dd.contains(mx, my))
    }

    pub fn hit_test_dropdown(&self, mx: i32, my: i32) -> Option<u32> {
        let dd = self.dropdown_at(mx, my)?;
        self.get_menu_item_id(dd.menu_idx, self.item_at(dd, mx, my)?)
    }

    /// Whether the pointer is on an item that opens a submenu.
    pub fn is_on_submenu(&self, mx: i32, my: i32) -> bool {
        self.dropdown_at(mx, my)
            .and_then(|dd| self.menu_items(dd.menu_idx)?.get(self.item_at(dd, mx, my)?))
            .is_some_and(|item| item.is_submenu())
    }

    /// Check if a point is within the open dropdown or a menu that leads to it.
    pub fn is_in_dropdown(&self, mx: i32, my: i32) -> bool {
        self.dropdown_at(mx, my).is_some()
    }

    // ── Dropdown Management ──────────────────────────────────────────────

    /// Open a dropdown for the given menu index.
    pub fn open_menu(
        &mut self,
        menu_idx: usize,
        owner_window_id: u32,
        compositor: &mut Compositor,
    ) -> Option<u32> {
        // Close any existing dropdown first
        self.close_dropdown_with_compositor(compositor);

        let system = menu_idx == SYSTEM_MENU_INDEX;
        let x = if system {
            scale(5) as i32
        } else {
            self.title_layouts
                .iter()
                .find(|l| l.menu_idx == menu_idx)?
                .x
        };
        self.system_menu_open = system;
        let layer = self.open_level(menu_idx, owner_window_id, None, compositor, |size, screen| {
            (x.min(screen.0.saturating_sub(size.0) as i32), (menubar_height() + scale(3)) as i32)
        });
        if layer.is_none() {
            self.system_menu_open = false;
        }
        layer
    }

    /// Open the submenu of the item under the pointer or the keyboard.
    /// False if it has none.
    pub fn open_submenu(&mut self, compositor: &mut Compositor) -> bool {
        let Some(dd) = &self.open_dropdown else {
            return false;
        };
        let Some(i) = dd.hover_idx else {
            return false;
        };
        let (menu_idx, owner) = (dd.menu_idx, dd.owner_window_id);
        if !self
            .menu_items(menu_idx)
            .and_then(|items| items.get(i))
            .is_some_and(|item| item.is_submenu() && !item.is_disabled())
        {
            return false;
        }
        let row = dd.rows.iter().position(|r| *r == i).map_or(0, |r| dd.items_y[r]);
        let (parent, row) = ((dd.x, dd.width), dd.y + row - dd.scroll - scale(5) as i32);
        let Some(parent_level) = self.open_dropdown.take() else {
            return false;
        };
        self.parents.push(parent_level);
        let opened = self.open_level(menu_idx, owner, Some(i), compositor, |size, screen| {
            let top = (menubar_height() + scale(3)) as i32;
            super::layout::beside(parent, row, size, screen, top, scale(4) as i32)
        });
        if opened.is_none() {
            self.open_dropdown = self.parents.pop();
        }
        opened.is_some()
    }

    /// Close the deepest submenu. False if there is none.
    pub fn close_submenu(&mut self, compositor: &mut Compositor) -> bool {
        let Some(parent) = self.parents.pop() else {
            return false;
        };
        if let Some(dd) = self.open_dropdown.replace(parent) {
            Self::remove_level(dd, compositor);
        }
        true
    }

    fn open_level(
        &mut self,
        menu_idx: usize,
        owner_window_id: u32,
        opener: Option<usize>,
        compositor: &mut Compositor,
        place: impl FnOnce((u32, u32), (u32, u32)) -> (i32, i32),
    ) -> Option<u32> {
        let system = menu_idx == SYSTEM_MENU_INDEX;
        let items = self.menu_items(menu_idx)?;
        let flags: Vec<u32> = items.iter().map(|item| item.flags).collect();
        let rows = super::layout::rows(&flags, opener);
        if opener.is_some() && rows.is_empty() {
            return None;
        }
        let size = scale(16);
        let captions = rows.iter().map(|&i| items[i].icon_caption());
        let icons = libdesktop::menu_icons::masks(captions, anyos_std::i18n::t, |name| {
            let mut pixels = alloc::vec![0; (size * size) as usize];
            libimage_client::iconpack_render_cached(name, false, size, 0xffffffff, &mut pixels)
                .ok().map(|_| pixels)
        });
        let icon_width = if icons.iter().any(Option::is_some) { scale(24) } else { 0 };
        let padding = scale(5);
        let mut max_w = scale(if system { 196 } else { 120 });
        let mut total_h = padding;
        let mut items_y = Vec::with_capacity(rows.len());
        let screen = (compositor.width(), compositor.height());
        let mut shortened = alloc::collections::BTreeMap::new();
        for &index in &rows {
            let item = &items[index];
            items_y.push(total_h as i32);
            total_h += item.height();
            if !item.is_separator() {
                let (tw, _) =
                    anyos_std::ui::window::font_measure(FONT_ID, scaled_font_size(), item.text());
                let keys = item.keys().map_or(0, |keys| {
                    anyos_std::ui::window::font_measure(FONT_ID, scaled_font_size(), keys).0 + scale(24)
                });
                let arrow = if item.is_submenu() { scale(16) } else { 0 };
                let reserved = keys + arrow + icon_width + scale(40);
                max_w = max_w.max(tw + reserved);
                let available = screen.0.saturating_sub(reserved + padding * 2);
                if tw > available {
                    let text = libdesktop::label::shorten(item.text(), |line| {
                        anyos_std::ui::window::font_measure(FONT_ID, scaled_font_size(), line).0 <= available
                    });
                    shortened.insert(index, text);
                }
            }
        }
        let content = total_h + padding;
        let width = (max_w + padding * 2).min(screen.0);
        let height = content.min(screen.1.saturating_sub(menubar_height() + scale(8))).max(1);
        let (x, y) = place((width, height), screen);

        // Create compositor layer (always on top = false, will be raised)
        let layer_id = compositor.add_layer(x, y, width, height, false);
        compositor.raise_layer(layer_id);
        if let Some(layer) = compositor.get_layer_mut(layer_id) {
            layer.has_shadow = true;
            let area = layer.damage_bounds();
            compositor.add_damage(area);
        }

        self.open_dropdown = Some(OpenDropdown {
            menu_idx,
            owner_window_id,
            layer_id,
            x,
            y,
            width,
            height,
            hover_idx: None,
            icons,
            shortened,
            rows,
            items_y,
            opener,
            scroll: 0,
            content: content as i32,
        });
        self.render_dropdown(compositor);
        // Going from one open menu to the next must not flicker.
        let next = opener.is_none() && anyos_std::sys::uptime_ms().wrapping_sub(self.closed_at) < 100;
        self.opened = (!next).then_some(layer_id);
        Some(layer_id)
    }

    /// Follow the pointer: highlight its item, open and close submenus.
    pub fn update_hover(&mut self, mx: i32, my: i32, compositor: &mut Compositor) {
        let before = core::mem::replace(&mut self.pointer, (mx, my));
        let Some(dd) = &self.open_dropdown else {
            return;
        };
        if !dd.contains(mx, my) {
            if let Some(level) = self.parents.iter().rposition(|p| p.contains(mx, my)) {
                let parent = &self.parents[level];
                let item = self.item_at(parent, mx, my);
                let child = self.parents.get(level + 1).or(self.open_dropdown.as_ref());
                if item == parent.hover_idx && item.is_some() {
                    // Back on the item whose submenu is open: only deeper ones close.
                    while self.parents.len() > level + 1 {
                        self.close_submenu(compositor);
                    }
                    if let Some(dd) = self.open_dropdown.as_mut().filter(|dd| dd.hover_idx.is_some()) {
                        dd.hover_idx = None;
                        self.render_dropdown(compositor);
                    }
                    return;
                }
                // The straight way into the submenu crosses other items.
                let toward = child.map_or(0, |c| (mx - before.0) * (c.x - parent.x).signum());
                if toward > 0 && (my - before.1).abs() <= toward * 3 {
                    return;
                }
                while self.parents.len() > level {
                    self.close_submenu(compositor);
                }
            }
        }
        let Some(dd) = &self.open_dropdown else {
            return;
        };
        let hover = self.item_at(dd, mx, my);
        if hover == dd.hover_idx {
            return;
        }
        if let Some(dd) = &mut self.open_dropdown {
            dd.hover_idx = hover;
        }
        self.render_dropdown(compositor);
        self.open_submenu(compositor);
    }

    /// Scroll a menu that is taller than the screen. True if the pointer is in a menu.
    pub fn scroll_dropdown(&mut self, mx: i32, my: i32, down: i32, compositor: &mut Compositor) -> bool {
        if !self.is_in_dropdown(mx, my) {
            return false;
        }
        if let Some(dd) = self.open_dropdown.as_mut().filter(|dd| dd.contains(mx, my)) {
            let most = (dd.content - dd.height as i32).max(0);
            let scroll = dd.scroll.saturating_add(down.saturating_mul(scale(26) as i32)).clamp(0, most);
            if scroll != dd.scroll {
                dd.scroll = scroll;
                dd.hover_idx = None;
                self.render_dropdown(compositor);
            }
        }
        true
    }

    /// Highlight an item for the keyboard and bring it into view.
    pub fn select_item(&mut self, i: Option<usize>, compositor: &mut Compositor) {
        let bottom = i
            .and_then(|i| self.menu_items(self.open_dropdown.as_ref()?.menu_idx)?.get(i))
            .map_or(0, |item| item.height() as i32);
        if let Some(dd) = &mut self.open_dropdown {
            dd.hover_idx = i;
            if let Some(row) = dd.rows.iter().position(|r| Some(*r) == i) {
                let (top, pad) = (dd.items_y[row], scale(18) as i32);
                dd.scroll = super::layout::reveal(
                    dd.scroll, top - pad, top + bottom + pad, dd.height as i32, dd.content,
                );
            }
        }
        self.render_dropdown(compositor);
    }

    /// The program described its menu again. An open one stays if it still has
    /// the same items, and closes otherwise. True if it closed.
    pub fn refresh_open(&mut self, window_id: u32, compositor: &mut Compositor) -> bool {
        let Some(dd) = self.open_dropdown.as_ref().filter(|dd| dd.owner_window_id == window_id && !self.system_menu_open) else {
            return false;
        };
        let flags: Vec<u32> = self
            .menu_items(dd.menu_idx)
            .map_or(Vec::new(), |items| items.iter().map(|item| item.flags).collect());
        let same = self.parents.iter().chain(&self.open_dropdown).all(|dd| {
            dd.opener.map_or(true, |i| i < flags.len())
                && super::layout::rows(&flags, dd.opener) == dd.rows
                && self.menu_items(dd.menu_idx).is_some_and(|items| {
                    dd.items_y.windows(2).zip(&dd.rows).all(|(y, i)| y[1] - y[0] == items[*i].height() as i32)
                })
        });
        if same {
            for level in &self.parents {
                self.render_level(level, compositor);
            }
            self.render_dropdown(compositor);
        } else {
            self.close_dropdown_with_compositor(compositor);
        }
        !same
    }

    fn remove_level(dd: OpenDropdown, compositor: &mut Compositor) {
        let bounds = Rect::new(dd.x, dd.y, dd.width, dd.height);
        compositor.remove_layer(dd.layer_id);
        compositor.add_damage(bounds);
    }

    /// Close the dropdown with all its levels and remove their compositor layers.
    pub fn close_dropdown_with_compositor(&mut self, compositor: &mut Compositor) {
        if self.open_dropdown.is_some() {
            self.closed_at = anyos_std::sys::uptime_ms();
        }
        for dd in self.open_dropdown.take().into_iter().chain(self.parents.drain(..)) {
            Self::remove_level(dd, compositor);
        }
        self.system_menu_open = false;
    }

    pub fn is_dropdown_open(&self) -> bool {
        self.open_dropdown.is_some()
    }

    /// Get the item_id of a menu item by its index in the currently open dropdown.
    pub fn get_menu_item_id(&self, menu_idx: usize, item_idx: usize) -> Option<u32> {
        let item = self.menu_items(menu_idx)?.get(item_idx)?;
        if item.is_separator() || item.is_disabled() || item.is_submenu() {
            return None;
        }
        Some(item.item_id)
    }

    pub fn open_system_menu(&mut self, compositor: &mut Compositor) -> Option<u32> {
        self.open_menu(SYSTEM_MENU_INDEX, 0, compositor)
    }

    /// Build the list of system menu items (used for hit testing and re-rendering).
    pub(super) fn system_menu_items() -> Vec<super::MenuItem> {
        use alloc::string::String;
        Vec::from([
            super::MenuItem {
                item_id: SYS_MENU_ABOUT,
                flags: 0,
                label: String::from(anyos_std::i18n::t("About anyOS")),
            },
            super::MenuItem {
                item_id: 0,
                flags: MENU_FLAG_SEPARATOR,
                label: String::new(),
            },
            super::MenuItem {
                item_id: SYS_MENU_SETTINGS,
                flags: 0,
                label: String::from(anyos_std::i18n::t("System Settings...")),
            },
            super::MenuItem {
                item_id: SYS_MENU_NOTIFICATIONS,
                flags: 0,
                label: String::from(anyos_std::i18n::t("Notifications...")),
            },
            super::MenuItem {
                item_id: SYS_MENU_TILE_WINDOWS,
                flags: 0,
                label: String::from(anyos_std::i18n::t("Tile Windows")),
            },
            super::MenuItem {
                item_id: 0,
                flags: MENU_FLAG_SEPARATOR,
                label: String::new(),
            },
            super::MenuItem {
                item_id: super::types::SYS_MENU_LOCK,
                flags: 0,
                label: String::from(anyos_std::i18n::t("Lock")),
            },
            super::MenuItem {
                item_id: SYS_MENU_LOGOUT,
                flags: 0,
                label: String::from(anyos_std::i18n::t("Log Out")),
            },
            super::MenuItem {
                item_id: 0,
                flags: MENU_FLAG_SEPARATOR,
                label: String::new(),
            },
            super::MenuItem {
                item_id: SYS_MENU_SLEEP,
                flags: if cfg!(target_arch = "x86_64") { 0 } else { MENU_FLAG_DISABLED },
                label: String::from(anyos_std::i18n::t("Sleep")),
            },
            super::MenuItem {
                item_id: SYS_MENU_RESTART,
                flags: 0,
                label: String::from(anyos_std::i18n::t("Restart")),
            },
            super::MenuItem {
                item_id: SYS_MENU_SHUTDOWN,
                flags: 0,
                label: String::from(anyos_std::i18n::t("Shut Down")),
            },
        ])
    }
}
