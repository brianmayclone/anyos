//! TreeView — hierarchical tree control with expand/collapse, icons, and selection.

use crate::control::{Control, ControlBase, ControlId, ControlKind, EventResponse};
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;

/// A single node in the tree.
pub(crate) struct TreeNode {
    pub text: Vec<u8>,
    pub parent: Option<usize>,          // None = root-level node
    pub depth: u16,                     // cached indentation depth
    pub expanded: bool,                 // expanded/collapsed state
    pub has_children: bool,             // cached: true if any node has this as parent
    pub icon_pixels: Option<Rc<[u32]>>, // shared ARGB icon pixels
    pub icon_w: u16,
    pub icon_h: u16,
    pub style: u32,      // bit0=bold
    pub text_color: u32, // 0 = use default theme color
    pub menu: Option<ControlId>, // instead of the menu of the whole tree
}

pub struct TreeView {
    pub(crate) base: ControlBase,
    nodes: Vec<TreeNode>,
    pub(crate) selected_node: Option<usize>,
    hovered_node: Option<usize>,
    scroll_y: i32,
    focused: bool,
    pub(crate) indent_width: u32, // pixels per depth level, default 20
    pub(crate) row_height: u32,   // default 24
    pub(crate) icon_size: u32,    // default 16
}

impl TreeView {
    pub fn new(base: ControlBase) -> Self {
        Self {
            base,
            nodes: Vec::new(),
            selected_node: None,
            hovered_node: None,
            scroll_y: 0,
            focused: false,
            indent_width: 20,
            row_height: 24,
            icon_size: 16,
        }
    }

    // ── Node API ──────────────────────────────────────────────────────

    /// Add a node. `parent_index` = None for root, Some(idx) for child.
    /// Returns the index of the new node.
    pub fn add_node(&mut self, parent: Option<usize>, text: &[u8]) -> usize {
        let depth = if let Some(p) = parent {
            if p < self.nodes.len() {
                self.nodes[p].has_children = true;
                self.nodes[p].depth + 1
            } else {
                0
            }
        } else {
            0
        };
        let idx = self.nodes.len();
        self.nodes.push(TreeNode {
            text: text.to_vec(),
            parent,
            depth,
            expanded: true, // default expanded
            has_children: false,
            icon_pixels: None,
            icon_w: 0,
            icon_h: 0,
            style: 0,
            text_color: 0,
            menu: None,
        });
        self.base.mark_dirty();
        idx
    }

    /// Remove a node and all its descendants. Fixes parent indices and selection.
    pub fn remove_node(&mut self, index: usize) {
        if index >= self.nodes.len() {
            return;
        }

        let old_len = self.nodes.len();
        let mut to_remove = vec![false; old_len];
        to_remove[index] = true;

        // Mark all descendants
        loop {
            let mut changed = false;
            for i in 0..old_len {
                if to_remove[i] {
                    continue;
                }
                if let Some(p) = self.nodes[i].parent {
                    if p < old_len && to_remove[p] {
                        to_remove[i] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }

        // Build old-to-new index mapping
        let mut new_indices = vec![0usize; old_len];
        let mut new_idx = 0usize;
        for i in 0..old_len {
            if !to_remove[i] {
                new_indices[i] = new_idx;
                new_idx += 1;
            }
        }

        // Remove marked nodes (reverse order to preserve indices during removal)
        for i in (0..old_len).rev() {
            if to_remove[i] {
                self.nodes.remove(i);
            }
        }

        // Fix parent indices after removal
        for node in &mut self.nodes {
            if let Some(p) = node.parent {
                node.parent = Some(new_indices[p]);
            }
        }

        // Rebuild has_children flags
        for i in 0..self.nodes.len() {
            self.nodes[i].has_children = false;
        }
        for i in 0..self.nodes.len() {
            if let Some(p) = self.nodes[i].parent {
                if p < self.nodes.len() {
                    self.nodes[p].has_children = true;
                }
            }
        }

        // Fix selection
        if let Some(sel) = self.selected_node {
            if sel < old_len && to_remove[sel] {
                self.selected_node = None;
            } else if sel < old_len {
                self.selected_node = Some(new_indices[sel]);
                self.base.state = new_indices[sel] as u32;
            } else {
                self.selected_node = None;
            }
        }

        self.base.mark_dirty();
    }

    /// Get node text.
    pub fn node_text(&self, index: usize) -> &[u8] {
        if index < self.nodes.len() {
            &self.nodes[index].text
        } else {
            &[]
        }
    }

    /// Set node text.
    pub fn set_node_text(&mut self, index: usize, text: &[u8]) {
        if index < self.nodes.len() {
            self.nodes[index].text.clear();
            self.nodes[index].text.extend_from_slice(text);
            self.base.mark_dirty();
        }
    }

    /// Set node icon pixels (ARGB).
    pub fn set_node_icon(&mut self, index: usize, pixels: &[u32], w: u16, h: u16) {
        self.set_shared_icon(index, Rc::from(pixels), w, h);
    }

    /// Reuse a single raster for entries with the same system symbol.
    pub(crate) fn set_shared_icon(&mut self, index: usize, pixels: Rc<[u32]>, w: u16, h: u16) {
        if index < self.nodes.len() && !pixels.is_empty() {
            self.nodes[index].icon_pixels = Some(pixels);
            self.nodes[index].icon_w = w;
            self.nodes[index].icon_h = h;
            self.base.mark_dirty();
        }
    }

    /// Set node style (bit0=bold).
    pub fn set_node_style(&mut self, index: usize, style: u32) {
        if index < self.nodes.len() {
            self.nodes[index].style = style;
            self.base.mark_dirty();
        }
    }

    /// Set node text color (0 = theme default).
    pub fn set_node_text_color(&mut self, index: usize, color: u32) {
        if index < self.nodes.len() {
            self.nodes[index].text_color = color;
            self.base.mark_dirty();
        }
    }

    /// Set expanded/collapsed state for a node.
    pub fn set_expanded(&mut self, index: usize, expanded: bool) {
        if index < self.nodes.len() {
            self.nodes[index].expanded = expanded;
            self.base.mark_dirty();
        }
    }

    /// Check if a node is expanded.
    pub fn is_expanded(&self, index: usize) -> bool {
        if index < self.nodes.len() {
            self.nodes[index].expanded
        } else {
            false
        }
    }

    /// Get selected node index.
    pub fn selected(&self) -> Option<usize> {
        self.selected_node
    }

    pub fn set_node_menu(&mut self, index: usize, menu: Option<ControlId>) {
        if let Some(node) = self.nodes.get_mut(index) {
            node.menu = menu;
        }
    }

    /// Context menu of the row under the pointer.
    pub fn hovered_menu(&self) -> Option<ControlId> {
        self.nodes.get(self.hovered_node?)?.menu
    }

    /// Resolve a local logical point against the visible rows at this instant.
    pub(crate) fn node_at(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || x as u32 >= self.base.w || y < 1 || y as u32 >= self.base.h.saturating_sub(1) {
            return None;
        }
        let row = (y as u32 - 1 + self.scroll_y as u32) / self.row_height.max(1);
        self.visible_nodes().nth(row as usize)
    }

    /// Get the currently hovered visible node index.
    pub fn hovered(&self) -> Option<usize> {
        self.hovered_node
    }

    /// Set selected node.
    pub fn set_selected(&mut self, index: Option<usize>) {
        if self.selected_node != index {
            self.selected_node = index;
            // Applications read it from there.
            if let Some(index) = index {
                self.base.state = index as u32;
            }
            self.base.mark_dirty();
        }
    }

    /// Clear all nodes.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.selected_node = None;
        self.hovered_node = None;
        self.scroll_y = 0;
        self.base.mark_dirty();
    }

    pub fn scroll(&self) -> i32 {
        self.scroll_y
    }

    /// Goes back to a place after the nodes were made anew.
    pub fn set_scroll(&mut self, scroll: i32) {
        let most = self.content_height() as i32 - (self.base.h as i32 - 2);
        self.scroll_y = scroll.min(most).max(0);
        self.base.mark_dirty();
    }

    /// Get the total number of nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    // ── Internal helpers ──────────────────────────────────────────────

    /// Check if all ancestors of a node are expanded.
    fn is_ancestor_chain_expanded(&self, index: usize) -> bool {
        let mut current = self.nodes[index].parent;
        while let Some(parent_idx) = current {
            if parent_idx >= self.nodes.len() {
                return false;
            }
            if !self.nodes[parent_idx].expanded {
                return false;
            }
            current = self.nodes[parent_idx].parent;
        }
        true
    }

    /// Get indices of all visible nodes (ancestors all expanded).
    fn visible_nodes(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.nodes.len()).filter(|&i| self.is_ancestor_chain_expanded(i))
    }

    fn content_height(&self) -> u32 {
        self.visible_nodes().count() as u32 * self.row_height
    }

    /// Clamp scroll_y to valid range.
    fn clamp_scroll(&mut self) {
        let visible_h = self.base.h.saturating_sub(2) as i32; // -2 for border
        let content_h = self.content_height() as i32;
        let max_scroll = (content_h - visible_h).max(0);
        self.scroll_y = self.scroll_y.max(0).min(max_scroll);
    }

    /// Ensure the selected node is visible by scrolling.
    fn ensure_selected_visible(&mut self) {
        if let Some(sel) = self.selected_node {
            let pos = self.visible_nodes().position(|i| i == sel);
            if let Some(vis_idx) = pos {
                let row_y = vis_idx as i32 * self.row_height as i32;
                let visible_h = self.base.h.saturating_sub(2) as i32;
                if row_y < self.scroll_y {
                    self.scroll_y = row_y;
                } else if row_y + self.row_height as i32 > self.scroll_y + visible_h {
                    self.scroll_y = row_y + self.row_height as i32 - visible_h;
                }
                self.clamp_scroll();
            }
        }
    }
}

/// A symbol of one colour in another one. Pictures stay as they are.
fn recoloured_symbol(pixels: &[u32], color: u32) -> Option<Vec<u32>> {
    let own = pixels.iter().max_by_key(|p| **p >> 24).filter(|p| **p >> 24 != 0)?;
    let near = |p: u32, shift: u32| ((p >> shift & 0xFF) as i32 - (own >> shift & 0xFF) as i32).abs() <= 12;
    let same = |p: &u32| *p >> 24 < 64 || [0, 8, 16].iter().all(|shift| near(*p, *shift));
    let color = color & 0x00FF_FFFF;
    pixels.iter().all(same).then(|| pixels.iter().map(|p| p & 0xFF00_0000 | color).collect())
}

/// Programs hand over a symbol for 100 % or one that already has the size of
/// the display. The first grows with the text, the second stays as it is.
/// Neither covers the text, also when the display changes its scale later.
fn drawn_icon_side(given: u32, scaled: u32, room: u32) -> u32 {
    given.max(scaled).min(room)
}

impl Control for TreeView {
    fn recolor(&mut self, change: &crate::theme::PaletteChange) {
        for node in &mut self.nodes {
            node.text_color = change.text(node.text_color);
            if let Some(icon) = node.icon_pixels.as_mut() {
                let mut pixels = icon.to_vec();
                change.symbol(&mut pixels);
                *icon = pixels.into();
            }
        }
    }

    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::TreeView
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let ctx = crate::control::prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();

        // Scaled metrics

        let s_indent = crate::theme::scale(self.indent_width);
        let s_icon_size = crate::theme::scale(self.icon_size);
        let s_scroll_y = crate::theme::scale_i32(self.scroll_y);
        let fs = crate::draw::scale_font(13);

        // Clip to control bounds
        let clipped = surface.with_clip(x, y, w, h);

        // Background
        let background = if b.color != 0 { b.color } else { tc.card_bg };
        crate::draw::fill_rect(&clipped, x, y, w, h, background);

        if self.nodes.is_empty() {
            return;
        }

        let logical_height = self.content_height();
        let origin = ay + b.y + 1;
        let scale = crate::theme::scale_factor();
        let (inner_y, inner_h) = crate::dpi::span(origin, b.h.saturating_sub(2), scale);
        let rows = clipped.with_clip(x, inner_y, w, inner_h);
        let s_scrollbar_w = if logical_height > self.base.h.saturating_sub(2) {
            crate::theme::scale_i32(8)
        } else {
            0
        };

        // Scale row boundaries, not a repeatedly rounded height. At 125%
        // scaling a 30px row alternates between 37 and 38 device pixels.
        let first = self.scroll_y as usize / self.row_height.max(1) as usize;
        for (vis_idx, node_idx) in self.visible_nodes().enumerate().skip(first) {
            let top = vis_idx as u32 * self.row_height;
            // Match pointer conversion even at fractional scale and after scrolling.
            let (row_y, s_row_h) =
                crate::dpi::span(origin + top as i32 - self.scroll_y, self.row_height, scale);
            let rh = s_row_h as i32;

            // Skip rows outside the visible viewport
            if row_y >= inner_y + inner_h as i32 {
                break;
            }

            let node = &self.nodes[node_idx];
            let is_selected = self.selected_node == Some(node_idx);
            let is_hovered = self.hovered_node == Some(node_idx);

            if is_selected || is_hovered {
                let radius = if b.style.radius == 0 { 6 } else { b.style.radius };
                let r = crate::theme::scale(radius).min(s_row_h / 2);
                let inset = crate::theme::scale(b.style.radius.max(4));
                let color = match (is_selected, b.style.active_bg, b.style.hover_bg) {
                    (true, 0, _) => tc.selection,
                    (true, bg, _) => bg,
                    (false, _, 0) => tc.control_hover,
                    (false, _, bg) => bg,
                };
                crate::draw::fill_rounded_rect(
                    &rows,
                    x + inset as i32,
                    row_y,
                    w.saturating_sub(2 * inset + s_scrollbar_w as u32),
                    s_row_h,
                    r,
                    color,
                );
            }

            let mut x_offset =
                x + crate::theme::scale_i32(4) + (node.depth as i32) * s_indent as i32;

            if node.has_children {
                let arrow = if node.expanded { super::chrome::Symbol::Down }
                    else { super::chrome::Symbol::Right };
                super::chrome::draw_symbol(
                    &rows, x_offset + crate::theme::scale_i32(8), row_y + rh / 2,
                    arrow, if is_selected { tc.toggle_thumb } else { tc.text_secondary },
                );
            }
            x_offset += crate::theme::scale_i32(16);

            // Icon
            if let Some(pixels) = node.icon_pixels.as_deref() {
                // A symbol in the accent colour would vanish on the selection.
                let light = (is_selected && b.style.active_bg == 0)
                    .then(|| recoloured_symbol(pixels, tc.toggle_thumb))
                    .flatten();
                let pixels = light.as_deref().unwrap_or(pixels);
                let (icon_w, icon_h) = (node.icon_w as u32, node.icon_h as u32);
                let width = drawn_icon_side(icon_w, crate::theme::scale(icon_w), s_icon_size);
                let height = drawn_icon_side(icon_h, crate::theme::scale(icon_h), s_icon_size);
                let icon_y = row_y + (rh - height as i32) / 2;
                crate::draw::blit_argb_scaled(&rows, x_offset, icon_y, width, height, icon_w, icon_h, pixels);
                x_offset += s_icon_size as i32 + crate::theme::scale_i32(4);
            }

            // Text
            if !node.text.is_empty() {
                // Colours of single rows are chosen for the background of the list.
                let on_selection = is_selected && b.style.active_bg == 0;
                let text_color = if node.text_color != 0 && !on_selection {
                    node.text_color
                } else if is_selected && b.style.active_text != 0 {
                    b.style.active_text
                } else if is_selected {
                    tc.toggle_thumb // white on selection
                } else {
                    tc.text
                };

                let font_id: u16 = if node.style & 1 != 0 { 1 } else { 0 };
                let text_y = crate::draw::caption_y(row_y, s_row_h, font_id, fs);
                crate::draw::draw_text_ex(
                    &rows, x_offset, text_y, text_color, &node.text, font_id, fs,
                );
            }
        }

        // ── Scrollbar ──
        let content_h = crate::theme::scale(logical_height);
        let view_h = h.saturating_sub(2);
        if b.hovered && content_h > view_h && view_h > 4 {
            let bar_w = crate::theme::scale(6);
            let bar_pad = crate::theme::scale_i32(2);
            let bar_x = x + w as i32 - bar_w as i32 - bar_pad;
            let track_y = y + bar_pad;
            let track_h = (view_h as i32 - bar_pad * 2).max(1);

            // Thumb
            let min_thumb = crate::theme::scale(20);
            let thumb_h =
                ((view_h as u64 * track_h as u64) / content_h as u64).max(min_thumb as u64) as i32;
            let max_scroll = (content_h - view_h) as i32;
            let scroll_frac = if max_scroll > 0 {
                (s_scroll_y as i64 * (track_h - thumb_h) as i64 / max_scroll as i64) as i32
            } else {
                0
            };
            let thumb_y = track_y + scroll_frac.max(0).min(track_h - thumb_h);
            let thumb_r = crate::theme::scale(3);
            crate::draw::fill_rounded_rect(
                &clipped,
                bar_x,
                thumb_y,
                bar_w,
                thumb_h as u32,
                thumb_r,
                tc.scrollbar,
            );
        }

        // Focus ring
        if self.focused {
            crate::draw::draw_border(&clipped, x, y, w, h, crate::theme::with_alpha(tc.accent, 110));
        }
    }

    fn is_interactive(&self) -> bool {
        true
    }
    fn accepts_focus(&self) -> bool {
        true
    }

    fn handle_click(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let Some(node_idx) = self.node_at(lx, ly) else {
            return EventResponse::CONSUMED;
        };
        let node_depth = self.nodes[node_idx].depth;
        let has_children = self.nodes[node_idx].has_children;

        // Check if click is on the disclosure triangle area
        let triangle_x = 4 + node_depth as i32 * self.indent_width as i32;
        if lx >= triangle_x && lx < triangle_x + 16 && has_children {
            // Toggle expand/collapse
            self.nodes[node_idx].expanded = !self.nodes[node_idx].expanded;
            self.clamp_scroll();
            self.base.mark_dirty();
            return EventResponse::CHANGED;
        }

        // Select the node
        self.selected_node = Some(node_idx);
        self.base.state = node_idx as u32;
        self.base.mark_dirty();
        EventResponse::CHANGED
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        let vis: Vec<_> = self.visible_nodes().collect();
        if vis.is_empty() {
            return EventResponse::IGNORED;
        }

        use crate::control::*;
        match keycode {
            KEY_UP | KEY_DOWN | KEY_HOME | KEY_END | KEY_PAGE_UP | KEY_PAGE_DOWN => {
                let page = (self.base.h.saturating_sub(2) / self.row_height.max(1)).max(1) as usize;
                let current = self
                    .selected_node
                    .and_then(|sel| vis.iter().position(|&i| i == sel));
                let last = vis.len() - 1;
                let next = match (keycode, current) {
                    (KEY_END, _) => last,
                    (KEY_HOME, _) | (_, None) => 0,
                    (KEY_UP, Some(i)) => i.saturating_sub(1),
                    (KEY_DOWN, Some(i)) => (i + 1).min(last),
                    (KEY_PAGE_UP, Some(i)) => i.saturating_sub(page),
                    (_, Some(i)) => (i + page).min(last),
                };
                if current == Some(next) {
                    return EventResponse::CONSUMED;
                }
                self.selected_node = Some(vis[next]);
                self.base.state = vis[next] as u32;
                self.ensure_selected_visible();
                self.base.mark_dirty();
                EventResponse::CHANGED
            }
            KEY_LEFT => {
                if let Some(sel) = self.selected_node {
                    if sel < self.nodes.len() {
                        if self.nodes[sel].has_children && self.nodes[sel].expanded {
                            self.nodes[sel].expanded = false;
                            self.clamp_scroll();
                            self.base.mark_dirty();
                            return EventResponse::CHANGED;
                        } else if let Some(parent_idx) = self.nodes[sel].parent {
                            self.selected_node = Some(parent_idx);
                            self.base.state = parent_idx as u32;
                            self.ensure_selected_visible();
                            self.base.mark_dirty();
                            return EventResponse::CHANGED;
                        }
                    }
                }
                EventResponse::CONSUMED
            }
            KEY_RIGHT => {
                if let Some(sel) = self.selected_node {
                    if sel < self.nodes.len() {
                        if self.nodes[sel].has_children && !self.nodes[sel].expanded {
                            self.nodes[sel].expanded = true;
                            self.base.mark_dirty();
                            return EventResponse::CHANGED;
                        } else if self.nodes[sel].has_children && self.nodes[sel].expanded {
                            let vis_after = vis;
                            if let Some(pos) = vis_after.iter().position(|&i| i == sel) {
                                if pos + 1 < vis_after.len() {
                                    let next = vis_after[pos + 1];
                                    if self.nodes[next].parent == Some(sel) {
                                        self.selected_node = Some(next);
                                        self.base.state = next as u32;
                                        self.ensure_selected_visible();
                                        self.base.mark_dirty();
                                        return EventResponse::CHANGED;
                                    }
                                }
                            }
                        }
                    }
                }
                EventResponse::CONSUMED
            }
            KEY_ENTER => EventResponse::SUBMIT,
            _ => EventResponse::IGNORED,
        }
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let content_h = self.content_height() as i32;
        let visible_h = self.base.h.saturating_sub(2) as i32;
        let max_scroll = (content_h - visible_h).max(0);
        self.scroll_y = (self.scroll_y - delta * 20).max(0).min(max_scroll);
        self.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        let new_hover = self.node_at(lx, ly);
        if new_hover != self.hovered_node {
            self.hovered_node = new_hover;
            self.base.mark_dirty();
        }
        EventResponse::IGNORED
    }

    fn handle_mouse_leave(&mut self) {
        if self.hovered_node.is_some() {
            self.hovered_node = None;
            self.base.mark_dirty();
        }
    }

    fn handle_focus(&mut self) {
        self.focused = true;
        self.base.mark_dirty();
    }

    fn handle_blur(&mut self) {
        self.focused = false;
        self.base.mark_dirty();
    }
}
