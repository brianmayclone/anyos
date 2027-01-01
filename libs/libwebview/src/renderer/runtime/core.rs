impl Renderer {
    pub(crate) fn visible_image_sources(
        &self, width: u32, height: u32,
    ) -> alloc::collections::BTreeSet<&str> {
        let top = self.last_scroll_y;
        let bottom = top.saturating_add(height as i32);
        let visible = |cmd: &&DrawCmd| cmd.y < bottom && cmd.y.saturating_add(cmd.h) > top
            && cmd.x < width as i32 && cmd.x.saturating_add(cmd.w) > 0;
        self.display_list.cmds.iter().filter(visible).flat_map(Self::image_sources).collect()
    }

    fn image_sources(cmd: &DrawCmd) -> impl Iterator<Item = &str> {
        let own = match &cmd.kind {
            DrawKind::Image { src, .. } => Some(src.as_str()),
            DrawKind::Layer(layer) => layer.image.url(),
            DrawKind::BorderImage(frame) => frame.image.source.url(),
            _ => None,
        };
        own.into_iter().chain(cmd.masks.iter().filter_map(|mask| mask.image.url()))
    }

    /// Top and height of everything drawn with this image, for backgrounds,
    /// borders and masks as well as for image elements.
    pub(crate) fn image_ranges(&self, src: &str) -> Vec<(i32, i32)> {
        let drawn = |cmd: &&DrawCmd| Self::image_sources(cmd).any(|url| url == src);
        self.display_list.cmds.iter().filter(drawn).map(|cmd| (cmd.y, cmd.h)).collect()
    }

    fn default_accent_color(&self) -> u32 { 0xFF0A84FF }

    fn effective_accent_color(&self, bx: &LayoutBox) -> u32 {
        if bx.accent_color != 0 {
            bx.accent_color
        } else {
            self.default_accent_color()
        }
    }

    fn default_control_bg(&self, bx: &LayoutBox) -> u32 {
        if bx.bg_color != 0 {
            bx.bg_color
        } else if bx.uses_dark_color_scheme {
            0xFF1E1E1E
        } else {
            0xFFFFFFFF
        }
    }

    fn default_control_fg(&self, bx: &LayoutBox) -> u32 {
        if bx.color != 0 {
            bx.color
        } else if bx.uses_dark_color_scheme {
            0xFFF5F5F5
        } else {
            0xFF000000
        }
    }

    fn progressive_band_range(scroll_y: i32, viewport_h: u32, doc_h: u32) -> (i32, i32) {
        let vp = viewport_h.max(1) as i32;
        let start = (scroll_y - vp * PROGRESSIVE_BAND_VIEWPORTS_BEFORE).max(0);
        let end = (scroll_y + vp * PROGRESSIVE_BAND_VIEWPORTS_AFTER).min(doc_h as i32).max(start + 1);
        // Include the extra rows around even a very short viewport.
        let margin = TILE_HEIGHT as i32 * INITIAL_VISIBLE_EXTRA_ROWS as i32;
        Self::aligned_band(start.min((scroll_y - margin).max(0)), end.max(scroll_y + vp + margin), doc_h)
    }

    fn aligned_band(start: i32, end: i32, doc_h: u32) -> (i32, i32) {
        let h = doc_h.max(1) as i32;
        let size = TILE_HEIGHT as i32;
        let top = start.clamp(0, h - 1) / size * size;
        let bottom = end.max(top + 1).saturating_add(size - 1) / size * size;
        (top, bottom.min(h))
    }

    fn prioritized_tile_rows(
        first_row: u32,
        last_row: u32,
        scroll_y: i32,
        viewport_h: u32,
    ) -> Vec<u32> {
        if last_row < first_row {
            return Vec::new();
        }
        let mut rows: Vec<u32> = (first_row..=last_row).collect();
        let vp_center_row = ((scroll_y + viewport_h as i32 / 2).max(0) as u32) / TILE_HEIGHT;
        rows.sort_by_key(|row| {
            if *row > vp_center_row {
                *row - vp_center_row
            } else {
                vp_center_row - *row
            }
        });
        rows
    }

    pub fn new() -> Self {
        Self {
            tile_canvases: Vec::new(),
            tile_cache: TileCache::new(),
            density: density::TileDensity::default(),
            doc_w: 0,
            doc_h: 0,
            hit_regions: Vec::new(),
            form_controls: Vec::new(),
            link_map: Vec::new(),
            tab_navigation: false,
            link_cb: None,
            link_cb_ud: 0,
            submit_cb: None,
            submit_cb_ud: 0,
            last_scroll_y: 0,
            display_list: DisplayList::new(),
            display_list_complete: true,
            display_list_y_range: None,
            controls_walk_pending: false,
            headless: false,
            paints_controls: false,
            frame_canvas: None,
            selection: None,
            selected: None,
        }
    }

    fn tile_background(&self, color: u32) -> u32 {
        self.frame_canvas.unwrap_or(if color != 0 { color } else { 0xffffffff })
    }

    pub fn selection(&self) -> Option<TextSelection> {
        self.selection
    }

    /// Replace the selection and invalidate the tile rows it touched
    /// before or after the change. Returns true when anything changed.
    pub(crate) fn set_selection(&mut self, sel: Option<TextSelection>) -> bool {
        let sel = sel.filter(|s| !s.is_empty());
        if sel == self.selection {
            return false;
        }
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;
        for s in [self.selection, sel].into_iter().flatten() {
            let (a, b) = s.y_extent();
            lo = lo.min(a);
            hi = hi.max(b);
        }
        self.selection = sel;
        self.note_selected_text();
        if lo <= hi {
            // Include the line height on both ends of the range.
            self.invalidate_y_range(lo - 64, hi - lo + 128);
        }
        true
    }

    pub fn set_selection_points(&mut self, p: TextSelectionPoints) -> bool {
        self.set_selection(Some(TextSelection { ax: p.ax, ay: p.ay, fx: p.fx, fy: p.fy }))
    }

    /// Select the word (`count == 2`) or line (`count >= 3`) at a point.
    pub fn select_unit_at(&mut self, x: i32, doc_y: i32, count: u32) -> bool {
        let sel = if count >= 3 {
            self.display_list.line_selection_at(x, doc_y)
        } else {
            self.display_list.word_selection_at(x, doc_y)
        };
        match sel {
            Some(s) => self.set_selection(Some(s)),
            None => false,
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        let text = self.display_list.selected_text(&sel);
        (!text.is_empty()).then_some(text)
    }

    /// Switch this renderer into headless mode (see `Renderer::headless`).
    pub fn set_headless(&mut self) {
        self.headless = true;
        self.display_list.headless = true;
    }

    fn visible_tile_row_range(scroll_y: i32, viewport_h: u32, doc_h: u32) -> (u32, u32) {
        let visible_y_start = scroll_y.max(0);
        let visible_y_end = (scroll_y + viewport_h as i32).min(doc_h as i32);
        let first_row = visible_y_start as u32 / TILE_HEIGHT;
        let last_visible_row = if visible_y_end > 0 {
            ((visible_y_end - 1) as u32) / TILE_HEIGHT
        } else {
            first_row
        };
        let start = first_row.saturating_sub(INITIAL_VISIBLE_EXTRA_ROWS);
        let max_row = if doc_h > 0 {
            (doc_h - 1) / TILE_HEIGHT
        } else {
            0
        };
        let end = (last_visible_row + INITIAL_VISIBLE_EXTRA_ROWS).min(max_row);
        (start, end)
    }

    pub fn tile_hit_coords(&self, ctrl_id: u32) -> Option<(i32, i32)> {
        self.tile_pointer(ctrl_id).map(|(x, y, _)| (x, y))
    }

    pub(crate) fn tile_pointer(&self, ctrl_id: u32) -> Option<(i32, i32, u32)> {
        for tc in &self.tile_canvases {
            if tc.active && tc.canvas.id() == ctrl_id {
                let (mx, my, button) = tc.canvas.get_mouse();
                let doc_y = my + (tc.row * TILE_HEIGHT) as i32;
                return Some((mx, doc_y, button));
            }
        }
        None
    }

    pub fn control_count(&self) -> usize {
        self.form_controls.len()
    }

    pub fn tile_canvas_ids(&self) -> Vec<u32> {
        self.tile_canvases
            .iter()
            .filter(|tc| tc.active)
            .map(|tc| tc.canvas.id())
            .collect()
    }

    /// Soft clear: reset hit regions and invalidate tile pixels.
    ///
    /// Tile canvases deliberately stay active: `clear()` is only called
    /// immediately before a full `render()`, which refreshes visible rows in
    /// place and parks the rest. Parking everything here blanked the whole
    /// viewport while the (potentially long) relayout+rasterization ran.
    pub fn clear(&mut self) {
        self.hit_regions.clear();
        self.link_map.clear();
        self.tile_cache.invalidate_if(|_| true);
        for fc in &mut self.form_controls {
            fc.seen = false;
        }
        self.display_list.clear();
        self.display_list_complete = true;
        self.display_list_y_range = None;
        self.controls_walk_pending = false;
    }

    /// Hard clear: destroy everything.
    pub fn clear_all(&mut self) {
        for fc in &self.form_controls {
            if fc.control_id != 0 {
                ui::Control::from_id(fc.control_id).remove();
            }
        }
        self.form_controls.clear();
        for tc in self.tile_canvases.drain(..) {
            ui::Control::from_id(tc.canvas.id()).remove();
        }
        self.doc_w = 0;
        self.doc_h = 0;
        self.hit_regions.clear();
        self.link_map.clear();
        self.tile_cache.invalidate_all();
        self.link_cb = None;
        self.link_cb_ud = 0;
        self.submit_cb = None;
        self.submit_cb_ud = 0;
        self.last_scroll_y = 0;
        self.selection = None;
        self.selected = None;
        self.display_list = DisplayList::new();
        self.display_list.headless = self.headless || self.paints_controls;
        self.display_list_complete = true;
        self.display_list_y_range = None;
        self.controls_walk_pending = false;
    }
}
