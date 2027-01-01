impl Renderer {
    fn park_inactive_tile_canvas(tc: &mut TileCanvas) {
        tc.canvas.set_position(0, -1_000_000);
        tc.active = false;
    }

    /// Bring the pixels of a row up to date.
    fn rasterize_tile_dl(
        &mut self,
        images: &ImageCache,
        doc_w: u32,
        row: u32,
        doc_h: u32,
        clear_color: u32,
    ) {
        let tile_y_start = (row * TILE_HEIGHT) as i32;
        let tile_y_end = (tile_y_start + TILE_HEIGHT as i32).min(doc_h as i32);

        self.display_list.selection = self.selection;
        let signature = self.display_list.tile_signature(
            images, doc_w, tile_y_start, tile_y_end, clear_color, self.selection,
        );
        let density = self.density.for_width(doc_w);
        let signature = density.signature(signature);
        let reused = self.tile_cache.reuse(row, signature);
        #[cfg(feature = "host")]
        let verify = {
            static VERIFY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *VERIFY.get_or_init(|| std::env::var_os("LIBWEBVIEW_VERIFY_TILES").is_some())
        };
        #[cfg(not(feature = "host"))]
        let verify = false;
        if reused && !verify {
            return;
        }

        let stride = density.width(doc_w);
        let height = density.height(row, TILE_HEIGHT);
        let pixel_count = stride as usize * height as usize;
        let mut buf = self.tile_cache.take_buf(pixel_count, clear_color);
        if density.percent() == 100 {
            self.display_list.rasterize_tile(
                images, buf.as_mut_ptr(), stride, height, tile_y_start, tile_y_end,
            );
        } else {
            self.display_list.rasterize_scaled_tile(
                images, buf.as_mut_ptr(), stride, height, tile_y_start, tile_y_end, density.percent(),
            );
        }
        #[cfg(feature = "host")]
        if reused {
            let same = self.tile_cache.get(row) == Some(&buf[..]);
            std::eprintln!("[tiles] row {row} {}", if same { "same" } else { "DIFFERS" });
        }
        self.tile_cache.insert(row, buf, signature);
    }

    fn active_tile_canvas_count(&self) -> usize {
        self.tile_canvases.iter().filter(|tc| tc.active).count()
    }

    fn deactivate_distant_tile_canvases(&mut self, keep_first: u32, keep_last: u32) {
        for tc in &mut self.tile_canvases {
            if tc.active && (tc.row < keep_first || tc.row > keep_last) {
                Self::park_inactive_tile_canvas(tc);
            }
        }
    }

    pub(crate) fn invalidate_y_range(&mut self, y: i32, h: i32) {
        self.invalidate_paint_ranges(&[(y, y.saturating_add(h.max(1)))]);
    }

    /// Ranges are sorted, nonoverlapping and half-open. Walk only resident
    /// rows, including canvases whose cache entry has already been evicted.
    fn invalidate_paint_ranges(&mut self, ranges: &[(i32, i32)]) {
        let dirty = |row: u32| {
            let start = (row * TILE_HEIGHT) as i32;
            let end = start.saturating_add(TILE_HEIGHT as i32);
            let first = ranges.partition_point(|&(_, bottom)| bottom <= start);
            ranges.get(first).is_some_and(|&(y, _)| y < end)
        };
        self.tile_cache.invalidate_if(dirty);
        for tc in &mut self.tile_canvases {
            if tc.active && dirty(tc.row) {
                // Keep the previous frame visible until the upload replaces
                // it. Parking here exposed the white parent between frames.
                tc.dirty = true;
            }
        }
    }

    #[cfg(feature = "host")]
    pub(crate) fn viewport_has_pixels(&self, y: i32, height: u32) -> bool {
        let top = y.max(0) as u32;
        let bottom = top.saturating_add(height).min(self.doc_h);
        top < bottom && (top / TILE_HEIGHT..=(bottom - 1) / TILE_HEIGHT)
            .all(|row| self.tile_cache.get(row).is_some())
    }

    pub(crate) fn copy_viewport_pixels(
        &self,
        fb: &mut [u32],
        width: usize,
        height: usize,
        scroll_y: i32,
        bg_color: u32,
    ) {
        let clear_color = self.tile_background(bg_color);
        let pixel_count = width.saturating_mul(height).min(fb.len());
        for px in fb.iter_mut().take(pixel_count) {
            *px = clear_color;
        }
        if width == 0 || height == 0 || self.doc_w == 0 || fb.len() < width {
            return;
        }

        let height = height.min(fb.len() / width);
        let doc_w = self.doc_w as usize;
        let copy_w = doc_w.min(width);
        if copy_w == 0 {
            return;
        }

        let first_row = scroll_y.max(0) as u32 / TILE_HEIGHT;
        let viewport_bottom = scroll_y.saturating_add(height as i32).max(0);
        let last_row = if viewport_bottom > 0 {
            ((viewport_bottom - 1) as u32) / TILE_HEIGHT
        } else {
            first_row
        };

        for row in first_row..=last_row {
            let Some(tile) = self.tile_cache.get(row) else {
                continue;
            };
            let tile_top = (row * TILE_HEIGHT) as i32 - scroll_y;
            let src_start = if tile_top < 0 {
                (-tile_top) as usize
            } else {
                0
            };
            if src_start >= TILE_HEIGHT as usize {
                continue;
            }
            let dst_start = if tile_top > 0 {
                tile_top as usize
            } else {
                0
            };
            if dst_start >= height {
                continue;
            }

            let rows = (TILE_HEIGHT as usize - src_start).min(height - dst_start);
            for y in 0..rows {
                let dst_off = (dst_start + y).saturating_mul(width);
                self.density.for_width(self.doc_w).copy_row(
                    row, self.doc_w, tile, src_start + y, &mut fb[dst_off..dst_off + copy_w],
                );
            }
        }
        // The rasterizer accumulates premultiplied components over clear
        // tiles, but the parent image sampler expects straight ARGB.
        if self.frame_canvas.is_some() && clear_color >> 24 != 255 {
            for pixel in &mut fb[..pixel_count] {
                let a = *pixel >> 24;
                if a != 0 && a != 255 && *pixel & 0x00ff_ffff != 0 {
                    let channel = |shift: u32| {
                        (((*pixel >> shift & 255) * 255 + a / 2) / a).min(255)
                    };
                    *pixel = (a << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
                }
            }
        }
    }

    fn deactivate_farthest_active_tile_canvas(&mut self, scroll_y: i32, viewport_h: u32) -> bool {
        let vp_center_row = ((scroll_y + viewport_h as i32 / 2).max(0) as u32) / TILE_HEIGHT;
        let farthest_idx = self
            .tile_canvases
            .iter()
            .enumerate()
            .filter(|(_, tc)| tc.active)
            .max_by_key(|(_, tc)| {
                if tc.row > vp_center_row {
                    tc.row - vp_center_row
                } else {
                    vp_center_row - tc.row
                }
            })
            .map(|(i, _)| i);
        let Some(idx) = farthest_idx else {
            return false;
        };
        Self::park_inactive_tile_canvas(&mut self.tile_canvases[idx]);
        true
    }

    fn create_tile_canvas(&mut self, row: u32, doc_w: u32, doc_h: u32, parent: &ui::View) -> bool {
        if self.headless {
            // Headless rendering keeps pixels in the tile cache only; the
            // caller reads them back via copy_viewport_pixels().
            self.tile_cache.touch(row);
            return self.tile_cache.get(row).is_some();
        }
        self.tile_cache.touch(row);
        let signature = self.tile_cache.signature(row).unwrap_or(0);
        let density = self.density.for_width(doc_w);
        let pixels = match self.tile_cache.get(row) {
            Some(px) => px,
            None => return false,
        };

        let tile_y = (row * TILE_HEIGHT) as i32;
        let tile_h = TILE_HEIGHT
            .min(doc_h.saturating_sub(row * TILE_HEIGHT))
            .max(1);

        if let Some(idx) = self
            .tile_canvases
            .iter()
            .position(|tc| tc.active && tc.row == row)
        {
            let tc = &mut self.tile_canvases[idx];
            if tc.signature == signature && tc.w == doc_w && tc.h == tile_h {
                tc.dirty = false;
                return true;
            }
            if tc.w != doc_w || tc.h != tile_h {
                tc.canvas.set_size(doc_w, tile_h);
                tc.w = doc_w;
                tc.h = tile_h;
            }
            density.upload(&tc.canvas, row, doc_w, tile_h, pixels);
            tc.signature = signature;
            tc.dirty = false;
            return true;
        }

        if let Some(idx) = self.tile_canvases.iter().position(|tc| !tc.active) {
            let tc = &mut self.tile_canvases[idx];
            tc.row = row;
            if tc.w != doc_w || tc.h != tile_h {
                tc.canvas.set_size(doc_w, tile_h);
                tc.w = doc_w;
                tc.h = tile_h;
            }
            density.upload(&tc.canvas, row, doc_w, tile_h, pixels);
            tc.signature = signature;
            tc.canvas.set_position(0, tile_y);
            tc.active = true;
            tc.dirty = false;
            return true;
        }

        if self.tile_canvases.len() >= MAX_TILE_CANVASES {
            return false;
        }

        let c = ui::Canvas::new(doc_w, tile_h);
        c.set_position(0, tile_y);
        if let Some(cb) = self.link_cb {
            c.on_click_raw(cb, self.link_cb_ud);
            c.on_event_raw(ui::EVENT_SCROLL, cb, self.link_cb_ud);
            c.on_event_raw(ui::EVENT_MOUSE_MOVE, cb, self.link_cb_ud);
            c.on_event_raw(ui::EVENT_MOUSE_DOWN, cb, self.link_cb_ud);
            c.on_event_raw(ui::EVENT_MOUSE_UP, cb, self.link_cb_ud);
            #[cfg(not(feature = "host"))]
            {
                if self.tab_navigation {
                    c.set_console_input();
                }
                c.on_event_raw(ui::EVENT_BLUR, cb, self.link_cb_ud);
                c.on_event_raw(ui::EVENT_KEY, cb, self.link_cb_ud);
                c.on_event_raw(ui::EVENT_KEY_UP, cb, self.link_cb_ud);
            }
            #[cfg(not(feature = "host"))]
            c.on_event_raw(ui::EVENT_MOUSE_LEAVE, cb, self.link_cb_ud);
        }
        density.upload(&c, row, doc_w, tile_h, pixels);
        parent.add(&c);

        self.tile_canvases.push(TileCanvas {
            row,
            canvas: c,
            active: true,
            dirty: false,
            signature,
            w: doc_w,
            h: tile_h,
        });
        true
    }
}
