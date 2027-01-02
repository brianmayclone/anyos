use crate::control::{Control, ControlBase, ControlKind, TextControlBase};

pub struct Label {
    pub(crate) text_base: TextControlBase,
}

impl Label {
    pub fn new(text_base: TextControlBase) -> Self {
        Self { text_base }
    }
}

impl Control for Label {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&crate::control::TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut crate::control::TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Label
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);
        let custom_bg = b.color != 0;

        // An explicit background fills the label's whole rectangle.
        // Keep the rounded badge appearance of set_color().
        if b.style.bg != 0 {
            crate::draw::fill_rect(surface, x, y, w, h, b.style.bg);
        } else if custom_bg {
            let corner = w.min(h) / 2;
            crate::draw::fill_rounded_rect(surface, x, y, w, h, corner, b.color);
        }

        // Text color: set_text_color() > theme default
        let text_color = if self.text_base.text_style.text_color != 0 {
            self.text_base.text_style.text_color
        } else if custom_bg {
            0xFFFFFFFF
        } else {
            crate::theme::colors().text
        };
        let fs = crate::draw::scale_font(self.text_base.text_style.font_size);
        let fid = self.text_base.text_style.font_id;
        let (align, middle) = libdesktop::label_alignment::decode(b.state);
        let pad_left = crate::theme::scale_i32(b.padding.left);
        let pad_right = crate::theme::scale_i32(b.padding.right);
        let pad_top = crate::theme::scale_i32(b.padding.top);

        // Handle multiline text (split on '\n')
        let mut text = &self.text_base.text;
        let mark = if text.is_empty() { 0 } else { b.style.mark };
        let lead = crate::controls::mark::advance(mark, fs) as i32;
        let text_x = x + pad_left + lead;
        let text_w = w as i32 - pad_left - pad_right - lead;
        let content = surface.with_clip(text_x - lead, y, (text_w + lead).max(0) as u32, h);
        // Use the same vertical alignment for captions and right-aligned form labels.
        let mut line_count = text.iter().filter(|&&c| c == b'\n').count() + 1;
        let mut line_h = fs as i32 + crate::theme::scale_i32(2);
        // A line that does not fit continues below if the label is high enough.
        // Otherwise it ends with an ellipsis, not within a letter. Two pixels are left for the rounding of measured sizes, and
        // very small labels hold symbols.
        let shortened;
        if line_count == 1 && text_w >= fs as i32 * 2 {
            let measure = |s: &str| crate::draw::measure_text_ex(s.as_bytes(), fid, fs).0;
            if let Ok(line) = core::str::from_utf8(text) {
                if measure(line) > text_w as u32 + 2 {
                    let step = fs as i32 * 4 / 3;
                    let lines = ((h as i32 - pad_top) / step.max(1)).max(0) as usize;
                    let filled = if b.style.mnemonic == 0 {
                        crate::dialogs::layout::fill(line, text_w as u32, lines, measure)
                    } else {
                        None
                    };
                    if let Some(filled) = filled {
                        line_count = filled.split('\n').count();
                        line_h = step;
                        shortened = filled.into_bytes();
                    } else {
                        shortened = crate::dialogs::layout::shorten(line, text_w as u32, measure).into_bytes();
                    }
                    text = &shortened;
                }
            }
        }
        // For centered single-line: measure once and reuse for both vcenter and hcenter
        let single_line_measure = if line_count == 1 && (align == 1 || align == 2) {
            Some(crate::draw::measure_text_ex(text, fid, fs))
        } else {
            None
        };
        let mut line_y = if middle && pad_top == 0 {
            let extra = (line_count as i32 - 1) * line_h;
            crate::draw::caption_y(y, h, fid, fs) - extra / 2
        } else {
            y + pad_top
        };
        let mut start = 0;
        let mut line_idx = 0;
        loop {
            let end = text[start..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|p| start + p)
                .unwrap_or(text.len());
            let line = &text[start..end];

            let tx = if align == 1 {
                // Center — reuse cached measurement for single-line labels
                let tw = if line_count == 1 && line_idx == 0 {
                    single_line_measure.unwrap().0
                } else {
                    crate::draw::measure_text_ex(line, fid, fs).0
                };
                text_x + (text_w - tw as i32) / 2
            } else if align == 2 {
                // Right — reuse cached measurement for single-line labels
                let tw = if line_count == 1 && line_idx == 0 {
                    single_line_measure.unwrap().0
                } else {
                    crate::draw::measure_text_ex(line, fid, fs).0
                };
                text_x + text_w - tw as i32
            } else {
                text_x
            };

            if line_idx == 0 && lead != 0 {
                crate::controls::mark::draw_beside(&content, mark, tx - lead, line_y, fid, fs, crate::controls::mark::color(mark));
            }
            crate::draw::draw_text_ex(&content, tx, line_y, text_color, line, fid, fs);
            if b.style.mnemonic != 0 {
                super::chrome::draw_mnemonic(
                    &content, &self.text_base, line, start,
                    tx, line_y, text_color, fs,
                );
            }
            line_y += line_h;
            line_idx += 1;

            if end >= text.len() {
                break;
            }
            start = end + 1;
        }
    }
}
