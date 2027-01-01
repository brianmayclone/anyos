impl DisplayList {
    fn emit_submit(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        let label_text = if let Some(ref t) = bx.text {
            t.clone()
        } else {
            String::from("Submit")
        };

        // Center text in button.
        let font_size = bx.font_size;
        let text_color = self.default_control_fg(bx);
        let font_id = crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic);
        let (tw, _) = libfont_client::measure(font_id, font_size.face(), &label_text);
        // Indentation consumes inline space before centering. Keep an
        // offscreen label in the form value, outside the button's paint.
        let tx = x.saturating_add((bx.width - tw as i32).saturating_add(bx.form.text_indent) / 2);
        if tx.saturating_add(tw as i32) <= x || tx >= x.saturating_add(bx.width) {
            return;
        }
        self.push_clip((x, y, bx.width, bx.height), [0; 4]);
        let ty = y + (bx.height - font_size.px()) / 2;
        self.push(
            tx,
            ty,
            tw as i32,
            font_size.px(),
            DrawKind::Text {
                color: text_color,
                font_id,
                font_size,
                scale_x_percent: 100,
                letter_spacing: 0,
                synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                text: label_text,
                rtl: bx.text_rtl,
                logical_dx: bx.text_logical_dx,
                visual: None,
            },
        );
        self.pop_clip();
    }

    /// Draw the value or the placeholder of an editor.
    fn emit_text_input(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        // The editable widget owns its live text. A second copy in the
        // underlying tile shows through transparent fields after editing.
        if !self.headless {
            return;
        }
        let value = bx.form.value.as_deref().filter(|value| !value.is_empty());
        let hint = bx.effects.part.map_or(crate::style::parts::PLACEHOLDER, |part| part.color);
        let color = if value.is_some() { self.default_control_fg(bx) } else { hint };
        let Some(text) = value.or(bx.form.placeholder.as_deref()).filter(|text| !text.is_empty()) else { return };
        let password = bx.form_field == Some(FormFieldKind::Password) && value.is_some();
        let (line, _) = crate::layout::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
        let left = x + bx.border_left_width + bx.padding.left;
        let width = bx.width - (left - x) - bx.border_right_width - bx.padding.right;
        let top = bx.border_top_width + bx.padding.top;
        let height = bx.height - top - bx.border_bottom_width - bx.padding.bottom;
        self.push_clip((left, y, width.max(0), bx.height), [0; 4]);
        if bx.form_field == Some(FormFieldKind::Textarea) {
            for (row, part) in text.split('\n').enumerate() {
                self.control_text(left, y + top + row as i32 * line, width, part, color, bx);
            }
        } else if password {
            let dots: String = text.chars().map(|_| '\u{2022}').collect();
            self.control_text(left, y + top + (height - line) / 2, width, &dots, color, bx);
        } else {
            self.control_text(left, y + top + (height - line) / 2, width, text, color, bx);
        }
        self.pop_clip();
    }

    /// Draw the button of a file field and the name of its file.
    fn emit_file(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        use crate::layout::controls::{FILE_BUTTON, FILE_BUTTON_PADDING, FILE_GAP, NO_FILE};
        let (line, _) = crate::layout::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
        let font_id = crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic);
        let left = x + bx.border_left_width + bx.padding.left;
        let width = (x + bx.width - bx.border_right_width - bx.padding.right - left).max(0);
        let button = libfont_client::measure(font_id, bx.font_size.face(), FILE_BUTTON).0 as i32 + 2 * FILE_BUTTON_PADDING;
        let height = line + 6;
        let top = y + (bx.height - height) / 2;
        let (ground, ink) = if bx.uses_dark_color_scheme { (0xFF3B3B3B, 0xFFF5F5F5) } else { (0xFFEFEFEF, 0xFF000000) };
        let edge = if bx.uses_dark_color_scheme { 0xFF8A8A8A } else { 0xFF767676 };
        let name = bx.form.value.as_deref().filter(|name| !name.is_empty()).unwrap_or(NO_FILE);
        self.push_clip((left, y, width, bx.height), [0; 4]);
        self.push(left, top, button, height, DrawKind::RoundedRect { color: ground, radii: [3; 4] });
        self.push(left, top, button, height, DrawKind::RoundedBorder { color: edge, radii: [3; 4], widths: [1; 4] });
        self.control_text(left + FILE_BUTTON_PADDING, top + 3, button, FILE_BUTTON, ink, bx);
        let after = button + FILE_GAP;
        self.control_text(left + after, top + 3, width - after, name, self.default_control_fg(bx), bx);
        self.pop_clip();
    }

    fn control_text(&mut self, x: i32, y: i32, width: i32, text: &str, color: u32, bx: &LayoutBox) {
        let (line, _) = crate::layout::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
        self.push(x, y, width.max(0), line, DrawKind::Text {
            color,
            font_id: crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic),
            font_size: bx.font_size,
            scale_x_percent: 100,
            letter_spacing: 0,
            synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
            text: String::from(text),
            rtl: bx.text_rtl,
            logical_dx: bx.text_logical_dx,
            visual: None,
        });
    }

    /// Draw a checkbox as a small square box.
    fn emit_checkbox(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        let sz = bx.height.min(bx.width).min(16);
        let cx = x + (bx.width - sz) / 2;
        let cy = y + (bx.height - sz) / 2;
        let bg = if bx.form.checked {
            self.effective_accent_color(bx)
        } else {
            self.default_control_bg(bx)
        };
        let border = if bx.form.checked {
            self.effective_accent_color(bx)
        } else {
            self.default_control_border(bx)
        };
        self.push(cx, cy, sz, sz, DrawKind::RoundedRect { color: bg, radii: [2; 4] });
        self.push(cx, cy, sz, sz, DrawKind::RoundedBorder { color: border, radii: [2; 4], widths: [1; 4] });
        if bx.form.checked && sz >= 10 {
            let check = 0xFFFFFFFF;
            self.push(cx + 3, cy + sz / 2, 2, 1, DrawKind::Rect { color: check });
            self.push(
                cx + 4,
                cy + sz / 2 + 1,
                2,
                1,
                DrawKind::Rect { color: check },
            );
            self.push(
                cx + 5,
                cy + sz / 2 + 2,
                2,
                1,
                DrawKind::Rect { color: check },
            );
            self.push(
                cx + 6,
                cy + sz / 2 + 1,
                2,
                1,
                DrawKind::Rect { color: check },
            );
            self.push(cx + 7, cy + sz / 2, 2, 1, DrawKind::Rect { color: check });
            self.push(
                cx + 8,
                cy + sz / 2 - 1,
                1,
                1,
                DrawKind::Rect { color: check },
            );
        }
    }

    /// Draw a radio button as a rounded rectangle (circle approximation).
    fn emit_radio(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        let sz = bx.height.min(bx.width).min(16);
        let cx = x + (bx.width - sz) / 2;
        let cy = y + (bx.height - sz) / 2;
        let r = sz / 2;
        // Simple circle: rounded rect with radius = half size.
        self.push(
            cx,
            cy,
            sz,
            sz,
            DrawKind::RoundedRect {
                color: self.default_control_bg(bx),
                radii: [r, r, r, r],
            },
        );
        let border = if bx.form.checked { self.effective_accent_color(bx) } else { self.default_control_border(bx) };
        self.push(cx, cy, sz, sz, DrawKind::RoundedBorder { color: border, radii: [r; 4], widths: [1; 4] });
        if bx.form.checked && sz >= 8 {
            let inner = (sz / 2).max(4);
            let inset = (sz - inner) / 2;
            let ir = inner / 2;
            self.push(
                cx + inset,
                cy + inset,
                inner,
                inner,
                DrawKind::RoundedRect {
                    color: self.effective_accent_color(bx),
                    radii: [ir, ir, ir, ir],
                },
            );
        }
    }

    /// Draw the chosen option of a list, or the rows of a list box.
    fn emit_select(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        let fg = self.default_control_fg(bx);
        let (line, _) = crate::layout::font_metrics(bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
        let inset = if bx.appearance_none { 0 } else { 4 };
        let left = x + bx.border_left_width + bx.padding.left + inset;
        let right = x + bx.width - bx.border_right_width - bx.padding.right;
        let top = bx.border_top_width + bx.padding.top;
        let height = bx.height - top - bx.border_bottom_width - bx.padding.bottom;
        if bx.form.size > 1 {
            self.push_clip((x, y, bx.width, bx.height), [0; 4]);
            let step = (height / bx.form.size as i32).max(1);
            for (row, text) in bx.form.options.as_deref().unwrap_or("").split('|').take(bx.form.size as usize).enumerate() {
                self.control_text(left, y + top + row as i32 * step, right - left, text, fg, bx);
            }
            self.pop_clip();
            return;
        }
        let arrow = if bx.appearance_none { 0 } else { 16 };
        self.push_clip((left, y, (right - left - arrow).max(0), bx.height), [0; 4]);
        self.control_text(left, y + top + (height - line) / 2, right - left - arrow, bx.text.as_deref().unwrap_or(""), fg, bx);
        self.pop_clip();
        if arrow > 0 {
            let (arrow_x, arrow_y) = (right - 13, y + bx.height / 2 - 2);
            for row in 0..4 {
                self.push(arrow_x + row, arrow_y + row, 2, 1, DrawKind::Rect { color: fg });
                self.push(arrow_x + 7 - row, arrow_y + row, 2, 1, DrawKind::Rect { color: fg });
            }
        }
    }

    /// Draw an `<input type="range">` as a track with a thumb indicator.
    fn emit_range(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        // Decode percentage from form_value (encoded as 0..1000 or "X" for 100%).
        let pct = if let Some(ref v) = bx.form.value {
            if v == "X" {
                1.0f32
            } else {
                let bytes = v.as_bytes();
                let n = bytes
                    .iter()
                    .fold(0i32, |acc, &b| acc * 10 + (b - b'0') as i32);
                (n as f32) / 1000.0
            }
        } else {
            0.5
        };

        let w = bx.width;
        let h = bx.height;
        let track_h = 6;
        let track_y = y + (h - track_h) / 2;
        let r = track_h / 2;

        // Track background (light gray, rounded).
        let accent = self.effective_accent_color(bx);
        self.push(
            x,
            track_y,
            w,
            track_h,
            DrawKind::RoundedRect {
                color: if bx.uses_dark_color_scheme {
                    0xFF3A3A3A
                } else {
                    0xFFE0E0E0
                },
                radii: [r, r, r, r],
            },
        );

        // Filled portion (blue).
        let fill_w = ((w as f32) * pct) as i32;
        if fill_w > 0 {
            self.push(
                x,
                track_y,
                fill_w,
                track_h,
                DrawKind::RoundedRect {
                    color: accent,
                    radii: [r, r, r, r],
                },
            );
        }

        // Thumb circle.
        let thumb_sz = 16;
        let thumb_r = thumb_sz / 2;
        let thumb_x = x + fill_w - thumb_r;
        let thumb_y = y + (h - thumb_sz) / 2;
        self.push(
            thumb_x,
            thumb_y,
            thumb_sz,
            thumb_sz,
            DrawKind::RoundedRect {
                color: accent,
                radii: [thumb_r, thumb_r, thumb_r, thumb_r],
            },
        );
    }

    /// Draw a `<progress>` element as a track with a colored fill bar.
    fn emit_progress(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        // Decode percentage from form_value (encoded as 0..1000 or "X" for 100%).
        let pct = if let Some(ref v) = bx.form.value {
            if v == "X" {
                1.0f32
            } else {
                let bytes = v.as_bytes();
                let n = bytes
                    .iter()
                    .fold(0i32, |acc, &b| acc * 10 + (b - b'0') as i32);
                (n as f32) / 1000.0
            }
        } else {
            0.0
        };

        let w = bx.width;
        let h = bx.height;
        let r = 4;

        // Track background (light gray, rounded).
        let accent = self.effective_accent_color(bx);
        self.push(
            x,
            y,
            w,
            h,
            DrawKind::RoundedRect {
                color: if bx.uses_dark_color_scheme {
                    0xFF3A3A3A
                } else {
                    0xFFE0E0E0
                },
                radii: [r, r, r, r],
            },
        );

        // Fill bar (blue).
        let fill_w = ((w as f32) * pct) as i32;
        if fill_w > 0 {
            let fr = if pct >= 0.99 { r } else { 0 };
            self.push(
                x,
                y,
                fill_w,
                h,
                DrawKind::RoundedRect {
                    color: accent,
                    radii: [r, fr, fr, r],
                },
            );
        }
    }

    /// Draw a color swatch for `<input type="color">`.
    fn emit_color_swatch(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        let val = bx.form.value.as_deref().unwrap_or("#000000");
        let color = parse_color_value(val);
        let w = bx.width;
        let h = bx.height;
        let (left, top) = (bx.border_left_width + bx.padding.left, bx.border_top_width + bx.padding.top);
        let w = w - left - bx.border_right_width - bx.padding.right;
        let h = h - top - bx.border_bottom_width - bx.padding.bottom;
        self.push(x + left, y + top, w.max(0), h.max(0), DrawKind::Rect { color });
    }

    /// Draw a `<meter>` element — like progress but with green/yellow/red coloring.
    fn emit_meter(&mut self, x: i32, y: i32, bx: &LayoutBox) {
        let pct = if let Some(ref v) = bx.form.value {
            if v == "X" {
                1.0f32
            } else {
                let bytes = v.as_bytes();
                let n = bytes
                    .iter()
                    .fold(0i32, |acc, &b| acc * 10 + (b - b'0') as i32);
                (n as f32) / 1000.0
            }
        } else {
            0.0
        };

        let w = bx.width;
        let h = bx.height;
        let r = 4;

        // Track background.
        self.push(
            x,
            y,
            w,
            h,
            DrawKind::RoundedRect {
                color: if bx.uses_dark_color_scheme {
                    0xFF3A3A3A
                } else {
                    0xFFE0E0E0
                },
                radii: [r, r, r, r],
            },
        );

        // Fill bar — color depends on value (green=ok, yellow=suboptimal, red=danger).
        let fill_color = if pct < 0.25 {
            0xFFE74C3C // red
        } else if pct < 0.75 {
            0xFFF1C40F // yellow
        } else {
            0xFF2ECC71 // green
        };
        let fill_w = ((w as f32) * pct) as i32;
        if fill_w > 0 {
            let fr = if pct >= 0.99 { r } else { 0 };
            self.push(
                x,
                y,
                fill_w,
                h,
                DrawKind::RoundedRect {
                    color: fill_color,
                    radii: [r, fr, fr, r],
                },
            );
        }
    }

    fn push(&mut self, x: i32, y: i32, w: i32, h: i32, mut kind: DrawKind) {
        let mut rotation = self.transform_stack.last().copied();
        let mut rect = (x, y, w, h);
        if let Some(scaling) = rotation.as_ref().and_then(Scaling::of) {
            if scaling.apply(&mut kind) {
                (rect, rotation) = (scaling.rect(rect), None);
            }
        } else if let Some((turn, scaling)) = rotation.and_then(|turn| Some((turn, Scaling::split(&turn)?))) {
            if scaling.apply(&mut kind) {
                rect = scaling.rect(rect);
                rotation = Some(scaling.rest(turn, (x, y), (rect.0, rect.1)));
            }
        }
        let (x, y, w, h) = rect;
        let (draw_x, draw_y, draw_w, draw_h) = rotation.map_or(rect, |r| r.bounds(rect));
        if !self.transform_stack.is_empty() {
            crate::debug_surf!(
                "[renderer] push rotated src=({},{} {}x{}) dst=({},{} {}x{}) rotations={}",
                x,
                y,
                w,
                h,
                draw_x,
                draw_y,
                draw_w,
                draw_h,
                self.transform_stack.len()
            );
        }
        if let Some((y_start, y_end)) = self.cull_y_range {
            if draw_y.saturating_add(draw_h) <= y_start || draw_y >= y_end {
                return;
            }
        }
        if draw_h > self.max_h {
            self.max_h = draw_h;
        }
        let clip = self.clip_stack.last().map(|entry| entry.0);
        let opacity = self.opacity_stack.last().copied().unwrap_or(255);
        self.places.push(self.place);
        self.cmds.push(DrawCmd {
            x: draw_x,
            y: draw_y,
            w: draw_w,
            h: draw_h,
            src_x: x,
            src_y: y,
            src_w: w,
            src_h: h,
            kind,
            clip,
            masks: self.mask_stack.clone(),
            // Only commands that may cross an edge need a scratch buffer.
            // In particular, text inside rounded windows stays on the fast path.
            rounded_clips: self.rounded_clip_stack.iter().filter(|clip| {
                if clip.shape.is_some() || clip.exclude || clip.inverse.is_some() {
                    return true;
                }
                let (left, top, width, height) = clip.rect;
                let radius = clip.radii.iter().copied().max().unwrap_or(0);
                let x = draw_x.saturating_sub(left);
                let y = draw_y.saturating_sub(top);
                let right = width.saturating_sub(x.saturating_add(draw_w));
                let bottom = height.saturating_sub(y.saturating_add(draw_h));
                x < 0 || y < 0 || right < 0 || bottom < 0 ||
                    (x.min(right) < radius && y.min(bottom) < radius)
            }).cloned().collect(),
            opacity,
            colors: self.colors.clone(),
            rotation,
        });
    }
}
