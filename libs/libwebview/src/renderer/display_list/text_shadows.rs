/// Shadows of text (CSS Text Decoration 3, section 4).
impl DisplayList {
    /// The first shadow of the list lies on top.
    fn text_shadows(&mut self, bx: &LayoutBox, x: i32, y: i32) {
        let Some(text) = bx.text.as_ref().filter(|text| !text.trim().is_empty()) else { return };
        if bx.visibility_hidden || bx.font_size.is_zero() || bx.form_field.is_some() {
            return;
        }
        for shadow in bx.text_shadows.iter().rev() {
            let color = shadow.color.unwrap_or(bx.color);
            if color >> 24 == 0 {
                continue;
            }
            let cast = super::raster::text_shadow::TextShadow::new(color, shadow.blur, bx.font_size, DrawKind::Text {
                color: 0xFF00_0000,
                font_id: crate::layout::resolve_font_id(bx.custom_font_id, bx.bold, bx.italic),
                font_size: bx.font_size,
                scale_x_percent: crate::synthetic_font_width_scale_percent(bx.custom_font_id),
                letter_spacing: bx.letter_spacing,
                synthesis: crate::font_synthesis(bx.custom_font_id, bx.bold, bx.italic),
                text: text.clone(),
                rtl: bx.text_rtl,
                logical_dx: bx.text_logical_dx,
                visual: super::bidi::visual(text, bx.text_rtl),
            });
            let margin = cast.margin;
            self.push(
                x + shadow.offset_x - margin, y + shadow.offset_y - margin, bx.width + 2 * margin, bx.height + 2 * margin,
                DrawKind::TextShadow(alloc::boxed::Box::new(cast)),
            );
        }
    }
}
