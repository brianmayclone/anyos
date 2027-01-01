//! Reorder adjacent text fragments on a finished line. Keep the boxes in
//! document order so inline backgrounds, links and selection retain their
//! owners. The renderer handles character order within each fragment.
use super::{BoxType, LayoutBox};
use alloc::{string::String, vec::Vec};
use unicode_bidi::{bidi_class, BidiClass, Level, ParagraphBidiInfo};

fn text_fragment(b: &LayoutBox) -> bool {
    b.text_node.is_some()
        && !b.is_out_of_flow
        && b.form_field.is_none()
        && b.width > 0
        && b.text.as_ref().is_some_and(|s| !s.is_empty())
}

pub(super) fn position(lines: &mut [LayoutBox], rtl: bool) {
    for line in lines {
        if line.box_type != BoxType::LineBox || line.children.len() < 2 {
            continue;
        }
        let items = &mut line.children;
        let mut i = 0;
        while i < items.len() {
            if !text_fragment(&items[i]) {
                i += 1;
                continue;
            }
            let start = i;
            i += 1;
            // Do not move text through atomic inlines, gaps, or direction
            // boundaries that require a separate embedding or isolate.
            while i < items.len()
                && text_fragment(&items[i])
                && items[i].text_rtl == items[start].text_rtl
                && items[i - 1].x.checked_add(items[i - 1].width) == Some(items[i].x)
            {
                i += 1;
            }
            let group = &mut items[start..i];
            if group.iter().any(|b| b.text_node != group[0].text_node) {
                position_group(group, rtl);
            }
        }
    }
}

fn position_group(group: &mut [LayoutBox], rtl: bool) {
    if !rtl
        && !group.iter().any(|b| {
            let s = b.text.as_deref().unwrap();
            !s.is_ascii()
                && s.chars().any(|ch| {
                    matches!(
                        bidi_class(ch),
                        BidiClass::R
                            | BidiClass::AL
                            | BidiClass::AN
                            | BidiClass::RLI
                            | BidiClass::RLE
                            | BidiClass::RLO
                    )
                })
        })
    {
        return;
    }
    let mut text = String::new();
    let mut ends = Vec::with_capacity(group.len());
    for b in group.iter() {
        text.push_str(b.text.as_deref().unwrap());
        ends.push(text.len());
    }
    let level = if rtl { Level::rtl() } else { Level::ltr() };
    let bidi = ParagraphBidiInfo::new(&text, Some(level));
    let (levels, runs) = bidi.visual_runs(0..text.len());

    // UAX #9 L1/L2. Resolve levels on the actual text, including numbers
    // and neutrals. A span boundary need not be a level boundary.
    let mut order = Vec::with_capacity(group.len());
    for run in runs {
        let first = ends.partition_point(|&end| end <= run.start);
        let last = ends.partition_point(|&end| end < run.end);
        if levels[run.start].is_rtl() {
            order.extend((first..=last).rev());
        } else {
            order.extend(first..=last);
        }
    }
    order.dedup();
    // Disjoint visual ranges of one fragment would require splitting its
    // measured glyphs. Leave that group intact instead of painting it twice.
    if order.len() != group.len() {
        return;
    }
    let mut x = group[0].x;
    for index in order {
        let b = &mut group[index];
        b.text_logical_dx = b.x - x;
        b.x = x;
        x += b.width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WebView;

    fn runs(page: &WebView) -> Vec<(&str, i32, i32, i32)> {
        fn walk<'a>(b: &'a LayoutBox, x: i32, y: i32, out: &mut Vec<(&'a str, i32, i32, i32)>) {
            let (x, y) = (x + b.x, y + b.y);
            if let Some(text) = b.text.as_deref().filter(|_| b.text_node.is_some()) {
                out.push((text, x, y + b.height / 2, b.width));
            }
            for child in &b.children {
                walk(child, x, y, out);
            }
        }
        let mut out = Vec::new();
        walk(page.layout_root_ref().unwrap(), 0, 0, &mut out);
        out
    }

    #[test]
    fn styled_rtl_fragments_keep_links_and_logical_copy_order() {
        for middle in ["גד", "123", "abc"] {
            let mut page = WebView::new(400, 200);
            page.set_html_no_js(&alloc::format!(
                "<body style='margin:8px'><div dir=rtl><a href='/first'>אב</a><b>{middle}</b><a href='/last'>הו</a></div></body>"
            ));
            let boxes = runs(&page);
            assert_eq!(
                boxes.iter().map(|b| b.0).collect::<Vec<_>>(),
                ["אב", middle, "הו"]
            );
            let [first, mid, last] = boxes[..] else {
                panic!("expected three runs")
            };
            assert_eq!(last.1 + last.3, mid.1);
            assert_eq!(mid.1 + mid.3, first.1);
            assert_eq!(first.1 + first.3, 392);
            assert_eq!(
                page.hit_test_link_viewport(first.1 + 1, first.2, 0),
                Some("/first")
            );
            assert_eq!(
                page.hit_test_link_viewport(last.1 + 1, last.2, 0),
                Some("/last")
            );
            page.select_all();
            assert_eq!(
                page.selected_text().unwrap(),
                alloc::format!("אב{middle}הו")
            );
        }
    }

    #[test]
    fn only_the_embedded_rtl_section_reverses() {
        let mut page = WebView::new(400, 200);
        page.set_html_no_js("<body><div>ABC<span>אב</span><b>גד</b>XYZ</div></body>");
        let mut boxes = runs(&page);
        boxes.sort_by_key(|b| b.1);
        assert_eq!(
            boxes.iter().map(|b| b.0).collect::<Vec<_>>(),
            ["ABC", "גד", "אב", "XYZ"]
        );
        page.select_all();
        assert_eq!(page.selected_text().as_deref(), Some("ABCאבגדXYZ"));
    }

    #[test]
    fn adjacent_number_fragments_stay_in_numeric_order() {
        let mut page = WebView::new_headless(400, 200);
        page.set_html_no_js(
            "<body><div style='direction:rtl'>אב<span>12</span><b>34</b>גד</div></body>",
        );
        let mut boxes = runs(&page);
        boxes.sort_by_key(|b| b.1);
        assert_eq!(
            boxes.iter().map(|b| b.0).collect::<Vec<_>>(),
            ["גד", "12", "34", "אב"]
        );
    }
}
