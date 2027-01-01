//! Scale an already laid out command for a high-density tile. The same
//! logical display list remains available for hit tests and text selection.
use super::*;
use crate::style::PlacedShape;

type Rect = (i32, i32, i32, i32);

#[derive(Clone, Copy)]
pub(super) struct Scale {
    percent: i64,
    factor: f32,
    scaling: Scaling,
}

impl Scale {
    pub(super) fn new(percent: u32) -> Option<Self> {
        if percent == 0 || percent == 100 {
            return None;
        }
        let factor = percent as f32 / 100.0;
        let scaling = Scaling::of(&DrawTransform {
            x: [factor, 0.0],
            y: [0.0, factor],
            tx: 0.0,
            ty: 0.0,
        })?;
        Some(Self {
            percent: percent.into(),
            factor,
            scaling,
        })
    }

    // Round edges independently so abutting boxes share a pixel boundary,
    // including across tiles far below the beginning of a long document.
    pub(super) fn pixel(self, logical: i32) -> i32 {
        ((i64::from(logical) * self.percent + 50).div_euclid(100))
            .clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }

    fn rect(self, (x, y, w, h): Rect) -> Rect {
        let span = |from: i32, size: i32| {
            let start = self.pixel(from);
            let end = self.pixel(from.saturating_add(size));
            (start, end.saturating_sub(start))
        };
        let ((x, w), (y, h)) = (span(x, w), span(y, h));
        (x, y, w, h)
    }

    fn clip(self, clip: &mut RoundedClip) {
        if clip.shape.is_some() {
            // Path coordinates belong to the original outline. Convert
            // physical sample points back into its local coordinate space.
            let inverse = clip.inverse.get_or_insert(DrawTransform {
                x: [1.0, 0.0],
                y: [0.0, 1.0],
                tx: 0.0,
                ty: 0.0,
            });
            inverse.x = inverse.x.map(|x| x / self.factor);
            inverse.y = inverse.y.map(|y| y / self.factor);
        } else {
            clip.rect = self.rect(clip.rect);
            clip.radii = clip.radii.map(|r| self.pixel(r));
            if let Some(inverse) = &mut clip.inverse {
                inverse.tx *= self.factor;
                inverse.ty *= self.factor;
            }
        }
    }

    // Unlike a CSS transform, the output scale is uniform. Scale the
    // effect geometry too: a scratch image the size of a page background
    // would defeat tiling and lose detail before reaching the display.
    fn kind(self, kind: &mut DrawKind) {
        let px = |value| self.pixel(value);
        match kind {
            DrawKind::Gradient(gradient) => match &mut gradient.shape {
                PlacedShape::Linear { .. } => {}
                PlacedShape::Conic { center, .. } => *center = center.map(px),
                PlacedShape::Radial { center, radii } => {
                    *center = center.map(px);
                    *radii = radii.map(px);
                }
            },
            DrawKind::Shadow(shadow) => {
                shadow.shape = self.rect(shadow.shape);
                shadow.around = self.rect(shadow.around);
                shadow.radii = shadow.radii.map(px);
                shadow.around_radii = shadow.around_radii.map(px);
                shadow.blur = px(shadow.blur);
            }
            DrawKind::TextShadow(shadow) => {
                self.kind(&mut shadow.text);
                shadow.margin = px(shadow.margin);
                shadow.blur = px(shadow.blur);
            }
            DrawKind::BorderImage(frame) => frame.widths = frame.widths.map(px),
            _ => {
                let applied = self.scaling.apply(kind);
                debug_assert!(applied);
                if let DrawKind::Text {
                    visual: Some(visual),
                    ..
                } = kind
                {
                    for (offset, _) in &mut visual.gradient {
                        *offset = px(*offset);
                    }
                }
            }
        }
    }

    pub(super) fn command(self, logical: &DrawCmd) -> DrawCmd {
        let mut cmd = logical.clone();
        (cmd.x, cmd.y, cmd.w, cmd.h) = self.rect((cmd.x, cmd.y, cmd.w, cmd.h));
        (cmd.src_x, cmd.src_y, cmd.src_w, cmd.src_h) =
            self.rect((cmd.src_x, cmd.src_y, cmd.src_w, cmd.src_h));
        cmd.clip = cmd.clip.map(|rect| self.rect(rect));
        for clip in &mut cmd.rounded_clips {
            self.clip(clip);
        }
        for layer in &mut cmd.masks {
            self.scaling.layer(layer);
        }
        // Both the input and the output of the CSS transform have scaled,
        // so its linear part is unchanged.
        if let Some(transform) = &mut cmd.rotation {
            transform.tx *= self.factor;
            transform.ty *= self.factor;
        }
        self.kind(&mut cmd.kind);
        cmd
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::style::{FontSize, ObjectFit};

    #[test]
    fn clipped_box_spans_two_tiles_with_no_gap_at_150_percent() {
        let mut list = DisplayList::new();
        list.push_clip((1, 255, 4, 2), [0; 4]);
        list.push(0, 250, 8, 12, DrawKind::Rect { color: u32::MAX });
        list.pop_clip();
        list.rebuild_tile_index();
        let mut pixels = vec![0; 12 * 768];
        for row in [0, 1] {
            let from = row * 256;
            let buf = pixels[row as usize * 384 * 12..].as_mut_ptr();
            list.rasterize_scaled_tile(&ImageCache::new(), buf, 12, 384, from, from + 256, 150);
        }
        for (i, &color) in pixels.iter().enumerate() {
            let (x, y) = (i % 12, i / 12);
            let visible = (2..8).contains(&x) && (383..386).contains(&y);
            assert_eq!(color != 0, visible, "pixel {x},{y}");
        }
    }

    #[test]
    fn two_x_source_retains_every_sample() {
        let source: Vec<_> = (0..32).map(|i| 0xff001020 + i).collect();
        let mut images = ImageCache::new();
        images.add("pattern".into(), source.clone(), 8, 4);
        let mut list = DisplayList::new();
        list.push(
            0,
            0,
            4,
            2,
            DrawKind::Image {
                src: "pattern".into(),
                radii: [0; 4],
                intrinsic_scale: [500; 2],
                object_fit: ObjectFit::Fill,
                object_position_x: 0,
                object_position_y: 0,
                object_position_x_is_percent: false,
                object_position_y_is_percent: false,
            },
        );
        let mut pixels = vec![0; 32];
        list.rasterize_scaled_tile(&images, pixels.as_mut_ptr(), 8, 4, 0, 2, 200);
        assert_eq!(pixels, source);
        assert_eq!(list.cmds[0].src_w, 4);
    }

    #[test]
    fn selection_uses_css_offsets_and_highlights_device_pixels() {
        let mut text = LayoutBox::new(None, crate::layout::BoxType::Block);
        text.width = 24;
        text.height = 8;
        text.font_size = FontSize::pixels(8);
        text.custom_font_id = crate::SYNTHETIC_AHEM_FONT_ID;
        text.text = Some("A B".into());
        text.color = u32::MAX;
        let mut list = DisplayList::new();
        list.rebuild(&text, None);
        let sel = TextSelection {
            ax: 8,
            ay: 4,
            fx: 16,
            fy: 4,
        };
        list.selection = Some(sel);
        let mut pixels = vec![0; 36 * 12];
        list.rasterize_scaled_tile(&ImageCache::new(), pixels.as_mut_ptr(), 36, 12, 0, 8, 150);
        for row in pixels.chunks_exact(36) {
            assert!(row[..12]
                .iter()
                .chain(&row[24..])
                .all(|&color| color == u32::MAX));
            assert!(row[12..24]
                .iter()
                .all(|&color| color != 0 && color != u32::MAX));
        }
        assert_eq!(list.selected_text(&sel), " ");
    }
}
