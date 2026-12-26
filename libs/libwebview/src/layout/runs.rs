//! Words of a line that belong together become one box.
//!
//! Lines are broken word by word. Afterwards nothing needs the words apart:
//! painting, selections and positions of letters all work inside a box.
//! Fewer boxes make everything that follows cheaper.
use super::LayoutBox;
use crate::style::{BackgroundClipVal, ComputedStyle};

pub(super) fn join(line: &mut LayoutBox, styles: &[ComputedStyle]) {
    if !line.children.windows(2).any(|pair| belong_together(&pair[0], &pair[1], styles)) {
        return;
    }
    line.children.dedup_by(|next, run| {
        let joined = belong_together(run, next, styles);
        if joined {
            if let (Some(text), Some(more)) = (&mut run.text, &next.text) {
                text.push_str(more);
            }
            run.width = next.x + next.width - run.x;
        }
        joined
    });
}

/// Whether the text of `next` can be drawn in one go with that before it.
fn belong_together(run: &LayoutBox, next: &LayoutBox, styles: &[ComputedStyle]) -> bool {
    run.text_node.is_some() && run.text_node == next.text_node
        && run.text.is_some() && next.text.is_some()
        && run.form_field.is_none() && next.form_field.is_none()
        && !run.is_out_of_flow && !next.is_out_of_flow
        // Justified words stand apart.
        && run.x + run.width == next.x
        && (run.y, run.height, run.baseline_shift) == (next.y, next.height, next.baseline_shift)
        && (run.font_size, run.custom_font_id, run.bold, run.italic) == (next.font_size, next.custom_font_id, next.bold, next.italic)
        && (run.color, run.bg_color, run.letter_spacing) == (next.color, next.bg_color, next.letter_spacing)
        && !matches!(run.background.clip, BackgroundClipVal::Text)
        // The space between words is not part of their text.
        && run.text_node.and_then(|id| styles.get(id)).is_some_and(|style| style.word_spacing == 0)
}

#[cfg(test)]
mod tests {
    use super::LayoutBox;
    use alloc::{string::String, vec::Vec};

    fn texts(html: &str) -> Vec<(String, i32, i32)> {
        fn walk(b: &LayoutBox, x: i32, out: &mut Vec<(String, i32, i32)>) {
            out.extend(b.text.clone().map(|text| (text, x + b.x, b.width)));
            b.children.iter().for_each(|child| walk(child, x + b.x, out));
        }
        // Each letter of the font for tests is 10 pixels wide.
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html_no_js(&alloc::format!("<body style='margin:0;font:20px/30px serif'>{html}</body>"));
        let mut out = Vec::new();
        walk(page.layout_root_ref().unwrap(), 0, &mut out);
        out
    }

    fn check(html: &str, expected: &[(&str, i32, i32)]) {
        let found = texts(html);
        assert_eq!(found.iter().map(|(text, x, w)| (text.as_str(), *x, *w)).collect::<Vec<_>>(), expected, "{html}");
    }

    #[test]
    fn a_line_has_one_box_for_the_words_of_a_text() {
        check("<div style=width:110px>one  two\nthree four", &[("one two", 0, 70), ("three four", 0, 100)]);
        check("one <b>two three</b> four", &[("one ", 0, 40), ("two three", 40, 90), (" four", 130, 50)]);
        check("<div style='width:100px;white-space:pre-wrap'>one  two three", &[("one  two ", 0, 90), ("three", 0, 50)]);
        check("<div style='letter-spacing:2px'>ab cd", &[("ab cd", 0, 60)]);
    }

    #[test]
    fn words_with_additional_space_between_them_stay_apart() {
        assert!(texts("<div style='word-spacing:5px'>one two").len() > 1);
        // Only the last line of a justified text has no additional space.
        let justified = texts("<div style='width:115px;text-align:justify'>one two six ten");
        assert_eq!(justified.last().unwrap().0, "ten");
        assert!(justified.len() > 3, "{justified:?}");
    }
}
