//! What the pixels of a tile depend on, as a number.
//!
//! A layout usually changes a small part of the page. Tiles whose commands and
//! images are the same as before keep their pixels.

use core::fmt::Write;

use super::cache::ImageCache;
use super::display_list::TextSelection;
use super::types::{DisplayList, DrawCmd, DrawKind};
use crate::style::BackgroundImageVal;

struct Signature(u64);

impl Signature {
    #[inline]
    fn word(&mut self, word: u64) {
        let mixed = (self.0 ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 32);
    }

    fn ints(&mut self, values: &[i32]) {
        for pair in values.chunks(2) {
            self.word(pair[0] as u32 as u64 | (pair.get(1).map_or(0, |&v| v as u32 as u64) << 32));
        }
    }

    fn text(&mut self, text: &str) {
        self.word(text.len() as u64);
        for part in text.as_bytes().chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.word(u64::from_le_bytes(word));
        }
    }

    /// Rare parts are written out, so that no field can be forgotten.
    fn debug(&mut self, value: &dyn core::fmt::Debug) {
        let _ = write!(self, "{value:?};");
    }

    /// Looking an image up also keeps it in the cache, as painting it does.
    fn image(&mut self, images: &ImageCache, src: &str) {
        self.text(src);
        match images.get_ref(src) {
            Some(entry) => self.word(entry.revision << 1 | entry.has_pixels() as u64),
            None => self.word(u64::MAX),
        }
    }

    fn command(&mut self, images: &ImageCache, command: &DrawCmd) {
        // Without `..`, a new field does not compile until it is added here.
        let DrawCmd {
            x, y, w, h, src_x, src_y, src_w, src_h,
            kind, clip, masks, rounded_clips, opacity, colors, rotation,
        } = command;
        self.ints(&[*x, *y, *w, *h, *src_x, *src_y, *src_w, *src_h]);
        self.ints(&[*opacity as i32, colors.as_ref().map_or(0, |steps| steps.len()) as i32]);
        for row in colors.iter().flat_map(|steps| steps.iter()).flat_map(|step| &step.0) {
            self.ints(row);
        }
        match clip {
            Some((x, y, w, h)) => self.ints(&[1, *x, *y, *w, *h]),
            None => self.word(0),
        }
        if !masks.is_empty() {
            self.debug(masks);
            for mask in masks {
                self.mask_image(images, &mask.image);
            }
        }
        if !rounded_clips.is_empty() {
            self.debug(rounded_clips);
        }
        if let Some(rotation) = rotation {
            self.debug(rotation);
        }
        self.kind(images, kind);
    }

    fn kind(&mut self, images: &ImageCache, kind: &DrawKind) {
        match kind {
            DrawKind::Rect { color } => self.ints(&[1, *color as i32]),
            DrawKind::RoundedRect { color, radii: [a, b, c, d] } => self.ints(&[2, *color as i32, *a, *b, *c, *d]),
            DrawKind::RoundedBorder { color, radii, widths } => {
                self.ints(&[3, *color as i32]);
                self.ints(radii);
                self.ints(widths);
            }
            DrawKind::Text { color, font_id, font_size, scale_x_percent, letter_spacing, synthesis, text, visual, .. } => {
                self.ints(&[
                    4, *color as i32, *font_id as i32, font_size.in_hundredths(), *scale_x_percent, *letter_spacing,
                    synthesis.bold as i32 | (synthesis.italic as i32) << 1,
                ]);
                self.text(super::bidi::shown(text, visual.as_deref()));
                if let Some(run) = visual {
                    for &(offset, shade) in &run.gradient {
                        self.ints(&[offset, shade as i32]);
                    }
                }
            }
            DrawKind::Image {
                src, radii, intrinsic_scale, object_fit,
                object_position_x, object_position_x_is_percent, object_position_y, object_position_y_is_percent,
            } => {
                self.ints(&[
                    5, *object_fit as i32, *object_position_x, *object_position_x_is_percent as i32,
                    *object_position_y, *object_position_y_is_percent as i32,
                ]);
                self.ints(radii);
                self.ints(intrinsic_scale);
                self.image(images, src);
            }
            DrawKind::Layer(layer) => {
                self.word(6);
                self.debug(layer);
                self.mask_image(images, &layer.image);
            }
            DrawKind::BackdropBlur { radius, radii: [a, b, c, d] } => self.ints(&[7, *radius, *a, *b, *c, *d]),
            DrawKind::BorderSides(sides) => {
                self.word(8);
                self.debug(sides);
            }
            DrawKind::BorderImage(frame) => {
                self.word(13);
                self.debug(frame);
                self.mask_image(images, &frame.image.source);
            }
            DrawKind::TextShadow(shadow) => {
                self.ints(&[14, shadow.color as i32, shadow.blur, shadow.margin]);
                self.kind(images, &shadow.text);
            }
            DrawKind::Shadow(shadow) => {
                self.word(12);
                self.debug(shadow);
            }
            DrawKind::Triangle { color, p0, p1, p2 } => {
                self.ints(&[9, *color as i32, p0.0, p0.1, p1.0, p1.1, p2.0, p2.1]);
            }
            DrawKind::DashedLine { color, dash_len, gap_len, vertical } => {
                self.ints(&[10, *color as i32, *dash_len, *gap_len, *vertical as i32]);
            }
            DrawKind::Gradient(gradient) => {
                self.word(11);
                self.debug(gradient);
            }
        }
    }

    fn mask_image(&mut self, images: &ImageCache, image: &BackgroundImageVal) {
        if let BackgroundImageVal::Url(src) = image {
            self.image(images, src);
        }
    }
}

impl Write for Signature {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        self.text(text);
        Ok(())
    }
}

impl DisplayList {
    pub(super) fn tile_signature(
        &self, images: &ImageCache, width: u32, top: i32, bottom: i32, clear: u32, selection: Option<TextSelection>,
    ) -> u64 {
        let mut signature = Signature(0x51_7C_C1_B7_27_22_0A_95);
        signature.ints(&[width as i32, top, bottom, clear as i32]);
        signature.debug(&crate::style::viewport());
        if let Some(TextSelection { ax, ay, fx, fy }) = selection {
            signature.ints(&[ax, ay, fx, fy]);
        }
        for command in self.tile_commands(top, bottom) {
            signature.command(images, command);
        }
        signature.0
    }
}
