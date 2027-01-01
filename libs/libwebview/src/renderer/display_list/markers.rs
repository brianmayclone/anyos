/// The markers of list items.
impl DisplayList {
    fn list_marker(&mut self, bx: &LayoutBox, abs_x: i32, abs_y: i32) {
        use crate::layout::markers::Mark;
        let Some(mark) = &bx.list_marker else { return };
        // An inside marker is a box of the first line.
        let in_line = bx.text.is_some();
        if bx.list_marker_inside && !in_line {
            return;
        }
        let (color, font_size) = bx.effects.part.map_or((bx.color, bx.font_size), |part| (part.color, part.font_size));
        let (height, ascent) = crate::layout::font_metrics(font_size, bx.custom_font_id, bx.bold, bx.italic);
        // The marker shares the baseline of the first line.
        let top = if in_line { 0 } else {
            crate::layout::inline::first_baseline(bx).map_or(0, |baseline| baseline - ascent)
        };
        if let Mark::Text(text) = mark {
            let font_id = crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic);
            let width = self.measure_text_fragment_width(text, font_id, font_size, 100);
            self.push(abs_x - width, abs_y + top, width, height, DrawKind::Text {
                color,
                font_id,
                font_size,
                scale_x_percent: 100,
                letter_spacing: 0,
                synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                text: text.clone(),
                rtl: bx.text_rtl,
                logical_dx: bx.text_logical_dx,
                visual: None,
            });
            return;
        }
        let Some(symbol) = mark.symbol(font_size, ascent) else { return };
        let (x, y) = (abs_x + if in_line { 0 } else { symbol.outside }, abs_y + top + symbol.top);
        let size = symbol.size;
        let round = [(size + 1) / 2; 4];
        match mark {
            Mark::Disc => self.push(x, y, size, size, DrawKind::RoundedRect { color, radii: round }),
            Mark::Circle => self.push(x, y, size, size, DrawKind::RoundedBorder { color, radii: round, widths: [1; 4] }),
            Mark::Triangle { open } => {
                let corners: [[f32; 2]; 3] =
                    if *open { [[0.0, 0.07], [0.5, 0.93], [1.0, 0.07]] } else { [[0.0, 0.0], [0.86, 0.5], [0.0, 1.0]] };
                let points = corners.map(|corner| corner.map(|part| part * size as f32)).to_vec();
                let outline = crate::style::clip_shape::Outline::Polygon { even_odd: false, points };
                self.push_shape((x, y, size, size), [0; 4], Some(alloc::sync::Arc::new((outline, [x, y]))));
                self.push(x, y, size, size, DrawKind::Rect { color });
                self.pop_clip();
            }
            _ => self.push(x, y, size, size, DrawKind::Rect { color }),
        }
    }
}
