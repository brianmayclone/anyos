impl DisplayList {
    const INDEX_TILE_HEIGHT: i32 = 256;

    pub fn new() -> Self {
        Self {
            headless: false,
            cmds: Vec::new(),
            places: Vec::new(),
            place: PLAIN_CONTENT,
            layers: 0,
            clip_bases: (0, 0),
            tile_cmds: Vec::new(),
            max_h: 0,
            clip_stack: Vec::new(),
            mask_stack: Vec::new(),
            rounded_clip_stack: Vec::new(),
            opacity_stack: Vec::new(),
            colors: None,
            rotation_stack: Vec::new(),
            cull_y_range: None,
            selection: None,
        }
    }

    /// Reuse storage between successive snapshots. All decisions about paint
    /// order, scrolling, clips and geometry are made again from the new tree.
    pub fn rebuild(&mut self, root: &LayoutBox, band: Option<(i32, i32)>) {
        self.clear();
        self.cull_y_range = band;
        self.flatten(root, 0, 0);
        self.sort_layers(0);
        self.places.clear();
        self.rebuild_tile_index();
        // A transition from a large document to a small view must not pin
        // the former page's entire command allocation.
        if self.cmds.capacity() > 4096 && self.cmds.len() < self.cmds.capacity() / 4 {
            self.cmds.shrink_to_fit();
        }
    }

    pub fn clear(&mut self) {
        self.cmds.clear();
        self.places.clear();
        self.place = PLAIN_CONTENT;
        self.layers = 0;
        self.clip_bases = (0, 0);
        self.clip_stack.clear();
        self.mask_stack.clear();
        self.rounded_clip_stack.clear();
        self.opacity_stack.clear();
        self.colors = None;
        self.rotation_stack.clear();
        for row in &mut self.tile_cmds {
            row.clear();
        }
        self.max_h = 0;
        self.cull_y_range = None;
    }

    fn tile_band(&self) -> (usize, usize) {
        let row = |y: i32| (y.max(0) / Self::INDEX_TILE_HEIGHT) as usize;
        self.cull_y_range.map_or((0, usize::MAX), |(lo, hi)| {
            (row(lo), row(hi.saturating_sub(1)))
        })
    }

    fn rebuild_tile_index(&mut self) {
        // With progressive painting a page background may span thousands
        // of rows while only a few rows around the viewport need an index.
        let (first, last) = self.tile_band();
        let mut used = 0;
        for (idx, cmd) in self.cmds.iter().enumerate() {
            if cmd.h <= 0 {
                continue;
            }
            let start_y = cmd.y.max(0);
            let end_y = cmd.y.saturating_add(cmd.h - 1).max(0);
            let start = ((start_y / Self::INDEX_TILE_HEIGHT) as usize).max(first);
            let end = ((end_y / Self::INDEX_TILE_HEIGHT) as usize).min(last);
            if start > end {
                continue;
            }
            used = used.max(end - first + 1);
            if used > self.tile_cmds.len() {
                self.tile_cmds.resize_with(used, Vec::new);
            }
            for row in &mut self.tile_cmds[start - first..=end - first] {
                row.push(idx);
            }
        }
        self.tile_cmds.truncate(used);
    }

    fn text_clip_color(&self, bx: &LayoutBox) -> Option<u32> {
        if !matches!(bx.background.clip, BackgroundClipVal::Text) {
            return None;
        }
        match &bx.background.image {
            BackgroundImageVal::Gradient(gradient) => {
                let color = gradient.sample(5000, bx.color);
                Some(if (color >> 24) == 0 {
                    color | 0xFF00_0000
                } else {
                    color
                })
            }
            // Tailwind-style `bg-clip-text text-transparent` often expresses
            // its gradient through CSS custom properties. Until the full var()
            // gradient chain is resolved, keep clipped text visible instead of
            // falling back to black transparent text.
            _ => Some(0xFF8B5CF6),
        }
    }

    fn text_clip_gradient_color_at(&self, bx: &LayoutBox, t: i32) -> Option<u32> {
        if !matches!(bx.background.clip, BackgroundClipVal::Text) {
            return None;
        }
        match &bx.background.image {
            BackgroundImageVal::Gradient(gradient) => {
                let color = gradient.sample(t.clamp(0, 10000), bx.color);
                Some(if (color >> 24) == 0 {
                    color | 0xFF00_0000
                } else {
                    color
                })
            }
            _ => None,
        }
    }

    fn measure_text_fragment_width(
        &self,
        text: &str,
        font_id: u32,
        font_size: u16,
        scale_x_percent: i32,
    ) -> i32 {
        if crate::is_ahem_font_id(font_id) {
            return text.chars().count() as i32 * font_size as i32;
        }
        let (w, _) = libfont_client::measure(font_id, font_size, text);
        let mut w = w as i32;
        if scale_x_percent != 100 {
            w = w * scale_x_percent / 100;
        }
        w.max(0)
    }

    fn resolve_radius_for_rect(value: i32, w: i32, h: i32) -> i32 {
        if value < 0 {
            let pct = (-value) as i64;
            ((w.min(h).max(0) as i64 * pct) / 10000) as i32
        } else {
            value
        }
    }

    fn border_radii_for_rect(&self, bx: &LayoutBox, w: i32, h: i32) -> [i32; 4] {
        [
            Self::resolve_radius_for_rect(bx.border_top_left_radius, w, h),
            Self::resolve_radius_for_rect(bx.border_top_right_radius, w, h),
            Self::resolve_radius_for_rect(bx.border_bottom_right_radius, w, h),
            Self::resolve_radius_for_rect(bx.border_bottom_left_radius, w, h),
        ]
    }

    /// Commands that touch these rows, in paint order.
    pub(crate) fn tile_commands(&self, top: i32, bottom: i32) -> impl Iterator<Item = &DrawCmd> {
        let row = (top.max(0) / Self::INDEX_TILE_HEIGHT) as usize;
        let (first, last) = self.tile_band();
        // An edge request outside a partial index still sees the complete
        // set of commands retained for the band. Empty rows inside it stay
        // empty. Neither path allocates a temporary list of command indices.
        let fallback = self.tile_cmds.is_empty() || row < first || row > last;
        let indexed = self.tile_cmds.get(row.saturating_sub(first)).map_or(&[][..], Vec::as_slice);
        let count = if fallback { self.cmds.len() } else { indexed.len() };
        (0..count)
            .map(move |n| &self.cmds[if fallback { n } else { indexed[n] }])
            .filter(move |cmd| cmd.y < bottom && cmd.y.saturating_add(cmd.h) > top)
    }

    /// Rasterize all commands overlapping `[tile_y_start, tile_y_end)` into `buf`.
    pub fn rasterize_tile(
        &self,
        images: &ImageCache,
        buf: *mut u32,
        stride: u32,
        buf_h: u32,
        tile_y_start: i32,
        tile_y_end: i32,
    ) {
        for cmd in self.tile_commands(tile_y_start, tile_y_end) {
            let draw_y = cmd.y - tile_y_start;

            // Apply clip rect if present (from overflow:hidden parents).
            let (cx, cy, cw, ch) = if let Some((clip_x, clip_y, clip_w, clip_h)) = cmd.clip {
                // Clip rect is in document coordinates — adjust for tile offset.
                let clip_draw_y = clip_y - tile_y_start;
                // Intersect command rect with clip rect.
                let x0 = cmd.x.max(clip_x);
                let y0 = draw_y.max(clip_draw_y);
                let x1 = (cmd.x + cmd.w).min(clip_x + clip_w);
                let y1 = (draw_y + cmd.h).min(clip_draw_y + clip_h);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                } // fully clipped
                (x0, y0, x1 - x0, y1 - y0)
            } else {
                (cmd.x, draw_y, cmd.w, cmd.h)
            };

            if self.selection.is_some() && matches!(cmd.kind, DrawKind::Text { .. }) {
                self.paint_selection_highlight(
                    cmd, buf, stride, buf_h, tile_y_start, (cx, cy, cw, ch),
                );
            }

            // Filtering a transparent scratch layer would lose the backdrop.
            if let DrawKind::BackdropBlur { radius, radii } = cmd.kind {
                raster::blur_backdrop(
                    images, cmd, buf, stride, buf_h, tile_y_start,
                    (cx, cy, cw, ch), radius, radii,
                );
                continue;
            }

            // The font backend only clips against the destination buffer.
            // A partially clipped run needs a bounded surface even when its
            // parent is opaque and has square corners.
            let clipped_text = matches!(cmd.kind, DrawKind::Text { .. })
                && (cx, cy, cw, ch) != (cmd.x, draw_y, cmd.w, cmd.h);
            if cmd.opacity == 255 && cmd.colors.is_none() && cmd.masks.is_empty() && cmd.rounded_clips.is_empty()
                && !clipped_text
            {
                rasterize_draw_cmd(
                    images,
                    cmd,
                    buf,
                    stride,
                    buf_h,
                    0,
                    tile_y_start,
                    draw_y,
                    (cx, cy, cw, ch),
                );
            } else {
                rasterize_masked_cmd(
                    images,
                    cmd,
                    buf,
                    stride,
                    buf_h,
                    draw_y,
                    tile_y_start,
                    (cx, cy, cw, ch),
                );
            }
        }
    }

    /// Flatten the layout tree into draw commands. The tree is walked in
    /// document order. Every command carries the place of its layer, and each
    /// stacking context sorts its commands once it is complete
    /// (CSS 2, appendix E).
    fn flatten(
        &mut self,
        bx: &LayoutBox,
        offset_x: i32,
        offset_y: i32,
    ) {
        if !bx.is_layer() {
            return self.flatten_box(bx, offset_x, offset_y);
        }
        self.layers += 1;
        let context = bx.is_stacking_context();
        let outer = self.place;
        let own = (bx.layer_level(), self.layers);
        let start = self.cmds.len();
        // Clips between the box and its containing block do not apply.
        let bases = self.clip_bases;
        let base = if bx.is_fixed { bases.1 } else if bx.is_out_of_flow { bases.0 } else { usize::MAX };
        let mut passed = None;
        if base < self.clip_stack.len() {
            let clips = self.clip_stack.split_off(base);
            passed = Some((self.rounded_clip_stack.split_off(clips[0].1), clips));
        }
        self.place = if context { CONTEXT_BOX } else { own };
        self.flatten_box(bx, offset_x, offset_y);
        if context {
            self.sort_layers(start);
            self.places[start..].fill(own);
        }
        if let Some((rounded, clips)) = passed {
            self.rounded_clip_stack.extend(rounded);
            self.clip_stack.extend(clips);
        }
        self.clip_bases = bases;
        self.place = outer;
    }

    fn sort_layers(&mut self, start: usize) {
        let places = &self.places[start..];
        if places.is_sorted() {
            return;
        }
        let mut list: Vec<_> = places.iter().copied().zip(self.cmds.drain(start..)).collect();
        list.sort_by_key(|(place, _)| *place);
        self.cmds.extend(list.into_iter().map(|(_, cmd)| cmd));
    }

    fn flatten_box(
        &mut self,
        bx: &LayoutBox,
        offset_x: i32,
        offset_y: i32,
    ) {
        #[cfg(feature = "host")]
        let debug_trace_node = debug_flatten_trace_node(bx.node_id);
        #[cfg(feature = "host")]
        if debug_trace_node {
            eprintln!(
                "[libwebview] flatten enter node={:?} off=({}, {}) box=({}, {}) {}x{} children={} vis_hidden={} opacity={} sc={} pos={} out={} fixed={} subtree=({}, {}) cull={:?}",
                bx.node_id,
                offset_x,
                offset_y,
                bx.x,
                bx.y,
                bx.width,
                bx.height,
                bx.children.len(),
                bx.visibility_hidden,
                bx.opacity,
                bx.creates_stacking_context,
                bx.is_positioned,
                bx.is_out_of_flow,
                bx.is_fixed,
                bx.subtree_top,
                bx.subtree_bottom,
                self.cull_y_range
            );
        }
        if bx.subtree_hidden || bx.opacity <= 0 || bx.effects.transform_sx == 0 || bx.effects.transform_sy == 0 {
            #[cfg(feature = "host")]
            if debug_trace_node {
                eprintln!(
                    "[libwebview] flatten skip node={:?}: hidden/transparent",
                    bx.node_id
                );
            }
            return;
        }

        let orig_abs_x = if bx.is_fixed { bx.x } else { offset_x + bx.x };
        let orig_abs_y = bx.shown_y(offset_y);
        #[cfg(feature = "host")]
        if debug_trace_node {
            eprintln!(
                "[libwebview] flatten abs node={:?} orig=({}, {})",
                bx.node_id, orig_abs_x, orig_abs_y
            );
        }

        if let Some((y_start, y_end)) = self.cull_y_range {
            // The unrotated Y interval omits content rotated into the band.
            // Still cull individual commands against their transformed bounds.
            if !bx.subtree_has_viewport_positioned && !bx.subtree_has_rotation
                && self.rotation_stack.is_empty()
            {
                let subtree_abs_top = orig_abs_y + bx.subtree_top;
                let subtree_abs_bottom = orig_abs_y + bx.subtree_bottom;
                if subtree_abs_bottom <= y_start || subtree_abs_top >= y_end {
                    #[cfg(feature = "host")]
                    if debug_trace_node {
                        eprintln!(
                            "[libwebview] flatten skip node={:?}: culled band=({}, {}) subtree_abs=({}, {})",
                            bx.node_id, y_start, y_end, subtree_abs_top, subtree_abs_bottom
                        );
                    }
                    return;
                }
            }
        }

        // Apply CSS transform: scale around the resolved transform origin.
        let (abs_x, abs_y, draw_w, draw_h) = if bx.effects.transform_sx != 1000 || bx.effects.transform_sy != 1000 {
            let sx = bx.effects.transform_sx as f32 / 1000.0;
            let sy = bx.effects.transform_sy as f32 / 1000.0;
            let cx = resolve_axis_origin(
                orig_abs_x,
                bx.width,
                bx.effects.transform_origin_x,
                bx.effects.transform_origin_x_is_percent,
            );
            let cy = resolve_axis_origin(
                orig_abs_y,
                bx.height,
                bx.effects.transform_origin_y,
                bx.effects.transform_origin_y_is_percent,
            );
            let new_w = (bx.width as f32 * sx) as i32;
            let new_h = (bx.height as f32 * sy) as i32;
            let new_x = cx + ((orig_abs_x - cx) as f32 * sx) as i32;
            let new_y = cy + ((orig_abs_y - cy) as f32 * sy) as i32;
            (new_x, new_y, new_w, new_h)
        } else {
            (orig_abs_x, orig_abs_y, bx.width, bx.height)
        };

        // A clip path applies to the element itself (including its background)
        // and all its descendants. Cull empty paths before changing any stacks.
        let path = inset_clip(bx, abs_x, abs_y, draw_w, draw_h);
        let positioned = positioned_clip(bx, abs_x, abs_y, draw_w, draw_h);
        let empty = |clip: RoundedClip| clip.rect.2 == 0 || clip.rect.3 == 0;
        if path.is_some_and(empty) || positioned.is_some_and(empty) {
            return;
        }

        // Filter each primitive while keeping the page behind the subtree
        // unchanged.
        let parent_colors = self.colors.clone();
        if !bx.effects.filter.colors.is_empty() {
            let outer = parent_colors.iter().flat_map(|steps| steps.iter());
            self.colors = Some(bx.effects.filter.colors.iter().chain(outer).copied().collect());
        }
        let own_opacity = (bx.opacity.clamp(0, 255) * bx.effects.filter.opacity + 5000) / 10000;
        let parent_opacity = self.opacity_stack.last().copied().unwrap_or(255) as i32;
        let effective_opacity =
            ((parent_opacity * own_opacity + 127) / 255).clamp(0, 255) as u8;
        let pushed_opacity = if effective_opacity < 255 || !self.opacity_stack.is_empty() {
            self.opacity_stack.push(effective_opacity);
            true
        } else {
            false
        };

        let pushed_rotation = bx.effects.transform_rotate != 0;
        if pushed_rotation {
            // Preserve fractional pivots, notably the center of odd-sized boxes.
            let origin = |start: i32, size: i32, value: i32, pct: bool| {
                start as f32 + if pct { size as f32 * value as f32 / 10000.0 } else { value as f32 }
            };
            let ox = origin(abs_x, draw_w, bx.effects.transform_origin_x, bx.effects.transform_origin_x_is_percent);
            let oy = origin(abs_y, draw_h, bx.effects.transform_origin_y, bx.effects.transform_origin_y_is_percent);
            let parent = self.rotation_stack.last().copied();
            self.rotation_stack.push(DrawRotation::around(parent, ox, oy, bx.effects.transform_rotate));
        }
        if let Some(clip) = positioned {
            self.push_clip(clip.rect, clip.radii);
        }
        if let Some(clip) = path {
            self.push_clip(clip.rect, clip.radii);
        }
        if positioned.is_some() || path.is_some() {
            // These two hold for every descendant.
            self.clip_bases = (self.clip_stack.len(), self.clip_stack.len());
        }

        // Check if we have border-radius.
        let radii = self.border_radii_for_rect(bx, draw_w, draw_h);
        let has_radius = radii.iter().any(|&r| r > 0);

        // A mask includes the element's own background and border.
        let outer_masks = self.mask_stack.len();
        if !matches!(bx.mask.image, BackgroundImageVal::None) {
            let mask = &bx.mask;
            let first = crate::style::ImageLayer {
                image: mask.image.clone(),
                size: mask.size,
                repeat: mask.repeat,
                clip: mask.clip,
                origin: mask.origin,
                x: crate::style::LayerPosition { value: mask.position_x, percent: mask.position_x_is_percent, offset: mask.offset[0] },
                y: crate::style::LayerPosition { value: mask.position_y, percent: mask.position_y_is_percent, offset: mask.offset[1] },
            };
            for (at, layer) in core::iter::once(&first).chain(mask.rest.iter().map(|(_, layer)| layer)).enumerate() {
                self.mask_stack.push(MaskLayer {
                    clip_rect: self.box_area_rect(abs_x, abs_y, bx, layer.clip),
                    origin_rect: self.box_area_rect(abs_x, abs_y, bx, layer.origin),
                    image: layer.image.clone(),
                    current: bx.color,
                    size: layer.size,
                    repeat: layer.repeat,
                    position_x: layer.x.value,
                    position_x_is_percent: layer.x.percent,
                    position_y: layer.y.value,
                    position_y_is_percent: layer.y.percent,
                    offset: [layer.x.offset, layer.y.offset],
                    scale: [1000; 2],
                    joins: mask.rest.get(at).map(|(way, _)| *way),
                });
            }
        }

        // Visible descendants of a hidden box are still painted.
        'own: {
        if bx.visibility_hidden {
            break 'own;
        }
        // A legend higher than the border of its fieldset moves the border
        // and the background down.
        let lowered;
        let (bx, abs_y, draw_h) = match bx.effects.legend.map(|[_, _, _, height]| (height - bx.border_top_width) / 2) {
            Some(down @ 1..) if bx.bg_color != 0 || bx.border_top_width | bx.border_left_width | bx.border_right_width
                | bx.border_bottom_width != 0 || !bx.box_shadows.is_empty() || bx.background_layers().next().is_some() =>
            {
                let mut surface = bx.without_children();
                surface.height -= down;
                surface.effects.legend = bx.effects.legend.map(|[x, y, w, h]| [x, y - down, w, h]);
                lowered = surface;
                (&lowered, abs_y + down, draw_h - down)
            }
            _ => (bx, abs_y, draw_h),
        };
        // Box shadows (behind the background, outer shadows only).
        // The shadow is only visible outside the box, however transparent
        // the box may be (CSS Backgrounds 3, section 6.1.1).
        let covered = (bx.bg_color >> 24) == 255
            && bx.background.clip == BackgroundClipVal::BorderBox;
        let outside = !covered && draw_w > 0 && draw_h > 0
            && bx.box_shadows.iter().any(|shadow| !shadow.inset);
        if outside {
            self.rounded_clip_stack.push(RoundedClip {
                exclude: true,
                rect: (abs_x, abs_y, draw_w, draw_h),
                radii,
                inverse: self.rotation_stack.last().copied().map(DrawRotation::inverse),
            });
        }
        for shadow in &bx.box_shadows {
            if !shadow.inset {
                let sx = abs_x + shadow.offset_x - shadow.spread;
                let sy = abs_y + shadow.offset_y - shadow.spread;
                let sw = draw_w + shadow.spread * 2;
                let sh = draw_h + shadow.spread * 2;
                // Approximate a Gaussian (sigma = blur / 2) with nested
                // contours. Distribute opacity across both sides of the edge
                // instead of placing a hard opaque silhouette under the blur.
                let offsets: &[i32] = if shadow.blur > 0 {
                    &[88, 52, 24, 0, -24, -52, -88]
                } else {
                    &[0]
                };
                let mut accumulated = 0;
                for (i, &offset) in offsets.iter().enumerate() {
                    let ext = shadow.blur.saturating_mul(offset) / 100;
                    let width = sw.saturating_add(ext * 2);
                    let height = sh.saturating_add(ext * 2);
                    if width <= 0 || height <= 0 { continue; }
                    let target = ((shadow.color >> 24) * (i as u32 + 1)
                        + offsets.len() as u32 / 2) / offsets.len() as u32;
                    if target <= accumulated { continue; }
                    let remaining = 255 - accumulated;
                    let alpha = ((target - accumulated) * 255 + remaining / 2) / remaining;
                    accumulated = target;
                    let color = (shadow.color & 0x00ff_ffff) | (alpha << 24);
                    let delta = shadow.spread.saturating_add(ext);
                    let kind = if has_radius || ext > 0 {
                        DrawKind::RoundedRect {
                            color,
                            radii: radii.map(|r| if r == 0 { ext.max(0) }
                                else { r.saturating_add(delta).max(0) }),
                        }
                    } else {
                        DrawKind::Rect { color }
                    };
                    self.push(sx.saturating_sub(ext), sy.saturating_sub(ext), width, height, kind);
                }
            }
        }

        if outside {
            self.rounded_clip_stack.pop();
        }

        if bx.effects.backdrop_filter_blur > 0 {
            self.push(abs_x, abs_y, draw_w, draw_h, DrawKind::BackdropBlur {
                radius: bx.effects.backdrop_filter_blur.min(64),
                radii,
            });
        }

        let (bg_x, bg_y, bg_w, bg_h) = self.background_paint_rect(abs_x, abs_y, bx);
        let bg_radii = self.background_clip_radii(bx, bg_w, bg_h);
        let has_bg_radius = bg_radii.iter().any(|&r| r > 0);
        let blurred_bg = bx.effects.filter.blur_px > 0
            && bx.bg_color != 0
            && bx.bg_color != 0x00000000
            && bg_w > 0
            && bg_h > 0;

        if blurred_bg {
            let blur = bx.effects.filter.blur_px.min(160);
            let steps = (blur / 16).max(3).min(8);
            let alpha_frac = (220 / (steps + 2)).max(12) as u32;
            for s in (0..steps).rev() {
                let ext = (s + 1) * blur / steps;
                let color = alpha_blend(bx.bg_color, alpha_frac);
                let radii = [
                    bg_radii[0] + ext,
                    bg_radii[1] + ext,
                    bg_radii[2] + ext,
                    bg_radii[3] + ext,
                ];
                self.push(
                    bg_x - ext,
                    bg_y - ext,
                    bg_w + ext * 2,
                    bg_h + ext * 2,
                    DrawKind::RoundedRect { color, radii },
                );
            }
        }

        let pushed_bg_clip = self.should_clip_background(bx) && bg_w > 0 && bg_h > 0;
        if pushed_bg_clip {
            self.push_clip((bg_x, bg_y, bg_w, bg_h), [0; 4]);
        }

        // Background.
        if !blurred_bg && bx.bg_color != 0 && bx.bg_color != 0x00000000 && bg_w > 0 && bg_h > 0 {
            if has_bg_radius {
                self.push(
                    bg_x,
                    bg_y,
                    bg_w,
                    bg_h,
                    DrawKind::RoundedRect {
                        color: bx.bg_color,
                        radii: bg_radii,
                    },
                );
            } else {
                self.push(
                    bg_x,
                    bg_y,
                    bg_w,
                    bg_h,
                    DrawKind::Rect { color: bx.bg_color },
                );
            }
        }

        // A gradient can emit many narrow stripes. Clip those stripes as
        // one rounded background, even when child overflow stays visible.
        for layer in bx.background_layers().rev() {
            let plain = matches!(layer.image, BackgroundImageVal::Url(_)) && Self::fills_area(&layer, bx);
            if has_bg_radius && !plain {
                self.push_clip((bg_x, bg_y, bg_w, bg_h), bg_radii);
            }
            self.emit_background_layer(abs_x, abs_y, bx, &layer);
            if has_bg_radius && !plain {
                self.pop_clip();
            }
        }
        if pushed_bg_clip {
            self.pop_clip();
        }

        // Inset box shadows (inside the background).
        for shadow in &bx.box_shadows {
            if shadow.inset {
                self.emit_inset_shadow(abs_x, abs_y, draw_w, draw_h, bx, shadow, radii);
            }
        }

        // Per-side borders (litehtml-style: each side can have different width/color/style).
        fn scaled_border(width: i32, scale: i32, limit: i32) -> i32 {
            if width <= 0 || scale <= 0 || limit <= 0 {
                return 0;
            }
            if scale == 1000 {
                return width;
            }
            ((i64::from(width) * i64::from(scale) + 500) / 1000).clamp(1, i64::from(limit)) as i32
        }
        let has_per_side = bx.border_top_width > 0
            || bx.border_right_width > 0
            || bx.border_bottom_width > 0
            || bx.border_left_width > 0;
        if let Some([x, y, w, h]) = bx.effects.legend.filter(|_| has_per_side) {
            self.rounded_clip_stack.push(RoundedClip {
                exclude: true,
                rect: (abs_x + x, abs_y + y, w, h),
                radii: [0; 4],
                inverse: self.rotation_stack.last().copied().map(DrawRotation::inverse),
            });
        }
        if bx.native_look {
            // One thin line stands for the two of the default stylesheet.
            self.push(abs_x, abs_y, draw_w, draw_h, DrawKind::RoundedBorder {
                color: bx.border_top_color,
                radii,
                widths: [1; 4],
            });
        } else if has_per_side {
            // Scale each edge on its perpendicular axis. A CSS chevron
            // often shrinks its six-pixel borders along with the box.
            let top = scaled_border(bx.border_top_width, bx.effects.transform_sy, draw_h);
            let bottom = scaled_border(bx.border_bottom_width, bx.effects.transform_sy, draw_h);
            let left = scaled_border(bx.border_left_width, bx.effects.transform_sx, draw_w);
            let right = scaled_border(bx.border_right_width, bx.effects.transform_sx, draw_w);
            let widths = [top, right, bottom, left];
            let w = draw_w;
            let h = draw_h;
            // Determine border styles from the node style (fallback: Solid).
            let (ts, rs, bs, ls) = self.border_styles_for(bx);
            // The light falls from the top left on borders with depth.
            let far = |side| match side {
                crate::style::BorderStyleVal::Inset => crate::style::BorderStyleVal::Outset,
                crate::style::BorderStyleVal::Outset => crate::style::BorderStyleVal::Inset,
                side => side,
            };
            let (rs, bs) = (far(rs), far(bs));
            let content_w = (w - left - right).max(0);
            let content_h = (h - top - bottom).max(0);
            let solid_rounded = has_radius
                && matches!(ts, crate::style::BorderStyleVal::Solid)
                && matches!(rs, crate::style::BorderStyleVal::Solid)
                && matches!(bs, crate::style::BorderStyleVal::Solid)
                && matches!(ls, crate::style::BorderStyleVal::Solid)
                && bx.border_top_color == bx.border_right_color
                && bx.border_top_color == bx.border_bottom_color
                && bx.border_top_color == bx.border_left_color
                && bx.border_top_color != 0
                && bx.border_top_color != 0x00000000;

            // Square corners show no difference unless two sides of
            // different colours meet there.
            use crate::style::BorderStyleVal as Side;
            let colors = [bx.border_top_color, bx.border_right_color, bx.border_bottom_color, bx.border_left_color];
            let styles = [ts, rs, bs, ls];
            let dashes: [Option<(i32, i32)>; 4] = core::array::from_fn(|i| match (styles[i], widths[i]) {
                (Side::Solid | Side::None | Side::Hidden, _) | (_, 0) => Some((0, 0)),
                (Side::Dashed, width @ 3..) => Some((width * 2, width)),
                (Side::Dashed, width) => Some((width * 3, width * 2)),
                (Side::Dotted, width) => Some((width, width)),
                _ => None,
            });
            let mitred = (0..4).any(|i| {
                let next = (i + 1) % 4;
                widths[i].min(widths[next]) > 0 && widths[i].max(widths[next]) > 1 && colors[i] != colors[next]
            });
            let sides = (dashes.iter().all(Option::is_some) && (has_radius || mitred || dashes.iter().flatten().any(|dash| dash.0 > 0))).then(|| {
                DrawKind::BorderSides(alloc::boxed::Box::new(crate::renderer::types::BorderSides {
                    colors: core::array::from_fn(|i| if matches!(styles[i], Side::None | Side::Hidden) { 0 } else { colors[i] }),
                    widths,
                    radii,
                    dashes: dashes.map(Option::unwrap_or_default),
                }))
            });

            if content_w == 0 && content_h == 0 {
                self.emit_collapsed_border_triangles(abs_x, abs_y, bx, widths, ts, rs, bs, ls);
            } else if solid_rounded {
                self.push(
                    abs_x,
                    abs_y,
                    w,
                    h,
                    DrawKind::RoundedBorder {
                        color: bx.border_top_color,
                        radii,
                        widths,
                    },
                );
            } else if let Some(sides) = sides {
                self.push(abs_x, abs_y, w, h, sides);
            } else {
                // Top border
                if top > 0 && bx.border_top_color != 0 {
                    self.emit_border_edge(
                        abs_x,
                        abs_y,
                        w,
                        top,
                        bx.border_top_color,
                        ts,
                        false,
                    );
                }
                // Bottom border
                if bottom > 0 && bx.border_bottom_color != 0 {
                    self.emit_border_edge(
                        abs_x,
                        abs_y + h - bottom,
                        w,
                        bottom,
                        bx.border_bottom_color,
                        bs,
                        false,
                    );
                }
                // Left border
                if left > 0 && bx.border_left_color != 0 {
                    let inner_h = (h - top - bottom).max(0);
                    self.emit_border_edge(
                        abs_x,
                        abs_y + top,
                        left,
                        inner_h,
                        bx.border_left_color,
                        ls,
                        true,
                    );
                }
                // Right border
                if right > 0 && bx.border_right_color != 0 {
                    let inner_h = (h - top - bottom).max(0);
                    self.emit_border_edge(
                        abs_x + w - right,
                        abs_y + top,
                        right,
                        inner_h,
                        bx.border_right_color,
                        rs,
                        true,
                    );
                }
            }
            if bx.effects.legend.is_some() {
                self.rounded_clip_stack.pop();
            }
        } else if bx.border_width > 0 && bx.border_color != 0 && bx.border_color != 0x00000000 {
            // Fallback: unified border (legacy path)
            let bw = scaled_border(bx.border_width, bx.effects.transform_sx, draw_w);
            let bh = scaled_border(bx.border_width, bx.effects.transform_sy, draw_h);
            let w = draw_w;
            let h = draw_h;
            self.push(
                abs_x,
                abs_y,
                w,
                bh,
                DrawKind::Rect {
                    color: bx.border_color,
                },
            );
            self.push(
                abs_x,
                abs_y + h - bh,
                w,
                bh,
                DrawKind::Rect {
                    color: bx.border_color,
                },
            );
            let inner_h = (h - bh * 2).max(0);
            self.push(
                abs_x,
                abs_y + bh,
                bw,
                inner_h,
                DrawKind::Rect {
                    color: bx.border_color,
                },
            );
            self.push(
                abs_x + w - bw,
                abs_y + bh,
                bw,
                inner_h,
                DrawKind::Rect {
                    color: bx.border_color,
                },
            );
        }

        // List marker.
        if let Some(ref marker) = bx.list_marker {
            let font_size = bx.font_size.max(1) as u16;
            let font_id = crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic);
            let width = self.measure_text_fragment_width(marker, font_id, font_size, 100);
            // The marker shares the baseline of the first line.
            let (_, ascent) = crate::layout::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
            let top = crate::layout::inline::first_baseline(bx).map_or(0, |baseline| baseline - ascent);
            let marker_x = if bx.list_marker_inside {
                // Block layout has added 20 pixels to the padding for it.
                abs_x + bx.border_left_width + bx.padding.left - 20
            } else if marker.starts_with(|c: char| c.is_alphanumeric()) {
                abs_x - width
            } else {
                abs_x - 9 - i32::from(font_size) * 11 / 16
            };
            if marker.starts_with('\u{2022}') {
                // A dot in proportion to the text, like other browsers.
                let part = ascent * 2 / 3;
                let size = ((part + 1) / 2).max(1);
                let x = if bx.list_marker_inside { marker_x } else { abs_x - part - 7 };
                let y = abs_y + top + 3 * (ascent - part) / 2;
                self.push(x, y, size, size, DrawKind::RoundedRect { color: bx.color, radii: [(size + 1) / 2; 4] });
            } else {
                self.push(
                    marker_x,
                    abs_y + top,
                    width.max(20),
                    draw_h,
                    DrawKind::Text {
                        color: bx.color,
                        font_id,
                        font_size,
                        scale_x_percent: 100,
                        letter_spacing: 0,
                        synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                        text: marker.clone(),
                    },
                );
            }
        }

        // Text fragment.
        if let Some(ref text) = bx.text {
            if !text.is_empty() && bx.font_size > 0 && bx.form_field.is_none() {
                let font_id = crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic);
                let scale_x_percent = crate::synthetic_font_width_scale_percent(bx.custom_font_id);
                let font_size = bx.font_size.max(1) as u16;
                let color = self.text_clip_color(bx).unwrap_or(bx.color);
                #[cfg(feature = "host")]
                if std::env::var_os("SURF_DEBUG_FLATTEN_TEXT").is_some()
                    && !text.trim().is_empty()
                    && (abs_y >= -200 && abs_y < 1200
                        || text.contains("Your")
                        || text.contains("Infrastructure"))
                {
                    eprintln!(
                        "[libwebview] flatten text x={} y={} w={} h={} color=0x{:08x} text={:?}",
                        abs_x, abs_y, draw_w, draw_h, color, text
                    );
                }

                // Text shadows (behind the text).
                for ts in &bx.text_shadows {
                    self.push(
                        abs_x + ts.offset_x,
                        abs_y + ts.offset_y,
                        draw_w,
                        draw_h,
                        DrawKind::Text {
                            color: ts.color,
                            font_id,
                            font_size,
                            scale_x_percent,
                            letter_spacing: bx.letter_spacing,
                            synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                            text: text.clone(),
                        },
                    );
                }

                if matches!(bx.background.clip, BackgroundClipVal::Text)
                    && matches!(
                        bx.background.image,
                        BackgroundImageVal::Gradient(_)
                    )
                    && draw_w > 1
                {
                    let chars: Vec<char> = text.chars().collect();
                    let count = chars.len();
                    if count > 1 {
                        let mut measured_widths = Vec::with_capacity(count);
                        let mut measured_total = 0i32;
                        for ch in &chars {
                            let mut s = String::new();
                            s.push(*ch);
                            let w = self
                                .measure_text_fragment_width(
                                    &s,
                                    font_id,
                                    font_size,
                                    scale_x_percent,
                                )
                                .max(1);
                            measured_widths.push(w);
                            measured_total = measured_total.saturating_add(w);
                        }
                        let total = measured_total.max(1) as i64;
                        let target = draw_w.max(1) as i64;
                        let mut measured_x = 0i32;
                        for (i, ch) in chars.into_iter().enumerate() {
                            let char_w = measured_widths[i];
                            let x0 = abs_x + ((measured_x as i64 * target) / total) as i32;
                            let x1 =
                                abs_x + (((measured_x + char_w) as i64 * target) / total) as i32;
                            let w = (x1 - x0).max(1);
                            let midpoint = measured_x + char_w / 2;
                            let t = if bx.background.text_width > 1 {
                                let fragment_midpoint = ((midpoint as i64 * target) / total) as i32;
                                let run_midpoint = bx.x - bx.background.text_origin_x + fragment_midpoint;
                                ((run_midpoint as i64 * 10000) / bx.background.text_width.max(1) as i64)
                                    .clamp(0, 10000) as i32
                            } else {
                                ((midpoint as i64 * 10000) / total) as i32
                            };
                            let mut s = String::new();
                            s.push(ch);
                            self.push(
                                x0,
                                abs_y,
                                w,
                                draw_h,
                                DrawKind::Text {
                                    color: self.text_clip_gradient_color_at(bx, t).unwrap_or(color),
                                    font_id,
                                    font_size,
                                    scale_x_percent,
                                    letter_spacing: bx.letter_spacing,
                                    synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                                    text: s,
                                },
                            );
                            measured_x = measured_x.saturating_add(char_w);
                        }
                    } else {
                        self.push(
                            abs_x,
                            abs_y,
                            draw_w,
                            draw_h,
                            DrawKind::Text {
                                color,
                                font_id,
                                font_size,
                                scale_x_percent,
                                letter_spacing: bx.letter_spacing,
                                synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                                text: text.clone(),
                            },
                        );
                    }
                } else {
                    self.push(
                        abs_x,
                        abs_y,
                        draw_w,
                        draw_h,
                        DrawKind::Text {
                            color,
                            font_id,
                            font_size,
                            scale_x_percent,
                            letter_spacing: bx.letter_spacing,
                            synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                            text: text.clone(),
                        },
                    );
                }

                // Text decorations with sub-property support.
                let deco_color = if bx.text_decoration_color != 0 {
                    bx.text_decoration_color
                } else {
                    color
                };
                let deco_thick = if bx.text_decoration_thickness > 0 {
                    bx.text_decoration_thickness
                } else {
                    (font_size as i32 / 16).max(1)
                };
                let deco_offset = bx.text_underline_offset;

                // Overline.
                if bx.text_decoration == TextDeco::Overline {
                    self.emit_text_deco_line(
                        abs_x,
                        abs_y,
                        draw_w,
                        deco_thick,
                        deco_color,
                        bx.text_decoration_style,
                    );
                }

                // Underline — only if text-decoration says so (not just because it's a link).
                // Per CSS spec, `text-decoration: none` on a link suppresses the underline.
                if bx.text_decoration == TextDeco::Underline {
                    // A little below the baseline, as fonts ask for.
                    let (_, ascent) = crate::layout::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
                    let gap = if deco_offset != 0 { deco_offset } else { (font_size as i32 / 9).max(1) };
                    let y_pos = abs_y + ascent + gap;
                    self.emit_text_deco_line(
                        abs_x,
                        y_pos,
                        draw_w,
                        deco_thick,
                        deco_color,
                        bx.text_decoration_style,
                    );
                }

                // Line-through.
                if bx.text_decoration == TextDeco::LineThrough {
                    self.emit_text_deco_line(
                        abs_x,
                        abs_y + draw_h / 2,
                        draw_w,
                        deco_thick,
                        deco_color,
                        bx.text_decoration_style,
                    );
                }
            }
        }

        // Image.
        if let Some(ref src) = bx.image_src {
            let dw = bx.image_width.unwrap_or(draw_w);
            let dh = bx.image_height.unwrap_or(draw_h);
            let image_x = abs_x + bx.border_left_width + bx.padding.left;
            let image_y = abs_y + bx.border_top_width + bx.padding.top;
            self.push(
                image_x,
                image_y,
                dw,
                dh,
                DrawKind::Image {
                    src: src.clone(),
                    radii: {
                        // The corners belong to the border box; the content
                        // has what the border and the padding leave of them.
                        let edge = [
                            bx.border_left_width + bx.padding.left,
                            bx.border_top_width + bx.padding.top,
                            bx.border_right_width + bx.padding.right,
                            bx.border_bottom_width + bx.padding.bottom,
                        ].into_iter().max().unwrap_or(0).max(0);
                        radii.map(|radius| (radius - edge).max(0))
                    },
                    intrinsic_scale: [1000; 2],
                    object_fit: bx.effects.object_fit,
                    object_position_x: bx.effects.object_position_x,
                    object_position_x_is_percent: bx.effects.object_position_x_is_percent,
                    object_position_y: bx.effects.object_position_y,
                    object_position_y_is_percent: bx.effects.object_position_y_is_percent,
                },
            );
        }

        // Form control pixel drawing.
        // Native-widget controls are generally rendered by the anyui toolkit.
        // Controls switched to canvas mode via `appearance: none` are painted here.
        if let Some(kind) = bx.form_field {
            match kind {
                FormFieldKind::Submit | FormFieldKind::ButtonEl | FormFieldKind::Reset => {
                    self.emit_submit(abs_x, abs_y, bx);
                }
                FormFieldKind::TextInput | FormFieldKind::Password | FormFieldKind::Number
                | FormFieldKind::Textarea | FormFieldKind::Date | FormFieldKind::Time
                | FormFieldKind::DatetimeLocal | FormFieldKind::Month | FormFieldKind::Week => {
                    self.emit_text_input(abs_x, abs_y, bx);
                }
                // Without an appearance the styles of the page show them.
                FormFieldKind::Checkbox | FormFieldKind::Radio if bx.appearance_none => {}
                FormFieldKind::Checkbox => {
                    self.emit_checkbox(abs_x, abs_y, bx);
                }
                FormFieldKind::Radio => {
                    self.emit_radio(abs_x, abs_y, bx);
                }
                FormFieldKind::Progress => {
                    self.emit_progress(abs_x, abs_y, bx);
                }
                FormFieldKind::Meter => {
                    self.emit_meter(abs_x, abs_y, bx);
                }
                FormFieldKind::File => {
                    self.emit_submit(abs_x, abs_y, bx);
                }
                FormFieldKind::Color => {
                    self.emit_color_swatch(abs_x, abs_y, bx);
                }
                FormFieldKind::Select => {
                    if self.headless || bx.form.size <= 1 {
                        self.emit_select(abs_x, abs_y, bx);
                    }
                }
                FormFieldKind::Range => {
                    if self.headless || bx.appearance_none {
                        self.emit_range(abs_x, abs_y, bx);
                    }
                }
                _ => {}
            }
        }

        // Outline (drawn outside the border box).
        if bx.effects.outline_width > 0
            && bx.effects.outline_color != 0
            && !matches!(
                bx.effects.outline_style,
                crate::style::BorderStyleVal::None | crate::style::BorderStyleVal::Hidden
            )
        {
            let ow = bx.effects.outline_width;
            let off = bx.effects.outline_offset;
            let ox = abs_x - ow - off;
            let oy = abs_y - ow - off;
            let ow_total = draw_w + (ow + off) * 2;
            let oh_total = draw_h + (ow + off) * 2;
            if has_radius {
                self.push(ox, oy, ow_total, oh_total, DrawKind::RoundedBorder {
                    color: bx.effects.outline_color,
                    radii: radii.map(|r| if r == 0 { 0 } else { (r + ow + off).max(0) }),
                    widths: [ow; 4],
                });
            } else {
            // Top
            self.push(
                ox,
                oy,
                ow_total,
                ow,
                DrawKind::Rect {
                    color: bx.effects.outline_color,
                },
            );
            // Bottom
            self.push(
                ox,
                oy + oh_total - ow,
                ow_total,
                ow,
                DrawKind::Rect {
                    color: bx.effects.outline_color,
                },
            );
            // Left
            let inner_h = (oh_total - ow * 2).max(0);
            self.push(
                ox,
                oy + ow,
                ow,
                inner_h,
                DrawKind::Rect {
                    color: bx.effects.outline_color,
                },
            );
            // Right
            self.push(
                ox + ow_total - ow,
                oy + ow,
                ow,
                inner_h,
                DrawKind::Rect {
                    color: bx.effects.outline_color,
                },
            );
            }
        }

        }

        // Recurse into children, with optional clip rect for overflow:hidden.
        // Note: draw_h == 0 is intentionally allowed here (height: 0; overflow: hidden
        // must clip ALL child content — a zero-height clip rect achieves this).
        let pushed_clip = bx.overflow_hidden && draw_w > 0;
        if pushed_clip {
            self.push_clip((abs_x, abs_y, draw_w, draw_h), radii);
        }

        let outer_bases = self.clip_bases;
        let (absolute, fixed) = bx.contains_positioned();
        if absolute {
            self.clip_bases.0 = self.clip_stack.len();
        }
        if fixed {
            self.clip_bases.1 = self.clip_stack.len();
        }
        if self.place == CONTEXT_BOX {
            self.place = PLAIN_CONTENT;
        }
        // Apply scroll offsets for overflow:auto/scroll containers.
        // Children are shifted by -scroll_top/-scroll_left so content scrolls.
        let (cx, cy) = (abs_x - bx.scroll_left, abs_y - bx.scroll_top);

        for child in bx.children_in_order() {
            self.flatten(child, cx, cy);
        }
        self.clip_bases = outer_bases;

        if pushed_clip {
            self.pop_clip();
        }
        self.mask_stack.truncate(outer_masks);
        self.colors = parent_colors;
        if pushed_opacity {
            self.opacity_stack.pop();
        }
        if pushed_rotation {
            self.rotation_stack.pop();
        }
        if path.is_some() {
            self.pop_clip();
        }
        if positioned.is_some() {
            self.pop_clip();
        }
    }
}

#[cfg(feature = "host")]
fn debug_flatten_trace_node(node_id: Option<usize>) -> bool {
    let Some(node_id) = node_id else {
        return false;
    };
    let Some(spec) = std::env::var_os("SURF_DEBUG_FLATTEN_NODES") else {
        return false;
    };
    let Some(spec) = spec.to_str() else {
        return false;
    };
    spec.split(',')
        .filter_map(|part| part.trim().parse::<usize>().ok())
        .any(|id| id == node_id)
}
