//! Dropdown management and hit testing.

use alloc::vec::Vec;

use crate::compositor::{Compositor, Rect};

use super::types::*;
use super::MenuBar;
use crate::desktop::theme::{scale, scaled_font_size};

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
    fn item_at(&self, mx: i32, my: i32) -> Option<usize> {
        if !self.is_in_dropdown(mx, my) {
            return None;
        }
        let dd = self.open_dropdown.as_ref()?;
        let y = my - dd.y;
        let i = dd.items_y.partition_point(|top| *top <= y).checked_sub(1)?;
        let item = self.menu_items(dd.menu_idx)?.get(i)?;
        (y < dd.items_y[i] + item.height() as i32 && !item.is_separator() && !item.is_disabled())
            .then_some(i)
    }

    pub fn hit_test_dropdown(&self, mx: i32, my: i32) -> Option<u32> {
        let dd = self.open_dropdown.as_ref()?;
        self.get_menu_item_id(dd.menu_idx, self.item_at(mx, my)?)
    }

    /// Check if a point is within the open dropdown bounds.
    pub fn is_in_dropdown(&self, mx: i32, my: i32) -> bool {
        if let Some(ref dd) = self.open_dropdown {
            mx >= dd.x && mx < dd.x + dd.width as i32 && my >= dd.y && my < dd.y + dd.height as i32
        } else {
            false
        }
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
        let mut dd_x = if system {
            scale(5) as i32
        } else {
            self.title_layouts
                .iter()
                .find(|l| l.menu_idx == menu_idx)?
                .x
        };
        let items = self.menu_items(menu_idx)?;
        let padding = scale(5);
        let mut max_w = scale(if system { 196 } else { 120 });
        let mut total_h = padding;
        let mut items_y = Vec::with_capacity(items.len());
        for item in items {
            items_y.push(total_h as i32);
            total_h += item.height();
            if !item.is_separator() {
                let (tw, _) =
                    anyos_std::ui::window::font_measure(FONT_ID, scaled_font_size(), item.text());
                let keys = item.keys().map_or(0, |keys| {
                    anyos_std::ui::window::font_measure(FONT_ID, scaled_font_size(), keys).0 + scale(24)
                });
                max_w = max_w.max(tw + keys + scale(40));
            }
        }
        let dd_width = max_w + padding * 2;
        let dd_height = total_h + padding;
        dd_x = dd_x.min(compositor.width().saturating_sub(dd_width) as i32);
        let dd_y = (menubar_height() + scale(3)) as i32;

        // Create compositor layer (always on top = false, will be raised)
        let layer_id = compositor.add_layer(dd_x, dd_y, dd_width, dd_height, false);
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
            x: dd_x,
            y: dd_y,
            width: dd_width,
            height: dd_height,
            hover_idx: None,
            items_y,
        });

        self.system_menu_open = system;
        self.render_dropdown(compositor);

        Some(layer_id)
    }

    /// Update hover state for mouse move. Returns true if dropdown needs redraw.
    pub fn update_hover(&mut self, mx: i32, my: i32) -> bool {
        let new_hover = self.item_at(mx, my);
        let Some(dd) = &mut self.open_dropdown else {
            return false;
        };

        if new_hover != dd.hover_idx {
            dd.hover_idx = new_hover;
            true
        } else {
            false
        }
    }

    /// Close the dropdown and remove its compositor layer.
    pub fn close_dropdown_with_compositor(&mut self, compositor: &mut Compositor) {
        if let Some(dd) = self.open_dropdown.take() {
            let bounds = Rect::new(dd.x, dd.y, dd.width, dd.height);
            compositor.remove_layer(dd.layer_id);
            compositor.add_damage(bounds);
        }
        self.system_menu_open = false;
    }

    pub fn is_dropdown_open(&self) -> bool {
        self.open_dropdown.is_some()
    }

    /// Get the item_id of a menu item by its index in the currently open dropdown.
    pub fn get_menu_item_id(&self, menu_idx: usize, item_idx: usize) -> Option<u32> {
        let item = self.menu_items(menu_idx)?.get(item_idx)?;
        if item.is_separator() || item.is_disabled() {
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
