use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};
use alloc::vec::Vec;

#[path = "tabbar/busy.rs"]
pub(crate) mod busy;

const TAB_PAD_X: i32 = 12;
const CLOSE_BTN_SIZE: i32 = 18;
const CLOSE_BTN_PAD: i32 = 8;
const TAB_FONT_SIZE: u16 = 12;
const TAB_GAP: i32 = 3;
const TAB_TOP_MARGIN: i32 = 0;
const MAX_TAB_WIDTH: i32 = 200;
const MIN_TAB_WIDTH: i32 = 80;
/// Size of the navigation / "+" buttons on the right side.
const NAV_BTN_SIZE: i32 = 30;

struct TabIcon {
    pixels: Vec<u32>,
    w: u32,
    h: u32,
}

pub struct TabBar {
    pub(crate) text_base: TextControlBase,
    /// Cached tab labels parsed from pipe-separated text.
    labels: Vec<Vec<u8>>,
    /// Optional ARGB icons aligned with `labels`.
    icons: Vec<Option<TabIcon>>,
    pub(crate) busy: busy::Busy,
    /// Which tab is hovered (-1 = none).
    hover_tab: i32,
    /// Whether the close button on the hovered tab is hovered.
    close_hovered: bool,
    /// First visible tab index when in overflow mode.
    scroll_offset: usize,
    /// Hover state for right-side buttons: -1=none, 0=scroll-left, 1=scroll-right, 2=plus
    nav_hover: i32,
    /// Whether the "+" (new-tab) button is shown.
    pub(crate) show_plus: bool,
    /// So many tabs at the start stay in place and show a pin.
    pinned: usize,
    /// The context menu of those tabs, if it is another one.
    pinned_menu: Option<crate::control::ControlId>,
    /// The tab under the last press, and its button.
    pressed: Option<usize>,
    button: u32,
}

impl TabBar {
    pub fn new(text_base: TextControlBase) -> Self {
        let mut tb = Self {
            text_base,
            labels: Vec::new(),
            icons: Vec::new(),
            busy: busy::Busy::default(),
            hover_tab: -1,
            close_hovered: false,
            scroll_offset: 0,
            nav_hover: -1,
            show_plus: false,
            pinned: 0,
            pinned_menu: None,
            pressed: None,
            button: 0,
        };
        tb.parse_labels();
        tb
    }

    /// Parse pipe-separated labels from text_base.text.
    fn parse_labels(&mut self) {
        self.labels.clear();
        if self.text_base.text.is_empty() {
            self.icons.clear();
            self.busy.truncate(0);
            return;
        }
        let text = &self.text_base.text;
        let mut start = 0;
        for i in 0..text.len() {
            if text[i] == b'|' {
                self.labels.push(text[start..i].to_vec());
                start = i + 1;
            }
        }
        self.labels.push(text[start..].to_vec());
        self.busy.truncate(self.labels.len());
        if self.icons.len() > self.labels.len() {
            self.icons.truncate(self.labels.len());
        }
        while self.icons.len() < self.labels.len() {
            self.icons.push(None);
        }
        // Clamp scroll offset
        if self.scroll_offset >= self.labels.len() {
            self.scroll_offset = 0;
        }
    }

    pub fn set_pinned(&mut self, count: usize, menu: Option<crate::control::ControlId>) {
        self.pinned_menu = menu;
        if self.pinned != count {
            self.pinned = count;
            self.ensure_active_visible();
            self.text_base.base.mark_dirty();
        }
    }

    /// The tab that was pressed last. The context menu belongs to it.
    pub fn pressed_tab(&self) -> Option<usize> {
        self.pressed.filter(|tab| *tab < self.labels.len())
    }

    /// The menu for a right click. There is none beside the tabs.
    pub fn menu(&self) -> Option<crate::control::ControlId> {
        let tab = self.pressed_tab()?;
        self.pinned_menu.filter(|_| tab < self.pinned).or(self.text_base.base.context_menu)
    }

    /// Of so many visible tabs, one can always be reached by scrolling.
    fn kept(&self, visible: usize) -> usize {
        self.pinned.min(visible.saturating_sub(1))
    }

    /// The tab at a place of the bar.
    fn tab_at(&self, place: usize, visible: usize) -> usize {
        if place < self.kept(visible) { place } else { place + self.scroll_offset }
    }

    pub fn set_tab_icon(&mut self, index: usize, data: Option<&[u32]>, w: u32, h: u32) {
        if index >= self.labels.len() {
            return;
        }
        while self.icons.len() < self.labels.len() {
            self.icons.push(None);
        }
        let icon = if let Some(data) = data {
            let expected = (w as usize).saturating_mul(h as usize);
            if w == 0 || h == 0 || expected == 0 || data.len() < expected {
                None
            } else {
                Some(TabIcon {
                    pixels: data[..expected].to_vec(),
                    w,
                    h,
                })
            }
        } else {
            None
        };
        let unchanged = match (&self.icons[index], &icon) {
            (None, None) => true,
            (Some(old), Some(new_icon)) => {
                old.w == new_icon.w && old.h == new_icon.h && old.pixels == new_icon.pixels
            }
            _ => false,
        };
        if unchanged {
            return;
        }
        self.icons[index] = icon;
        self.text_base.base.mark_dirty();
    }

    /// A tab that is at work shows a turning ring in place of its icon.
    pub fn set_busy(&mut self, tab: usize, busy: bool) {
        if tab < self.labels.len() && self.busy.set(tab, busy) {
            self.text_base.base.mark_dirty();
        }
    }

    fn has_icons(&self) -> bool {
        self.busy.any() || self.icons.iter().any(Option::is_some)
    }

    /// Compute overflow layout info (unscaled logical coords).
    /// Returns (has_overflow, show_left, show_right, visible_count, tab_width, nav_start_x).
    fn overflow_info(&self) -> (bool, bool, bool, usize, i32, i32) {
        let n = self.labels.len();
        if n == 0 {
            return (false, false, false, 0, 0, 0);
        }
        let total_w = self.text_base.base.w as i32;
        let plus_reserve = if self.show_plus {
            NAV_BTN_SIZE + TAB_GAP
        } else {
            0
        };
        let tab_area_full = total_w - plus_reserve;
        let total_gaps = TAB_GAP * (n as i32 + 1);
        let avail = tab_area_full - total_gaps;
        let natural_w = (avail / n as i32).min(MAX_TAB_WIDTH);

        if natural_w >= MIN_TAB_WIDTH {
            // No overflow — all tabs fit
            let nav_start = TAB_GAP + n as i32 * (natural_w + TAB_GAP);
            return (false, false, false, n, natural_w, nav_start);
        }

        // Overflow mode: both arrows on the right
        let arrow_reserve = (NAV_BTN_SIZE + TAB_GAP) * 2; // ◀ ▶
        let tab_area = total_w - arrow_reserve - plus_reserve;
        let visible = ((tab_area - TAB_GAP) / (MIN_TAB_WIDTH + TAB_GAP)).max(1) as usize;
        let visible = visible.min(n.saturating_sub(self.scroll_offset).max(1));
        let show_left = self.scroll_offset > 0;
        let show_right = self.scroll_offset + visible < n;

        // Distribute available width equally among visible tabs
        let tab_gaps = TAB_GAP * (visible as i32 + 1);
        let per_tab = ((tab_area - tab_gaps) / visible as i32).min(MAX_TAB_WIDTH);

        let nav_start = total_w - arrow_reserve - plus_reserve;
        (true, show_left, show_right, visible, per_tab, nav_start)
    }

    /// Compute tab rects (unscaled logical coords).
    fn tab_rects(&self) -> Vec<(i32, i32)> {
        let n = self.labels.len();
        if n == 0 {
            return Vec::new();
        }

        let (has_overflow, _, _, visible, per_tab, _) = self.overflow_info();

        if !has_overflow {
            let total_w = self.text_base.base.w as i32;
            let plus_reserve = if self.show_plus {
                NAV_BTN_SIZE + TAB_GAP
            } else {
                0
            };
            let tab_area = total_w - plus_reserve;
            let total_gaps = TAB_GAP * (n as i32 + 1);
            let avail = tab_area - total_gaps;
            let per_tab = (avail / n as i32).min(MAX_TAB_WIDTH);
            let mut rects = Vec::new();
            let mut cx = TAB_GAP;
            for _ in 0..n {
                rects.push((cx, per_tab));
                cx += per_tab + TAB_GAP;
            }
            return rects;
        }

        // Overflow mode — rects for visible tabs only
        let mut rects = Vec::new();
        let mut cx = TAB_GAP;
        for _ in 0..visible {
            rects.push((cx, per_tab));
            cx += per_tab + TAB_GAP;
        }
        rects
    }

    fn can_close(&self) -> bool {
        self.get_event_callback(crate::control::EVENT_SUBMIT).is_some()
            && (self.labels.len() > 1 || self.get_event_callback(crate::control::EVENT_NEW_TAB).is_none())
    }

    /// Find which tab (and if close button) is at the given local coordinates.
    /// Returns (tab_index or -1, is_close_btn).
    fn hit_tab(&self, lx: i32, ly: i32) -> (i32, bool) {
        if ly < 0 || ly >= self.text_base.base.h as i32 {
            return (-1, false);
        }
        let rects = self.tab_rects();
        let (has_overflow, _, _, visible, _, _) = self.overflow_info();
        let tab = |place| if has_overflow { self.tab_at(place, visible) } else { place };

        for (i, &(tx, tw)) in rects.iter().enumerate() {
            if lx >= tx && lx < tx + tw {
                let close_x = tx + tw - TAB_PAD_X - CLOSE_BTN_SIZE;
                let close_y = TAB_TOP_MARGIN
                    + (self.text_base.base.h as i32 - TAB_TOP_MARGIN - CLOSE_BTN_SIZE) / 2;
                if self.can_close()
                    && lx >= close_x
                    && lx < close_x + CLOSE_BTN_SIZE
                    && ly >= close_y
                    && ly < close_y + CLOSE_BTN_SIZE
                {
                    return (tab(i) as i32, true);
                }
                return (tab(i) as i32, false);
            }
        }
        (-1, false)
    }

    /// Check if click hits a right-side nav button.
    /// Returns: -1=miss, 0=scroll-left, 1=scroll-right, 2=plus
    fn hit_nav(&self, lx: i32, ly: i32) -> i32 {
        if ly < 0 || ly >= self.text_base.base.h as i32 {
            return -1;
        }
        let total_w = self.text_base.base.w as i32;
        let (has_overflow, _, _, _, _, _) = self.overflow_info();

        // Buttons are arranged right-to-left from the right edge:
        // [...tabs...] [◀] [▶] [+]
        let mut rx = total_w; // current right edge

        if self.show_plus {
            rx -= NAV_BTN_SIZE + TAB_GAP;
            if lx >= rx && lx < rx + NAV_BTN_SIZE {
                return 2; // plus button
            }
        }

        if has_overflow {
            // Right arrow (▶)
            rx -= NAV_BTN_SIZE + TAB_GAP;
            if lx >= rx && lx < rx + NAV_BTN_SIZE {
                return 1;
            }
            // Left arrow (◀)
            rx -= NAV_BTN_SIZE + TAB_GAP;
            if lx >= rx && lx < rx + NAV_BTN_SIZE {
                return 0;
            }
        }

        -1
    }

    /// Ensure the active tab is visible by adjusting scroll_offset.
    fn ensure_active_visible(&mut self) {
        let n = self.labels.len();
        let active = (self.text_base.base.state as usize).min(n.saturating_sub(1));
        if n == 0 {
            return;
        }
        let (has_overflow, _, _, visible, _, _) = self.overflow_info();
        if !has_overflow {
            return;
        }

        let kept = self.kept(visible);
        if active < kept {
            return;
        }
        if active < self.scroll_offset + kept {
            self.scroll_offset = active - kept;
        } else if active >= self.scroll_offset + visible {
            self.scroll_offset = active.saturating_sub(visible.saturating_sub(1));
        }
    }
}

impl Control for TabBar {
    fn recolor(&mut self, change: &crate::theme::PaletteChange) {
        for icon in self.icons.iter_mut().flatten() {
            change.symbol(&mut icon.pixels);
        }
    }

    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&crate::control::TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut crate::control::TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::TabBar
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        self.busy.advance(now)
    }

    fn set_state(&mut self, state: u32) {
        if self.text_base.base.state != state {
            self.text_base.base.state = state;
            self.ensure_active_visible();
            self.text_base.base.mark_dirty();
        }
    }

    fn set_text(&mut self, t: &[u8]) {
        self.text_base.set_text(t);
        self.parse_labels();
        self.ensure_active_visible();
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = crate::control::prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let active = b.state as usize;
        let tc = crate::theme::colors();
        self.busy.begin_picture();

        // Scaled constants
        let tab_pad_x = crate::theme::scale_i32(TAB_PAD_X);
        let close_btn_size = crate::theme::scale_i32(CLOSE_BTN_SIZE);
        let close_btn_pad = crate::theme::scale_i32(CLOSE_BTN_PAD);
        let tab_gap = crate::theme::scale_i32(TAB_GAP);
        let tab_font = crate::draw::scale_font(TAB_FONT_SIZE);
        let close_corner = crate::theme::scale(4);
        let top_margin = crate::theme::scale_i32(TAB_TOP_MARGIN);
        let max_tab_w = crate::theme::scale_i32(MAX_TAB_WIDTH);
        let nav_btn_size = crate::theme::scale_i32(NAV_BTN_SIZE);

        let style = b.style;
        // Fixed page selectors use equal, centered tabs. Preserve the document
        // layout for closable tabs, icon tabs and explicit application styles.
        let pages = !self.show_plus
            && self.get_event_callback(crate::control::EVENT_SUBMIT).is_none()
            && !self.has_icons();
        let standard = style.bg == 0 && style.active_bg == 0 && style.inactive_bg == 0
            && style.accent == 0 && style.radius == 0 && style.border == 0;
        let pages = pages && standard;
        let track_bg = if style.bg != 0 {
            style.bg
        } else {
            tc.tab_inactive_bg
        };
        let border = if style.border != 0 {
            style.border
        } else {
            tc.separator
        };
        let active_bg = if style.active_bg != 0 {
            style.active_bg
        } else {
            tc.editor_bg
        };
        let active_text = if style.active_text != 0 {
            style.active_text
        } else {
            tc.text
        };
        let inactive_bg = if style.inactive_bg != 0 {
            style.inactive_bg
        } else {
            track_bg
        };
        let inactive_text = if style.inactive_text != 0 {
            style.inactive_text
        } else {
            tc.text_secondary
        };
        let hover_bg = if style.hover_bg != 0 {
            style.hover_bg
        } else {
            crate::controls::chrome::blend(inactive_bg, tc.control_hover, 92)
        };
        let accent = if style.accent != 0 {
            style.accent
        } else {
            tc.tab_border_active
        };
        let track_corner = crate::theme::scale(if style.radius != 0 { style.radius } else { 2 })
            .min(h.saturating_sub(2) / 2);


        let (has_overflow, show_left, show_right, visible, _, _) = self.overflow_info();

        // Compute tab widths (scaled)
        let n = self.labels.len() as i32;
        let tab_h = h.saturating_sub(top_margin as u32);
        if tab_h == 0 { return; }

        crate::draw::fill_rect(surface, x, y, w, h, track_bg);
        if h > 0 {
            crate::draw::fill_rect(surface, x, y + h as i32 - 1, w, 1, border);
        }

        // Right-side nav area (both arrows + plus button)
        let plus_reserve_s = if self.show_plus {
            nav_btn_size + tab_gap
        } else {
            0
        };
        let arrow_reserve_s = if has_overflow {
            (nav_btn_size + tab_gap) * 2
        } else {
            0
        };
        let nav_area_s = arrow_reserve_s + plus_reserve_s;

        let (per_tab_w, vis_count) = if has_overflow {
            let tab_area = w as i32 - nav_area_s;
            let tab_gaps = tab_gap * (visible as i32 + 1);
            let pw = ((tab_area - tab_gaps) / visible as i32).min(max_tab_w);
            (pw, visible)
        } else if n > 0 {
            let tab_area = w as i32 - plus_reserve_s;
            let total_gaps = tab_gap * (n + 1);
            let avail = tab_area - total_gaps;
            let pw = (avail / n).min(max_tab_w);
            (pw, self.labels.len())
        } else {
            (0, 0)
        };

        // Draw tabs
        let mut cx = tab_gap;
        for vi in 0..vis_count {
            let i = if has_overflow { self.tab_at(vi, visible) } else { vi };
            if i >= self.labels.len() {
                break;
            }
            let label = &self.labels[i];

            let tab_x = x + cx;
            let tab_y = y + top_margin;
            let tab_w = per_tab_w;
            if tab_w <= 0 { break; }
            let is_active = i == active;
            let is_hovered = self.hover_tab == i as i32;

            // Tab background — flat IDE tab styling with a clear active edge.
            let tab_corner = track_corner.saturating_sub(crate::theme::scale(1));
            let tab_fill = if is_active {
                active_bg
            } else if is_hovered {
                hover_bg
            } else {
                inactive_bg
            };
            if standard {
                let inset = crate::theme::scale(3);
                let page_bg = if is_active {
                    if crate::theme::is_light() { 0xffffffff }
                    else { super::chrome::blend(track_bg, tc.text, 38) }
                } else { tab_fill };
                if !is_active && !is_hovered && i != active + 1 && vi > 0 {
                    let line = crate::theme::scale(8).min(h / 2);
                    crate::draw::fill_rect(surface, tab_x - tab_gap / 2, y + line as i32,
                        crate::theme::scale(1), h - line * 2, border);
                }
                if is_active || is_hovered {
                    crate::draw::fill_rounded_rect(
                        surface, tab_x + inset as i32, y + inset as i32,
                        (tab_w as u32).saturating_sub(2 * inset),
                        h.saturating_sub(2 * inset), crate::theme::scale(7), page_bg,
                    );
                }
            } else {
                crate::draw::fill_rounded_rect(
                    surface,
                    tab_x,
                    tab_y,
                    tab_w as u32,
                    tab_h,
                    tab_corner,
                    tab_fill,
                );
                if is_active || is_hovered {
                    crate::draw::draw_rounded_border(
                        surface,
                        tab_x,
                        tab_y,
                        tab_w as u32,
                        tab_h,
                        tab_corner,
                        if is_active { border } else { hover_bg },
                    );
                }
                if is_active && tab_w > 8 {
                    crate::draw::fill_rounded_rect(
                        surface,
                        tab_x + 4,
                        tab_y,
                        (tab_w as u32).saturating_sub(8),
                        crate::theme::scale(2).max(1),
                        1,
                        accent,
                    );
                }
            }

            // Close button
            let close_x = tab_x + tab_w - tab_pad_x - close_btn_size;
            let close_y = tab_y + (tab_h as i32 - close_btn_size) / 2;
            let closable = self.can_close();
            let pinned = i < self.pinned;
            let show_close = closable && (is_active || is_hovered || pinned);

            // Text area
            let mut text_area_left = tab_x + tab_pad_x;
            let text_area_right = if closable {
                close_x - close_btn_pad
            } else {
                tab_x + tab_w - tab_pad_x
            };
            if self.busy.is(i) && text_area_right - text_area_left >= crate::theme::scale_i32(16) {
                let place = (text_area_left - x, tab_y - y);
                text_area_left += self.busy.draw(surface, (x, y), place, tab_h, tc.text_secondary)
                    + crate::theme::scale_i32(8);
            } else if let Some(Some(icon)) = self.icons.get(i) {
                let icon_w = icon.w as i32;
                let icon_h = icon.h as i32;
                if icon_w > 0 && icon_h > 0 && text_area_right - text_area_left >= icon_w {
                    let icon_x = text_area_left;
                    let icon_y = tab_y + (tab_h as i32 - icon_h) / 2;
                    super::icon_button::blit_alpha_opacity(
                        surface,
                        icon_x,
                        icon_y,
                        icon.w,
                        icon.h,
                        &icon.pixels,
                        if is_active { 255 } else { 210 },
                    );
                    text_area_left += icon_w + crate::theme::scale_i32(6);
                }
            }
            let text_area_w = (text_area_right - text_area_left).max(0);

            let (full_tw, _) = crate::draw::text_size_at(label, tab_font);
            let text_color = if is_active {
                active_text
            } else {
                inactive_text
            };
            let text_y = if pages {
                crate::draw::caption_y(y, h, 0, tab_font)
            } else {
                crate::draw::caption_y(tab_y, tab_h, 0, tab_font)
            };

            if (full_tw as i32) <= text_area_w {
                let text_x = if pages || (standard && self.show_plus && !self.has_icons()) {
                    (tab_x + (tab_w - full_tw as i32) / 2).min(text_area_right - full_tw as i32)
                } else {
                    text_area_left
                };
                crate::draw::draw_text_sized(surface, text_x, text_y, text_color, label, tab_font);
            } else {
                // Truncate with "..."
                let (dots_w, _) = crate::draw::text_size_at(b"...", tab_font);
                let max_text_w = (text_area_w - dots_w as i32).max(0) as u32;
                let mut fit_len = 0usize;
                for end in 1..=label.len() {
                    if end < label.len() && label[end] & 0xC0 == 0x80 {
                        continue;
                    }
                    if crate::draw::text_size_at(&label[..end], tab_font).0 > max_text_w {
                        break;
                    }
                    fit_len = end;
                }
                let (trunc_w, _) = if fit_len > 0 {
                    crate::draw::text_size_at(&label[..fit_len], tab_font)
                } else {
                    (0, 0)
                };
                let text_x = text_area_left;
                if fit_len > 0 {
                    crate::draw::draw_text_sized(
                        surface,
                        text_x,
                        text_y,
                        text_color,
                        &label[..fit_len],
                        tab_font,
                    );
                }
                crate::draw::draw_text_sized(
                    surface,
                    text_x + trunc_w as i32,
                    text_y,
                    text_color,
                    b"...",
                    tab_font,
                );
            }

            // Draw close button
            if show_close {
                let close_hover = is_hovered && self.close_hovered;
                if close_hover {
                    crate::controls::chrome::draw_surface(
                        surface,
                        close_x,
                        close_y,
                        close_btn_size as u32,
                        close_btn_size as u32,
                        close_corner,
                        crate::controls::chrome::neutral_palette(true, false, false),
                    );
                }
                let fg = if close_hover {
                    tc.text
                } else {
                    tc.text_secondary
                };
                super::chrome::draw_symbol(
                    surface, close_x + close_btn_size / 2, close_y + close_btn_size / 2,
                    if pinned { super::chrome::Symbol::Pin } else { super::chrome::Symbol::Close }, fg,
                );
            }

            cx += tab_w + tab_gap;
        }

        // Position and hit testing use the same logical slot widths.
        let mut bx = x + w as i32;
        let mut nav = |index, symbol, enabled| {
            bx -= nav_btn_size + tab_gap;
            let cx = bx + nav_btn_size / 2;
            let cy = y + h as i32 / 2;
            let hot = self.nav_hover == index && enabled;
            if hot {
                let side = h.saturating_sub(crate::theme::scale(6)).min(nav_btn_size as u32);
                crate::draw::fill_rounded_rect(surface, cx - side as i32 / 2,
                    cy - side as i32 / 2, side, side, crate::theme::scale(7).min(side / 2), hover_bg);
            }
            let color = if !enabled { tc.text_disabled } else if hot || index == 2 { tc.text } else { tc.text_secondary };
            super::chrome::draw_symbol(surface, cx, cy, symbol, color);
        };
        use super::chrome::Symbol;
        if self.show_plus { nav(2, Symbol::Plus, true); }
        if has_overflow {
            nav(1, Symbol::Right, show_right);
            nav(0, Symbol::Left, show_left);
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse {
        let (tab, _) = self.hit_tab(lx, ly);
        self.pressed = usize::try_from(tab).ok().filter(|_| self.hit_nav(lx, ly) < 0);
        self.button = button;
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        // Check right-side nav buttons first
        let nav = self.hit_nav(lx, ly);
        if nav == 0 {
            // Scroll left
            if self.scroll_offset > 0 {
                self.scroll_offset -= 1;
                self.text_base.base.mark_dirty();
            }
            return EventResponse::CONSUMED;
        } else if nav == 1 {
            // Scroll right
            let (_, _, _, visible, _, _) = self.overflow_info();
            if self.scroll_offset + visible < self.labels.len() {
                self.scroll_offset += 1;
                self.text_base.base.mark_dirty();
            }
            return EventResponse::CONSUMED;
        } else if nav == 2 {
            // Preserve legacy submit-only clients.
            return if self.get_event_callback(crate::control::EVENT_NEW_TAB).is_some() {
                EventResponse::CLICK
            } else {
                EventResponse::SUBMIT
            };
        }

        let (tab, is_close) = self.hit_tab(lx, ly);
        if tab < 0 {
            return EventResponse::IGNORED;
        }
        // The middle button closes, too.
        let middle = self.button & 4 != 0;
        if middle && (!self.can_close() || (tab as usize) < self.pinned) {
            return EventResponse::CONSUMED;
        }
        self.text_base.base.state = tab as u32;
        if is_close || middle {
            EventResponse::SUBMIT
        } else {
            EventResponse::CHANGED
        }
    }

    fn handle_double_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        // Only allow double-click events on actual tabs (for rename etc.),
        // NOT on overflow arrows or the plus button.
        let nav = self.hit_nav(lx, ly);
        if nav >= 0 {
            return EventResponse::CONSUMED; // swallow — no EVENT_DOUBLE_CLICK fires
        }
        let (tab, _) = self.hit_tab(lx, ly);
        if tab < 0 {
            return EventResponse::CONSUMED; // empty area — swallow
        }
        // Double-click on a tab: let EVENT_DOUBLE_CLICK fire (IGNORED = not consumed)
        EventResponse::IGNORED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        let nav = self.hit_nav(lx, ly);
        let (tab, is_close) = self.hit_tab(lx, ly);
        let changed =
            tab != self.hover_tab || is_close != self.close_hovered || nav != self.nav_hover;
        self.hover_tab = tab;
        self.close_hovered = is_close;
        self.nav_hover = nav;
        if changed {
            EventResponse::CONSUMED
        } else {
            EventResponse::IGNORED
        }
    }

    fn handle_mouse_leave(&mut self) {
        self.hover_tab = -1;
        self.close_hovered = false;
        self.nav_hover = -1;
        self.text_base.base.mark_dirty();
    }
}
