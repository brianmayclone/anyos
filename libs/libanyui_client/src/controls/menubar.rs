use crate::{events, lib};
use alloc::vec::Vec;

/// Menu item flags.
pub const MENU_FLAG_DISABLED: u32 = 0x01;
pub const MENU_FLAG_SEPARATOR: u32 = 0x02;
pub const MENU_FLAG_CHECKED: u32 = 0x04;

const MENU_MAGIC: u32 = 0x4D454E55; // "MENU"

/// Bytes of a title or of an item with its keys.
const LONGEST_TEXT: usize = 160;

/// Event passed to the on_menu_item callback.
pub struct MenuItemEvent {
    pub item_id: u32,
}

/// A menu bar attached to a window.
///
/// Built using `MenuBarBuilder`, then applied to a window via `set()`.
/// Menu item clicks are dispatched via `on_item()`.
pub struct MenuBar {
    win_id: u32,
}

impl MenuBar {
    /// Attach a menu bar to a window using pre-built binary data.
    pub fn set(win_id: u32, data: &[u8]) -> Self {
        (lib().set_menu_fn)(win_id, data.as_ptr(), data.len() as u32);
        Self { win_id }
    }

    /// Register a callback for menu item clicks on this window.
    pub fn on_item(&self, mut f: impl FnMut(&MenuItemEvent) + 'static) {
        let (thunk, ud) = events::register(move |item_id, _| {
            // "About <App>" is added by the compositor: handled centrally.
            if item_id == super::about::APP_MENU_ABOUT {
                super::about::show_about();
                return;
            }
            f(&MenuItemEvent { item_id });
        });
        (lib().on_menu_item_fn)(self.win_id, thunk, ud);
    }

    /// Update a menu item's flags (enable/disable/check).
    pub fn update_item(&self, item_id: u32, new_flags: u32) {
        (lib().update_menu_item_fn)(self.win_id, item_id, new_flags);
    }
}

/// Builder for constructing a binary menu bar definition.
///
/// ```rust,ignore
/// let mut builder = MenuBarBuilder::new();
/// let data = builder
///     .menu("File")
///         .item(1, "New", 0)
///         .item(2, "Open...", 0)
///         .separator()
///         .item(5, "Quit", 0)
///     .end_menu()
///     .menu("Edit")
///         .item(10, "Cut", 0)
///         .item(11, "Copy", 0)
///         .item(12, "Paste", 0)
///     .end_menu()
///     .build();
/// let menu = MenuBar::set(win.id(), data);
/// menu.on_item(|e| match e.item_id { ... });
/// ```
pub struct MenuBarBuilder {
    buf: Vec<u8>,
    // Length field, prefix size and original label size for optional icons.
    icons: Vec<(usize, usize, usize)>,
    num_menus: usize,
    num_menus_offset: usize,
}

pub struct MenuBuilder {
    inner: MenuBarBuilder,
    num_items: usize,
    num_items_offset: usize,
}

impl MenuBarBuilder {
    pub fn new() -> Self {
        let mut b = MenuBarBuilder {
            buf: Vec::with_capacity(4096),
            icons: Vec::new(),
            num_menus: 0,
            num_menus_offset: 0,
        };
        b.write_u32(MENU_MAGIC);
        b.num_menus_offset = b.buf.len();
        b.write_u32(0);
        b
    }

    pub fn menu(mut self, title: &str) -> MenuBuilder {
        self.write_text(title);
        let num_items_offset = self.buf.len();
        self.write_u32(0);
        self.num_menus += 1;
        MenuBuilder {
            inner: self,
            num_items: 0,
            num_items_offset,
        }
    }

    /// A menu that Alt and the first letter of its title also open. The letter
    /// is underlined. The program no longer gets these keys, so leave it out
    /// where text fields or terminals need them.
    pub fn menu_by_letter(self, title: &str) -> MenuBuilder {
        self.menu(&alloc::format!("{title}\t"))
    }

    pub fn build(&mut self) -> &[u8] {
        let nm = self.num_menus as u32;
        self.buf[self.num_menus_offset..self.num_menus_offset + 4]
            .copy_from_slice(&nm.to_le_bytes());
        if self.buf.len() > libdesktop::menu_icons::MENU_BYTES && !self.icons.is_empty() {
            self.drop_icons();
        }
        &self.buf
    }

    /// Keep a previously valid menu intact if the added names would exceed
    /// the desktop limit. Copy the original captions and keys in one pass.
    fn drop_icons(&mut self) {
        let mut src = 0;
        let mut dst = 0;
        for (offset, prefix, len) in self.icons.drain(..) {
            self.buf.copy_within(src..offset, dst);
            dst += offset - src;
            self.buf[dst..dst + 4].copy_from_slice(&(len as u32).to_le_bytes());
            let text = offset + 4 + prefix;
            self.buf.copy_within(text..text + len, dst + 4);
            src = (text + len).next_multiple_of(4);
            dst += 4 + len;
            let padded = dst.next_multiple_of(4);
            self.buf[dst..padded].fill(0);
            dst = padded;
        }
        self.buf.copy_within(src.., dst);
        self.buf.truncate(dst + self.buf.len() - src);
    }

    fn write_u32(&mut self, val: u32) {
        self.buf.extend_from_slice(&val.to_le_bytes());
    }

    /// The menu bar refuses a menu with half a character in it.
    fn write_text(&mut self, text: &str) {
        let mut len = text.len().min(LONGEST_TEXT);
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        self.write_u32(len as u32);
        self.buf.extend_from_slice(&text.as_bytes()[..len]);
        self.buf.resize(self.buf.len().next_multiple_of(4), 0);
    }
}

impl MenuBuilder {
    pub fn item(self, item_id: u32, label: &str, flags: u32) -> Self {
        // The application and desktop can be using different languages.
        // English commands already work on every desktop.
        let caption = label.split('\t').next().unwrap_or("");
        if anyos_std::i18n::lang() != "en"
            && flags & (MENU_FLAG_CHECKED | MENU_FLAG_SEPARATOR) == 0
            && libdesktop::menu_icons::split(caption).0.is_none()
            && libdesktop::menu_icons::resolve(caption, |key| key).is_none()
        {
            if let Some(icon) = libdesktop::menu_icons::resolve(caption, anyos_std::i18n::t) {
                return self.item_with_icon(item_id, label, flags, icon);
            }
        }
        self.write_item(item_id, label, flags)
    }

    fn write_item(mut self, item_id: u32, label: &str, flags: u32) -> Self {
        self.inner.write_u32(item_id);
        self.inner.write_u32(flags);
        self.inner.write_text(label);
        self.num_items += 1;
        self
    }

    /// Name from ico.pak, independent of the language of the label.
    /// The caption and its optional tab-separated shortcut take priority.
    pub fn item_with_icon(mut self, item_id: u32, label: &str, flags: u32, icon: &str) -> Self {
        if libdesktop::menu_icons::valid_name(icon) && label.len() + icon.len() + 2 <= LONGEST_TEXT {
            self.inner.icons.push((self.inner.buf.len() + 8, icon.len() + 2, label.len()));
            self.write_item(item_id, &alloc::format!("@{icon}\x1f{label}"), flags)
        } else {
            self.write_item(item_id, label, flags)
        }
    }

    /// Item with the keys that do the same, such as "Ctrl+S". They are only
    /// shown. The program handles them itself, also F10, which otherwise
    /// opens the menu bar.
    pub fn item_with_keys(self, item_id: u32, label: &str, keys: &str, flags: u32) -> Self {
        self.item(item_id, &alloc::format!("{label}\t{keys}"), flags)
    }

    pub fn separator(self) -> Self {
        self.item(0, "", MENU_FLAG_SEPARATOR)
    }

    pub fn end_menu(mut self) -> MenuBarBuilder {
        let ni = self.num_items as u32;
        self.inner.buf[self.num_items_offset..self.num_items_offset + 4]
            .copy_from_slice(&ni.to_le_bytes());
        self.inner
    }
}
