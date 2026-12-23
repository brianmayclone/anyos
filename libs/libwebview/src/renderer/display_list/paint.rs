impl DisplayList {
    fn emit_border_edge(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        style: crate::style::BorderStyleVal,
        vertical: bool,
    ) {
        use crate::style::BorderStyleVal;
        match style {
            BorderStyleVal::Dashed => {
                // Dashed: dash_len = 3 * border_width, gap = same
                let bw = if vertical { w } else { h };
                let dash = (bw * 3).max(3);
                self.push(
                    x,
                    y,
                    w,
                    h,
                    DrawKind::DashedLine {
                        color,
                        dash_len: dash,
                        gap_len: dash,
                        vertical,
                    },
                );
            }
            BorderStyleVal::Dotted => {
                // Dotted: dash = border_width (square dots), gap = border_width
                let bw = if vertical { w } else { h };
                let dot = bw.max(1);
                self.push(
                    x,
                    y,
                    w,
                    h,
                    DrawKind::DashedLine {
                        color,
                        dash_len: dot,
                        gap_len: dot,
                        vertical,
                    },
                );
            }
            BorderStyleVal::Double => {
                // Double: two lines with a gap in between.
                let bw = if vertical { w } else { h };
                let line_w = (bw / 3).max(1);
                if vertical {
                    // Two vertical lines, left and right of the border area.
                    self.push(x, y, line_w, h, DrawKind::Rect { color });
                    self.push(x + w - line_w, y, line_w, h, DrawKind::Rect { color });
                } else {
                    // Two horizontal lines, top and bottom of the border area.
                    self.push(x, y, w, line_w, DrawKind::Rect { color });
                    self.push(x, y + h - line_w, w, line_w, DrawKind::Rect { color });
                }
            }
            BorderStyleVal::Groove => {
                // Groove: 3D inset effect — dark top-left, light bottom-right.
                let half = if vertical { w / 2 } else { h / 2 };
                let half = half.max(1);
                let dark = darken_color(color, 60);
                let light = lighten_color(color, 60);
                if vertical {
                    self.push(x, y, half, h, DrawKind::Rect { color: dark });
                    self.push(x + half, y, w - half, h, DrawKind::Rect { color: light });
                } else {
                    self.push(x, y, w, half, DrawKind::Rect { color: dark });
                    self.push(x, y + half, w, h - half, DrawKind::Rect { color: light });
                }
            }
            BorderStyleVal::Ridge => {
                // Ridge: opposite of groove.
                let half = if vertical { w / 2 } else { h / 2 };
                let half = half.max(1);
                let dark = darken_color(color, 60);
                let light = lighten_color(color, 60);
                if vertical {
                    self.push(x, y, half, h, DrawKind::Rect { color: light });
                    self.push(x + half, y, w - half, h, DrawKind::Rect { color: dark });
                } else {
                    self.push(x, y, w, half, DrawKind::Rect { color: light });
                    self.push(x, y + half, w, h - half, DrawKind::Rect { color: dark });
                }
            }
            BorderStyleVal::Inset => {
                let dark = darken_color(color, 40);
                self.push(x, y, w, h, DrawKind::Rect { color: dark });
            }
            BorderStyleVal::Outset => {
                self.push(x, y, w, h, DrawKind::Rect { color });
            }
            BorderStyleVal::None | BorderStyleVal::Hidden => {}
            _ => {
                // Solid (default)
                self.push(x, y, w, h, DrawKind::Rect { color });
            }
        }
    }

    fn emit_collapsed_border_triangles(
        &mut self,
        abs_x: i32,
        abs_y: i32,
        bx: &LayoutBox,
        [top, right, bottom, left]: [i32; 4],
        ts: crate::style::BorderStyleVal,
        rs: crate::style::BorderStyleVal,
        bs: crate::style::BorderStyleVal,
        ls: crate::style::BorderStyleVal,
    ) {
        let w = left + right;
        let h = top + bottom;
        let apex_x = left;
        let apex_y = top;
        crate::debug_surf!(
            "[renderer] collapsed-border-triangles x={} y={} w={} h={} borders=({}, {}, {}, {}) colors=({:08X}, {:08X}, {:08X}, {:08X})",
            abs_x,
            abs_y,
            w,
            h,
            top,
            right,
            bottom,
            left,
            bx.border_top_color,
            bx.border_right_color,
            bx.border_bottom_color,
            bx.border_left_color
        );

        if top > 0 && bx.border_top_color != 0 {
            self.emit_border_triangle(
                abs_x,
                abs_y,
                w,
                h,
                bx.border_top_color,
                ts,
                (0, top),
                (w, top),
                (apex_x, 0),
            );
        }
        if bottom > 0 && bx.border_bottom_color != 0 {
            self.emit_border_triangle(
                abs_x,
                abs_y,
                w,
                h,
                bx.border_bottom_color,
                bs,
                (0, h - bottom),
                (w, h - bottom),
                (apex_x, h),
            );
        }
        if left > 0 && bx.border_left_color != 0 {
            self.emit_border_triangle(
                abs_x,
                abs_y,
                w,
                h,
                bx.border_left_color,
                ls,
                (left, 0),
                (left, h),
                (0, apex_y),
            );
        }
        if right > 0 && bx.border_right_color != 0 {
            self.emit_border_triangle(
                abs_x,
                abs_y,
                w,
                h,
                bx.border_right_color,
                rs,
                (w - right, 0),
                (w - right, h),
                (w, apex_y),
            );
        }
    }

    fn emit_border_triangle(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        style: crate::style::BorderStyleVal,
        p0: (i32, i32),
        p1: (i32, i32),
        p2: (i32, i32),
    ) {
        use crate::style::BorderStyleVal;
        match style {
            BorderStyleVal::None | BorderStyleVal::Hidden => {}
            _ => self.push(x, y, w, h, DrawKind::Triangle { color, p0, p1, p2 }),
        }
    }

    /// Get per-side border styles from the LayoutBox.
    fn border_styles_for(
        &self,
        bx: &LayoutBox,
    ) -> (
        crate::style::BorderStyleVal,
        crate::style::BorderStyleVal,
        crate::style::BorderStyleVal,
        crate::style::BorderStyleVal,
    ) {
        use crate::style::BorderStyleVal;
        let fallback = BorderStyleVal::Solid;
        let ts = if bx.border_top_style != BorderStyleVal::None {
            bx.border_top_style
        } else {
            fallback
        };
        let rs = if bx.border_right_style != BorderStyleVal::None {
            bx.border_right_style
        } else {
            fallback
        };
        let bs = if bx.border_bottom_style != BorderStyleVal::None {
            bx.border_bottom_style
        } else {
            fallback
        };
        let ls = if bx.border_left_style != BorderStyleVal::None {
            bx.border_left_style
        } else {
            fallback
        };
        (ts, rs, bs, ls)
    }

    /// Emit draw commands for a linear gradient background.
    /// Emit a text decoration line (underline/overline/line-through) with style support.
    fn emit_text_deco_line(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        thickness: i32,
        color: u32,
        style: crate::style::TextDecorationStyle,
    ) {
        use crate::style::TextDecorationStyle;
        match style {
            TextDecorationStyle::Solid => {
                self.push(x, y, w, thickness, DrawKind::Rect { color });
            }
            TextDecorationStyle::Double => {
                let t = thickness.max(1);
                self.push(x, y, w, t, DrawKind::Rect { color });
                self.push(x, y + t * 2, w, t, DrawKind::Rect { color });
            }
            TextDecorationStyle::Dotted => {
                self.push(
                    x,
                    y,
                    w,
                    thickness,
                    DrawKind::DashedLine {
                        color,
                        dash_len: thickness,
                        gap_len: thickness,
                        vertical: false,
                    },
                );
            }
            TextDecorationStyle::Dashed => {
                let dash = (thickness * 3).max(3);
                self.push(
                    x,
                    y,
                    w,
                    thickness,
                    DrawKind::DashedLine {
                        color,
                        dash_len: dash,
                        gap_len: dash,
                        vertical: false,
                    },
                );
            }
            TextDecorationStyle::Wavy => {
                // Approximate wavy as alternating up/down segments.
                let wave_len = (thickness * 4).max(4);
                let half = wave_len / 2;
                let mut pos = 0;
                while pos < w {
                    let seg = half.min(w - pos);
                    // Up segment
                    self.push(
                        x + pos,
                        y - thickness,
                        seg,
                        thickness,
                        DrawKind::Rect { color },
                    );
                    pos += half;
                    if pos >= w {
                        break;
                    }
                    let seg = half.min(w - pos);
                    // Down segment
                    self.push(
                        x + pos,
                        y + thickness,
                        seg,
                        thickness,
                        DrawKind::Rect { color },
                    );
                    pos += half;
                }
            }
        }
    }

    /// Whether one tile, placed in the painted area itself, is all there is.
    fn fills_area(layer: &crate::style::ImageLayer, bx: &LayoutBox) -> bool {
        use crate::style::{BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal, LayerLength};
        let borders = bx.border_top_width | bx.border_right_width | bx.border_bottom_width | bx.border_left_width;
        let padding = bx.padding.top | bx.padding.right | bx.padding.bottom | bx.padding.left;
        let same_area = layer.clip == layer.origin || match (layer.clip, layer.origin) {
            (BackgroundClipVal::ContentBox, _) | (_, BackgroundClipVal::ContentBox) => borders | padding == 0,
            _ => borders == 0,
        };
        if !same_area || layer.x.offset != 0 || layer.y.offset != 0 {
            return false;
        }
        match (&layer.image, layer.size) {
            (_, BackgroundSizeVal::Cover) => true,
            (BackgroundImageVal::Url(_), BackgroundSizeVal::Auto | BackgroundSizeVal::Contain) =>
                layer.repeat == BackgroundRepeatVal::NoRepeat,
            (BackgroundImageVal::Url(_), BackgroundSizeVal::Explicit(w, h)) =>
                w > 0 && h > 0 && layer.repeat == BackgroundRepeatVal::NoRepeat,
            (BackgroundImageVal::Url(_), BackgroundSizeVal::Relative(..)) => false,
            (_, BackgroundSizeVal::Auto | BackgroundSizeVal::Contain) => true,
            (_, BackgroundSizeVal::Relative(LayerLength::Percent(10000), LayerLength::Percent(10000))) => true,
            _ => false,
        }
    }

    fn emit_background_layer(&mut self, abs_x: i32, abs_y: i32, bx: &LayoutBox, layer: &crate::style::ImageLayer) {
        use crate::style::BackgroundImageVal;
        if matches!(layer.clip, BackgroundClipVal::Text) {
            return;
        }
        let (bg_x, bg_y, bg_w, bg_h) = self.box_area_rect(abs_x, abs_y, bx, layer.clip);
        if bg_w <= 0 || bg_h <= 0 {
            return;
        }
        if !Self::fills_area(layer, bx) {
            let scaled = |(x, y, w, h): (i32, i32, i32, i32)| {
                (x, y, (w as i64 * bx.transform_sx as i64 / 1000) as i32, (h as i64 * bx.transform_sy as i64 / 1000) as i32)
            };
            let clip_rect = scaled((bg_x, bg_y, bg_w, bg_h));
            let mut kind = crate::renderer::MaskLayer {
                clip_rect,
                origin_rect: scaled(self.box_area_rect(abs_x, abs_y, bx, layer.origin)),
                image: layer.image.clone(),
                size: layer.size,
                repeat: layer.repeat,
                position_x: layer.x.value,
                position_x_is_percent: layer.x.percent,
                position_y: layer.y.value,
                position_y_is_percent: layer.y.percent,
                offset: [layer.x.offset, layer.y.offset],
                scale: [bx.transform_sx, bx.transform_sy],
            };
            crate::renderer::raster::resolve_layer_stops(&mut kind);
            if clip_rect.2 > 0 && clip_rect.3 > 0 {
                self.push(clip_rect.0, clip_rect.1, clip_rect.2, clip_rect.3, DrawKind::Layer(alloc::boxed::Box::new(kind)));
            }
            return;
        }
        match &layer.image {
            BackgroundImageVal::LinearGradient { angle_deg, stops } => {
                if stops.len() < 2 {
                    return;
                }
                // Preserve both axes and the full gradient origin across tiles.
                let mut stops = stops.clone();
                let length = crate::renderer::raster::gradient_axis(*angle_deg, bg_w, bg_h).2;
                crate::style::GradientStop::resolve_lengths(&mut stops, length);
                self.push(bg_x, bg_y, bg_w, bg_h, DrawKind::LinearGradient {
                    angle_deg: *angle_deg,
                    stops,
                });
            }
            BackgroundImageVal::RadialGradient {
                center_x,
                center_y,
                radii_pct,
                stops,
            } => {
                if stops.len() < 2 {
                    return;
                }
                self.push(
                    bg_x,
                    bg_y,
                    bg_w,
                    bg_h,
                    DrawKind::RadialGradient {
                        center_x: *center_x,
                        center_y: *center_y,
                        radii_pct: *radii_pct,
                        stops: stops.clone(),
                    },
                );
            }
            BackgroundImageVal::ConicGradient {
                from_deg,
                center_x,
                center_y,
                stops,
            } => {
                if stops.len() < 2 {
                    return;
                }
                self.push(
                    bg_x,
                    bg_y,
                    bg_w,
                    bg_h,
                    DrawKind::ConicGradient {
                        from_deg: *from_deg,
                        center_x: *center_x,
                        center_y: *center_y,
                        stops: stops.clone(),
                    },
                );
            }
            BackgroundImageVal::Url(ref src) => {
                if !src.is_empty() {
                    // A sized SVG viewport keeps the default xMidYMid meet
                    // transform even when CSS specifies both dimensions.
                    // Position the viewport first and center its artwork inside.
                    let fit_svg = matches!(layer.size, crate::style::BackgroundSizeVal::Explicit(w, h) if w > 0 && h > 0)
                        && src.starts_with("data:image/svg+xml");
                    let (img_w, img_h, object_fit) = match layer.size {
                        crate::style::BackgroundSizeVal::Explicit(w, h) => (
                            if w > 0 { w } else { bg_w },
                            if h > 0 { h } else { bg_h },
                            if fit_svg { crate::style::ObjectFit::Contain } else { crate::style::ObjectFit::Fill },
                        ),
                        crate::style::BackgroundSizeVal::Cover => {
                            (bg_w, bg_h, crate::style::ObjectFit::Cover)
                        }
                        crate::style::BackgroundSizeVal::Contain => {
                            (bg_w, bg_h, crate::style::ObjectFit::Contain)
                        }
                        crate::style::BackgroundSizeVal::Auto | crate::style::BackgroundSizeVal::Relative(..) => {
                            (bg_w, bg_h, crate::style::ObjectFit::None)
                        }
                    };
                    // Intrinsic and fitted images are positioned at raster time,
                    // once the source dimensions are known. Moving the clip box
                    // itself would cull sprites whose origin lies outside it.
                    let explicit = matches!(layer.size, crate::style::BackgroundSizeVal::Explicit(..));
                    let intrinsic_scale = [bx.transform_sx, bx.transform_sy];
                    let scale = |n: i32, factor: i32| {
                        (n as i64 * factor as i64 / 1000).clamp(i32::MIN as i64, i32::MAX as i64) as i32
                    };
                    let bg_w = scale(bg_w, bx.transform_sx);
                    let bg_h = scale(bg_h, bx.transform_sy);
                    let img_w = scale(img_w, bx.transform_sx);
                    let img_h = scale(img_h, bx.transform_sy);
                    if bg_w <= 0 || bg_h <= 0 || img_w <= 0 || img_h <= 0 {
                        return;
                    }
                    let position = |origin: i32, free: i32, value: i32, percent: bool, factor: i32| {
                        let value = if percent { value } else { scale(value, factor) };
                        if explicit {
                            let delta = crate::renderer::raster_utils::resolve_object_position_offset(free, value, percent);
                            (origin.saturating_add(delta), if fit_svg { 5000 } else { 0 }, true)
                        } else {
                            (origin, value, percent)
                        }
                    };
                    let (img_x, object_position_x, object_position_x_is_percent) = position(
                        bg_x, bg_w - img_w, layer.x.value, layer.x.percent, bx.transform_sx,
                    );
                    let (img_y, object_position_y, object_position_y_is_percent) = position(
                        bg_y, bg_h - img_h, layer.y.value, layer.y.percent, bx.transform_sy,
                    );
                    self.push_clip((bg_x, bg_y, bg_w, bg_h), [0; 4]);
                    self.push(
                        img_x,
                        img_y,
                        img_w,
                        img_h,
                        DrawKind::Image {
                            src: src.clone(),
                            radii: self.background_clip_radii(bx, bg_w, bg_h),
                            intrinsic_scale,
                            object_fit,
                            object_position_x,
                            object_position_x_is_percent,
                            object_position_y,
                            object_position_y_is_percent,
                        },
                    );
                    self.pop_clip();
                }
            }
            _ => {}
        }
    }

    fn default_accent_color(&self) -> u32 {
        0xFF0A84FF
    }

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

    fn default_control_border(&self, bx: &LayoutBox) -> u32 {
        if bx.border_color != 0 {
            bx.border_color
        } else if bx.border_top_color != 0 {
            bx.border_top_color
        } else if bx.uses_dark_color_scheme {
            0xFF8A8A8A
        } else {
            0xFF767676
        }
    }

    fn background_paint_rect(
        &self,
        abs_x: i32,
        abs_y: i32,
        bx: &LayoutBox,
    ) -> (i32, i32, i32, i32) {
        self.box_area_rect(abs_x, abs_y, bx, bx.background_clip)
    }

    fn box_area_rect(
        &self,
        abs_x: i32,
        abs_y: i32,
        bx: &LayoutBox,
        area: BackgroundClipVal,
    ) -> (i32, i32, i32, i32) {
        let left_inset = match area {
            BackgroundClipVal::BorderBox => 0,
            BackgroundClipVal::PaddingBox => bx.border_left_width.max(0),
            BackgroundClipVal::ContentBox => (bx.border_left_width + bx.padding.left).max(0),
            BackgroundClipVal::Text => (bx.border_left_width + bx.padding.left).max(0),
        };
        let right_inset = match area {
            BackgroundClipVal::BorderBox => 0,
            BackgroundClipVal::PaddingBox => bx.border_right_width.max(0),
            BackgroundClipVal::ContentBox => (bx.border_right_width + bx.padding.right).max(0),
            BackgroundClipVal::Text => (bx.border_right_width + bx.padding.right).max(0),
        };
        let top_inset = match area {
            BackgroundClipVal::BorderBox => 0,
            BackgroundClipVal::PaddingBox => bx.border_top_width.max(0),
            BackgroundClipVal::ContentBox => (bx.border_top_width + bx.padding.top).max(0),
            BackgroundClipVal::Text => (bx.border_top_width + bx.padding.top).max(0),
        };
        let bottom_inset = match area {
            BackgroundClipVal::BorderBox => 0,
            BackgroundClipVal::PaddingBox => bx.border_bottom_width.max(0),
            BackgroundClipVal::ContentBox => (bx.border_bottom_width + bx.padding.bottom).max(0),
            BackgroundClipVal::Text => (bx.border_bottom_width + bx.padding.bottom).max(0),
        };
        let w = (bx.width - left_inset - right_inset).max(0);
        let h = (bx.height - top_inset - bottom_inset).max(0);
        (abs_x + left_inset, abs_y + top_inset, w, h)
    }

    fn background_clip_radii(&self, bx: &LayoutBox, bg_w: i32, bg_h: i32) -> [i32; 4] {
        let radii = self.border_radii_for_rect(bx, bg_w, bg_h);
        let inset_x = match bx.background_clip {
            BackgroundClipVal::BorderBox => 0,
            BackgroundClipVal::PaddingBox => bx.border_left_width.max(bx.border_right_width).max(0),
            BackgroundClipVal::ContentBox => (bx.border_left_width + bx.padding.left)
                .max(bx.border_right_width + bx.padding.right)
                .max(0),
            BackgroundClipVal::Text => (bx.border_left_width + bx.padding.left)
                .max(bx.border_right_width + bx.padding.right)
                .max(0),
        };
        let inset_y = match bx.background_clip {
            BackgroundClipVal::BorderBox => 0,
            BackgroundClipVal::PaddingBox => bx.border_top_width.max(bx.border_bottom_width).max(0),
            BackgroundClipVal::ContentBox => (bx.border_top_width + bx.padding.top)
                .max(bx.border_bottom_width + bx.padding.bottom)
                .max(0),
            BackgroundClipVal::Text => (bx.border_top_width + bx.padding.top)
                .max(bx.border_bottom_width + bx.padding.bottom)
                .max(0),
        };
        [
            (radii[0] - inset_x.max(inset_y)).max(0),
            (radii[1] - inset_x.max(inset_y)).max(0),
            (radii[2] - inset_x.max(inset_y)).max(0),
            (radii[3] - inset_x.max(inset_y)).max(0),
        ]
    }

    /// An inner shadow fills the padding box around a hole, which has the
    /// offset of the shadow and is smaller by its spread
    /// (CSS Backgrounds 3, section 6.1).
    fn emit_inset_shadow(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        bx: &LayoutBox,
        shadow: &crate::style::BoxShadowVal,
        radii: [i32; 4],
    ) {
        let (left, top) = (bx.border_left_width, bx.border_top_width);
        let w = w - left - bx.border_right_width;
        let h = h - top - bx.border_bottom_width;
        if w <= 0 || h <= 0 || shadow.color >> 24 == 0 {
            return;
        }
        let (x, y) = (x + left, y + top);
        let border = left.max(top).max(bx.border_right_width).max(bx.border_bottom_width);
        let radii = radii.map(|r| (r - border).max(0));
        let radius = radii.iter().copied().max().unwrap_or(0);
        self.push_clip((x, y, w, h), radii);
        // The blur is a stack of holes, from the smallest to the largest.
        let offsets: &[i32] = if shadow.blur > 0 { &[-88, -52, -24, 0, 24, 52, 88] } else { &[0] };
        let mut accumulated = 0;
        for (step, offset) in offsets.iter().enumerate() {
            let target = ((shadow.color >> 24) * (step as u32 + 1) + offsets.len() as u32 / 2)
                / offsets.len() as u32;
            if target <= accumulated {
                continue;
            }
            let rest = 255 - accumulated;
            let alpha = ((target - accumulated) * 255 + rest / 2) / rest;
            accumulated = target;
            let color = (shadow.color & 0x00ff_ffff) | (alpha << 24);
            let grow = shadow.blur.saturating_mul(*offset) / 100 - shadow.spread;
            let hole = (
                x + shadow.offset_x - grow,
                y + shadow.offset_y - grow,
                (w + grow * 2).max(0),
                (h + grow * 2).max(0),
            );
            if radius > 0 {
                self.rounded_clip_stack.push(RoundedClip {
                    exclude: true,
                    rect: hole,
                    radii: radii.map(|r| if r == 0 { 0 } else { (r + grow).max(0) }),
                    inverse: self.rotation_stack.last().copied().map(DrawRotation::inverse),
                });
            }
            // Leave out the inside of the hole, which no corner reaches.
            let corner = if radius > 0 { (radius + grow).max(0) } else { 0 };
            let x0 = (hole.0 + corner).clamp(x, x + w);
            let y0 = (hole.1 + corner).clamp(y, y + h);
            let x1 = (hole.0 + hole.2 - corner).clamp(x0, x + w);
            let y1 = (hole.1 + hole.3 - corner).clamp(y0, y + h);
            for (rx, ry, rw, rh) in [
                (x, y, w, y0 - y),
                (x, y1, w, y + h - y1),
                (x, y0, x0 - x, y1 - y0),
                (x1, y0, x + w - x1, y1 - y0),
            ] {
                if rw > 0 && rh > 0 {
                    self.push(rx, ry, rw, rh, DrawKind::Rect { color });
                }
            }
            if radius > 0 {
                self.rounded_clip_stack.pop();
            }
        }
        self.pop_clip();
    }

    fn should_clip_background(&self, bx: &LayoutBox) -> bool {
        matches!(
            bx.background_clip,
            BackgroundClipVal::PaddingBox | BackgroundClipVal::ContentBox
        )
    }

    /// Keep a cheap rectangular intersection for tile culling. Rotated or
    /// rounded edges also need a coverage check in the clip's local space.
    fn push_clip(&mut self, rect: (i32, i32, i32, i32), radii: [i32; 4]) {
        let rotation = self.rotation_stack.last().copied();
        let bounds = rotation.map_or(rect, |r| r.bounds(rect));
        let clip = if let Some(&((cx, cy, cw, ch), _)) = self.clip_stack.last() {
            let x0 = bounds.0.max(cx);
            let y0 = bounds.1.max(cy);
            let x1 = bounds.0.saturating_add(bounds.2).min(cx.saturating_add(cw));
            let y1 = bounds.1.saturating_add(bounds.3).min(cy.saturating_add(ch));
            (x0, y0, x1.saturating_sub(x0).max(0), y1.saturating_sub(y0).max(0))
        } else {
            bounds
        };
        self.clip_stack.push((clip, self.rounded_clip_stack.len()));
        if rotation.is_some() || radii.iter().any(|&radius| radius > 0) {
            self.rounded_clip_stack.push(RoundedClip {
                rect, radii, inverse: rotation.map(DrawRotation::inverse), exclude: false,
            });
        }
    }

    fn pop_clip(&mut self) {
        if let Some((_, depth)) = self.clip_stack.pop() {
            self.rounded_clip_stack.truncate(depth);
        }
    }
}
