use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};

/// Height of a normal menu item in pixels.
const ITEM_H: i32 = 28;
/// Height of a divider separator in pixels.
const DIVIDER_H: i32 = 9;
/// Top/bottom padding inside the menu.
const MENU_PAD: i32 = 5;
const FONT_SIZE: u16 = 13;
const TEXT_PAD: i32 = 14;

/// Icon size in logical pixels for menu items with icons.
const ICON_SZ: i32 = 20;
/// Hidden prefix for disabled items. Format: "\x1DLabel".
const DISABLED_PREFIX: u8 = 0x1D;

/// A divider item is exactly the text "-".
fn is_divider(item: &[u8]) -> bool {
    item == b"-"
}

/// Extract icon path and label from an item that may contain \x1F separator.
/// Format: "icon_path\x1Flabel" → (icon_path, label). No \x1F → (empty, full item).
fn split_icon_label(item: &[u8]) -> (&[u8], &[u8]) {
    if let Some(pos) = item.iter().position(|&b| b == 0x1F) {
        (&item[..pos], &item[pos + 1..])
    } else {
        (&[], item)
    }
}

fn strip_disabled_prefix(item: &[u8]) -> (&[u8], bool) {
    if item.first().copied() == Some(DISABLED_PREFIX) {
        (&item[1..], true)
    } else {
        (item, false)
    }
}

/// Load an .ico file at a preferred size, returning (pixels, w, h).
fn load_icon_pixels(path: &str, preferred_size: u32) -> (alloc::vec::Vec<u32>, u32, u32) {
    let data = match read_file_raw(path) {
        Some(d) => d,
        None => return (alloc::vec::Vec::new(), 0, 0),
    };
    // Try ICO format first
    if let Some(info) = libimage_client::probe_ico_size(&data, preferred_size) {
        let count = (info.width * info.height) as usize;
        let mut pixels = alloc::vec![0u32; count];
        let mut scratch = alloc::vec![0u8; info.scratch_needed as usize];
        if libimage_client::decode_ico_size(&data, preferred_size, &mut pixels, &mut scratch)
            .is_ok()
        {
            return (pixels, info.width, info.height);
        }
    }
    // Fallback: try as regular image (PNG/BMP)
    if let Some(info) = libimage_client::probe(&data) {
        let count = (info.width * info.height) as usize;
        let mut pixels = alloc::vec![0u32; count];
        let mut scratch = alloc::vec![0u8; info.scratch_needed as usize];
        if libimage_client::decode(&data, &mut pixels, &mut scratch).is_ok() {
            return (pixels, info.width, info.height);
        }
    }
    (alloc::vec::Vec::new(), 0, 0)
}

/// Read a reasonably small icon file into memory.
fn read_file_raw(path: &str) -> Option<alloc::vec::Vec<u8>> {
    use anyos_std::fs::{File, Read};

    let mut file = File::open(path).ok()?;
    let size = file
        .metadata()
        .ok()
        .map(|meta| meta[1] as usize)
        .unwrap_or(0);
    if size == 0 || size > 256 * 1024 {
        return None;
    }
    let mut data = alloc::vec![0u8; size];
    let n = file.read(&mut data).ok()?;
    if n > 0 && n <= size {
        data.truncate(n);
        Some(data)
    } else {
        None
    }
}

pub struct ContextMenu {
    pub(crate) text_base: TextControlBase,
    hovered_item: u32,
    /// Snapshot of the toolbar owner and original control IDs, one per row.
    pub(crate) toolbar: Option<(u32, alloc::vec::Vec<super::toolbar::Target>)>,
    /// Height of all items. The control is lower if they do not fit on screen.
    content: i32,
    /// Hidden part above.
    scroll: i32,
    /// Last place of the pointer, as scrolling moves the rows below it.
    pointer_y: Option<i32>,
    /// Whether any item has an icon (detected on recompute_size).
    has_icons: bool,
    natural_width: u32,
    mask_side: u32,
    masks: alloc::vec::Vec<Option<alloc::rc::Rc<[u32]>>>,
    typed: crate::type_ahead::TypeAhead,
    /// Cached icon pixels: Vec of (pixels, w, h) per item. Empty vec = no icon.
    icon_cache: alloc::vec::Vec<(alloc::vec::Vec<u32>, u32, u32)>,
}

impl ContextMenu {
    pub fn new(text_base: TextControlBase) -> Self {
        let mut cm = Self {
            text_base,
            hovered_item: u32::MAX,
            toolbar: None,
            content: 0,
            scroll: 0,
            pointer_y: None,
            has_icons: false,
            natural_width: 0,
            mask_side: 0,
            masks: alloc::vec::Vec::new(),
            typed: Default::default(),
            icon_cache: alloc::vec::Vec::new(),
        };
        cm.text_base.base.visible = false;
        cm.recompute_size();
        cm
    }

    pub(super) fn toolbar_capacity() -> usize {
        let (_, h) = crate::compositor::screen_size();
        // Leave room for the popup shadow, menu padding and desktop bar.
        let available = crate::theme::unscale_u32(h).saturating_sub(64 + 2 * MENU_PAD as u32);
        (available / ITEM_H as u32).max(4) as usize
    }

    pub(super) fn set_toolbar(
        &mut self,
        owner: u32,
        ids: alloc::vec::Vec<super::toolbar::Target>,
        icons: alloc::vec::Vec<(alloc::vec::Vec<u32>, u32, u32)>,
    ) {
        self.toolbar = Some((owner, ids));
        if icons.iter().any(|(pixels, _, _)| !pixels.is_empty()) {
            self.has_icons = true;
            self.icon_cache = icons;
            self.natural_width += ICON_SZ as u32 + 8;
        }
    }

    /// Lists of values share the popup control but their rows are not commands.
    pub(crate) fn prepare_commands(&mut self, available: u32) {
        self.load_commands();
        self.text_base.base.w = self.natural_width.min(available);
    }

    fn load_commands(&mut self) {
        let side = crate::theme::scale(ICON_SZ as u32);
        if self.toolbar.is_some() || (self.mask_side == side && !self.masks.is_empty()) {
            return;
        }
        let captions = self.text_base.text.split(|&b| b == b'|').map(|item| {
            let (item, _) = strip_disabled_prefix(item);
            let (path, _) = split_icon_label(item);
            if is_divider(item) || (!path.is_empty() && !path.starts_with(b"@")) {
                return "";
            }
            core::str::from_utf8(item).unwrap_or("")
        });
        self.mask_side = side;
        self.masks = libdesktop::menu_icons::masks(captions, |key| {
            core::str::from_utf8(crate::dialogs::tr(key)).unwrap_or(key)
        }, |name| {
            let mut pixels = alloc::vec![0; (side * side) as usize];
            libimage_client::iconpack_render_cached(name, false, side, 0xffffffff, &mut pixels)
                .ok().map(|_| pixels)
        });
        if !self.has_icons && self.masks.iter().any(Option::is_some) {
            self.has_icons = true;
            self.natural_width += ICON_SZ as u32 + 8;
        }
    }

    /// Recompute w/h from pipe-separated item text. Detect and load icons.
    fn recompute_size(&mut self) {
        let fs = crate::draw::scale_font(FONT_SIZE);
        let items = self.text_base.text.split(|&b| b == b'|');
        self.masks.clear();
        self.has_icons = false;
        self.icon_cache.clear();
        let mut max_w = 0u32;
        let mut total_h = MENU_PAD * 2;
        for item in items {
            if is_divider(item) {
                total_h += DIVIDER_H;
                self.icon_cache.push((alloc::vec::Vec::new(), 0, 0));
            } else {
                let (item, _disabled) = strip_disabled_prefix(item);
                let (icon_path, label) = split_icon_label(item);
                let (tw, _) = crate::draw::text_size_at(label, fs);
                if tw > max_w {
                    max_w = tw;
                }
                total_h += ITEM_H;
                // Load icon if path is present
                // Filtered combo boxes encode their original index in this field.
                if !icon_path.is_empty() && !icon_path.starts_with(b"@") && !icon_path.iter().all(u8::is_ascii_digit) {
                    self.has_icons = true;
                    if let Ok(path_str) = core::str::from_utf8(icon_path) {
                        let pixels =
                            load_icon_pixels(path_str, crate::theme::scale(ICON_SZ as u32));
                        self.icon_cache.push(pixels);
                    } else {
                        self.icon_cache.push((alloc::vec::Vec::new(), 0, 0));
                    }
                } else {
                    self.icon_cache.push((alloc::vec::Vec::new(), 0, 0));
                }
            }
        }
        let icon_extra = if self.has_icons {
            ICON_SZ as u32 + 8
        } else {
            0
        };
        self.text_base.base.w =
            (crate::theme::unscale_u32(max_w) + icon_extra + 2 * TEXT_PAD as u32).max(148);
        self.natural_width = self.text_base.base.w;
        self.content = total_h.max(MENU_PAD * 2);
        self.scroll = 0;
        self.text_base.base.h = self.content as u32;
    }

    pub(crate) fn content_height(&self) -> u32 {
        self.content as u32
    }

    /// Limit the height before the menu opens and show the current item.
    pub(crate) fn fit(&mut self, height: u32) {
        self.text_base.base.h = height.min(self.content as u32);
        self.scroll = 0;
        self.pointer_y = None;
        self.hovered_item = u32::MAX;
        self.reveal(self.text_base.base.state);
    }

    fn reveal(&mut self, item: u32) {
        let heights = self.items().map(|t| if is_divider(t) { DIVIDER_H } else { ITEM_H });
        let (mut top, mut height) = (0, None);
        for (i, h) in heights.enumerate() {
            if i as u32 == item {
                height = Some(h);
                break;
            }
            top += h;
        }
        let Some(h) = height else { return };
        self.scroll = crate::popup_layout::reveal(
            self.scroll,
            self.text_base.base.h as i32,
            self.content,
            top,
            top + h + 2 * MENU_PAD,
        );
    }

    fn items(&self) -> impl Iterator<Item = &[u8]> {
        self.text_base.text.split(|&b| b == b'|')
    }

    fn item_enabled(item: &[u8]) -> bool {
        !is_divider(item) && !strip_disabled_prefix(item).1
    }

    fn selectable(&self) -> impl Iterator<Item = u32> + '_ {
        self.items()
            .enumerate()
            .filter_map(|(i, item)| Self::item_enabled(item).then_some(i as u32))
    }

    /// Select the entry that starts with the typed text.
    fn type_ahead(&mut self, c: char, now: u32) -> Option<u32> {
        let current = self.active_item();
        let mut typed = core::mem::take(&mut self.typed);
        let rows = self.selectable().zip(self.items().filter(|item| Self::item_enabled(item)));
        let rows: alloc::vec::Vec<(u32, &str)> = rows
            .map(|(i, item)| {
                let label = split_icon_label(strip_disabled_prefix(item).0).1;
                (i, core::str::from_utf8(label).unwrap_or(""))
            })
            .collect();
        let found = typed.find(c, now, if current == u32::MAX { 0 } else { current }, rows.iter().copied());
        self.typed = typed;
        found
    }

    fn active_item(&self) -> u32 {
        if self.hovered_item == u32::MAX {
            self.text_base.base.state
        } else {
            self.hovered_item
        }
    }

    fn move_selection(&self, down: bool) -> Option<u32> {
        let current = self.active_item();
        if down {
            self.selectable()
                .find(|&i| i > current)
                .or_else(|| self.selectable().next())
        } else {
            self.selectable()
                .take_while(|&i| i < current)
                .last()
                .or_else(|| self.selectable().last())
        }
    }

    /// Map a local Y coordinate to an item index, returning None for dividers or out-of-bounds.
    fn item_at_y(&self, ly: i32) -> Option<u32> {
        if ly < 0 || ly >= self.text_base.base.h as i32 {
            return None;
        }
        let items = self.items();
        let mut cur_y = MENU_PAD - self.scroll;
        for (i, item) in items.enumerate() {
            let h = if is_divider(item) { DIVIDER_H } else { ITEM_H };
            if ly >= cur_y && ly < cur_y + h {
                return if !Self::item_enabled(item) {
                    None
                } else {
                    Some(i as u32)
                };
            }
            cur_y += h;
        }
        None
    }
}

impl Control for ContextMenu {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::ContextMenu
    }

    fn set_text(&mut self, t: &[u8]) {
        if let Some(tb) = self.text_base_mut() {
            tb.set_text(t);
        }
        self.recompute_size();
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);
        let tc = crate::theme::colors();

        let items = self.items();
        let corner = crate::theme::scale(10);
        let menu_pad = crate::theme::scale_i32(MENU_PAD);
        let item_h = crate::theme::scale_i32(ITEM_H);
        let divider_h = crate::theme::scale_i32(DIVIDER_H);
        let fs = crate::draw::scale_font(FONT_SIZE);

        // Shadow for popup depth
        crate::draw::draw_shadow_rounded_rect(
            surface,
            x,
            y,
            w,
            h,
            corner as i32,
            0,
            crate::theme::scale_i32(3),
            crate::theme::scale_i32(12),
            80,
        );

        // Opaque background + border
        crate::draw::fill_rounded_rect(surface, x, y, w, h, corner, tc.card_bg);
        crate::draw::draw_rounded_border(surface, x, y, w, h, corner, tc.card_border);

        let mut tinted = alloc::vec::Vec::new();
        // Render each item
        let item_pad_x = crate::theme::scale_i32(MENU_PAD);
        let text_pad_x = crate::theme::scale_i32(TEXT_PAD);
        let text_pad_y = crate::draw::caption_y(0, item_h as u32, 0, fs);
        let divider_pad_x = crate::theme::scale_i32(8);
        let highlight_corner = crate::theme::scale(6);
        // Only the rows between the rounded edges, as a long list scrolls.
        let whole = surface;
        let clipped = surface.with_clip(x, y + 1, w, h.saturating_sub(2));
        let surface = &clipped;
        let mut iy = y + menu_pad - crate::theme::scale_i32(self.scroll);
        for (i, item_text) in items.enumerate() {
            if is_divider(item_text) {
                // Draw a thin horizontal line as divider
                let line_y = iy + divider_h / 2;
                let line_w = if w > (divider_pad_x as u32 * 2) {
                    w - divider_pad_x as u32 * 2
                } else {
                    1
                };
                crate::draw::fill_rect(
                    surface,
                    x + divider_pad_x,
                    line_y,
                    line_w,
                    1,
                    tc.card_border,
                );
                iy += divider_h;
            } else {
                let (item_text, disabled) = strip_disabled_prefix(item_text);
                // Highlight hovered or keyboard-selected item
                let highlighted = !disabled && i as u32 == self.active_item();
                if highlighted {
                    // Beside the scroll thumb, if there is one
                    let bar = if self.content > b.h as i32 { crate::theme::scale(5) } else { 0 };
                    let hl_w = w.saturating_sub(item_pad_x as u32 * 2 + bar).max(1);
                    crate::draw::fill_rounded_rect(
                        surface,
                        x + item_pad_x,
                        iy,
                        hl_w,
                        item_h as u32,
                        highlight_corner,
                        tc.accent,
                    );
                }

                // Split icon path and label
                let (_icon_path, label) = split_icon_label(item_text);
                let icon_offset = if self.has_icons {
                    crate::theme::scale_i32(ICON_SZ + 8)
                } else {
                    0
                };

                let text_color = if disabled {
                    tc.text_disabled
                } else if highlighted {
                    super::chrome::contrast_text(tc.accent)
                } else {
                    tc.text
                };
                if let Some(Some(mask)) = self.masks.get(i) {
                    let side = crate::theme::scale(ICON_SZ as u32);
                    let top = iy + (item_h - side as i32) / 2;
                    tinted.clear();
                    tinted.extend(mask.iter().map(|p| {
                        (p & 0xff000000) | (text_color & 0xffffff)
                    }));
                    crate::draw::blit_argb_scaled(
                        surface, x + text_pad_x, top, side, side, self.mask_side, self.mask_side, &tinted,
                    );
                } else if i < self.icon_cache.len() {
                    let (ref pixels, iw, ih) = self.icon_cache[i];
                    if !pixels.is_empty() && iw > 0 && ih > 0 {
                        let icon_sz = crate::theme::scale(ICON_SZ as u32);
                        let icon_x = x + text_pad_x;
                        let icon_y = iy + (item_h - icon_sz as i32) / 2;
                        crate::draw::blit_argb_scaled(
                            surface, icon_x, icon_y, icon_sz, icon_sz, iw, ih, pixels,
                        );
                    }
                }

                // Item text (offset by icon width if icons are present)
                if !label.is_empty() {
                    let shortened;
                    let label = if b.w < self.natural_width {
                        let space = w.saturating_sub((text_pad_x * 2 + icon_offset) as u32);
                        shortened = crate::dialogs::layout::shorten(
                            core::str::from_utf8(label).unwrap_or(""), space,
                            |s| crate::draw::text_size_at(s.as_bytes(), fs).0,
                        );
                        shortened.as_bytes()
                    } else {
                        label
                    };
                    crate::draw::draw_text_sized(
                        surface,
                        x + text_pad_x + icon_offset,
                        iy + text_pad_y,
                        text_color,
                        label,
                        fs,
                    );
                }
                iy += item_h;
            }
        }

        let view = b.h as i32;
        if self.content > view {
            let track = view - 2 * MENU_PAD;
            let thumb = (track * view / self.content).max(24).min(track);
            let top = MENU_PAD + (track - thumb) * self.scroll / (self.content - view);
            let bar = crate::theme::scale(4);
            crate::draw::fill_rounded_rect(
                whole,
                x + w as i32 - crate::theme::scale_i32(3) - bar as i32,
                y + crate::theme::scale_i32(top),
                bar,
                crate::theme::scale(thumb as u32),
                bar / 2,
                tc.scrollbar,
            );
        }
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let hidden = (self.content - self.text_base.base.h as i32).max(0);
        let scroll = (self.scroll - delta * 2 * ITEM_H).clamp(0, hidden);
        if scroll != self.scroll {
            self.scroll = scroll;
            if let Some(y) = self.pointer_y {
                self.hovered_item = self.item_at_y(y).unwrap_or(u32::MAX);
            }
            self.text_base.base.mark_dirty();
        }
        EventResponse::CONSUMED
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn handle_mouse_move(&mut self, _lx: i32, ly: i32) -> EventResponse {
        self.pointer_y = Some(ly);
        let new_hover = self.item_at_y(ly).unwrap_or(u32::MAX);
        if new_hover != self.hovered_item {
            self.hovered_item = new_hover;
            self.text_base.base.mark_dirty();
        }
        EventResponse::CONSUMED
    }

    fn handle_mouse_leave(&mut self) {
        self.pointer_y = None;
        if self.hovered_item != u32::MAX {
            self.hovered_item = u32::MAX;
            self.text_base.base.mark_dirty();
        }
    }

    fn handle_click(&mut self, _lx: i32, ly: i32, _button: u32) -> EventResponse {
        if let Some(item_idx) = self.item_at_y(ly) {
            self.text_base.base.state = item_idx;
            // Hide after selection
            self.text_base.base.visible = false;
            self.hovered_item = u32::MAX;
            EventResponse::CLICK
        } else {
            // Clicked on divider or out of bounds — ignore
            EventResponse::CONSUMED
        }
    }

    fn handle_blur(&mut self) {
        self.text_base.base.focused = false;
        // Hide context menu when focus leaves
        self.text_base.base.visible = false;
        self.hovered_item = u32::MAX;
        self.text_base.base.mark_dirty();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn handle_focus(&mut self) {
        self.text_base.base.focused = true;
        let first = self.selectable().next();
        if let Some(first) = first {
            self.text_base.base.state = first;
        }
        self.text_base.base.mark_dirty();
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, _modifiers: u32) -> EventResponse {
        use crate::control::*;
        let now = crate::syscall::uptime_ms();
        let next = match keycode {
            KEY_UP | KEY_DOWN => self.move_selection(keycode == KEY_DOWN),
            KEY_HOME => self.selectable().next(),
            KEY_END => self.selectable().last(),
            KEY_ESCAPE => {
                self.handle_blur();
                return EventResponse::CONSUMED;
            }
            _ if char_code == b' ' as u32 && self.typed.active(now) => self.type_ahead(' ', now),
            _ if keycode == KEY_ENTER || keycode == KEY_SPACE || char_code == b' ' as u32 => {
                let idx = self.active_item();
                if self.selectable().any(|i| i == idx) {
                    self.text_base.base.state = idx;
                    self.text_base.base.visible = false;
                    self.hovered_item = u32::MAX;
                    return EventResponse::CLICK;
                }
                return EventResponse::CONSUMED;
            }
            _ => match char::from_u32(char_code).filter(|c| !c.is_control()) {
                Some(c) => self.type_ahead(c, now),
                None => return EventResponse::IGNORED,
            },
        };
        if let Some(next) = next {
            self.text_base.base.state = next;
            self.hovered_item = u32::MAX;
            self.reveal(next);
            self.text_base.base.mark_dirty();
        }
        EventResponse::CONSUMED
    }
}
