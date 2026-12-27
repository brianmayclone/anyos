//! Words that may end anywhere: `overflow-wrap` and `word-break` (CSS Text 3,
//! section 5). Lines are broken between fragments, so such words are taken
//! apart into letters. Finished lines join them again.
use super::inline::{InlineBox, InlineFragment, TextMeasureCache, WRAP_TOLERANCE};
use super::{whole_pixels, FINE};
use crate::style::{ComputedStyle, OverflowWrapVal, WhiteSpace, WordBreak};
use alloc::{string::String, vec::Vec};

/// Whether the smallest width of a text is that of its widest letter.
pub(super) fn breaks_anywhere(style: &ComputedStyle) -> bool {
    matches!(style.word_break, WordBreak::BreakAll | WordBreak::BreakWord) || style.overflow_wrap == OverflowWrapVal::Anywhere
}

#[derive(Clone, Copy, PartialEq)]
enum Breaks {
    Never,
    /// Only if the word would stick out of a line of its own.
    IfNeeded,
    Always,
}

fn breaks(fragment: &InlineFragment, styles: &[ComputedStyle]) -> Breaks {
    let bx = &fragment.layout_box;
    let Some(style) = bx.text_node.and_then(|id| styles.get(id)).filter(|_| bx.text.is_some() && !bx.is_out_of_flow) else {
        return Breaks::Never;
    };
    if matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre) {
        Breaks::Never
    } else if style.word_break == WordBreak::BreakAll {
        Breaks::Always
    } else if style.word_break == WordBreak::BreakWord || style.overflow_wrap != OverflowWrapVal::Normal {
        Breaks::IfNeeded
    } else {
        Breaks::Never
    }
}

fn is_space(fragment: &InlineFragment) -> bool {
    fragment.layout_box.text.as_deref() == Some(" ")
}

fn advance(fragment: &InlineFragment) -> i64 {
    fragment.width as i64 * FINE as i64 + fragment.drift as i64
}

/// Take the words apart that do not fit in `width`, and adapt everything that
/// counts fragments. Returns where a line may end if nothing else helps, an
/// empty list if no word was changed.
pub(super) fn split(
    fragments: &mut Vec<InlineFragment>,
    can_break: &mut Vec<bool>,
    boxes: &mut [InlineBox],
    styles: &[ComputedStyle],
    width: i32,
    cache: &mut TextMeasureCache,
) -> Vec<bool> {
    let limit = width.max(0) as i64 * FINE as i64 + WRAP_TOLERANCE as i64;
    if fragments.iter().map(advance).sum::<i64>() <= limit
        || !fragments.iter().any(|fragment| breaks(fragment, styles) != Breaks::Never)
    {
        return Vec::new();
    }
    // The words to take apart, each a range of fragments.
    let mut apart = alloc::vec![false; fragments.len()];
    let mut start = 0;
    while start < fragments.len() {
        let mut end = start + 1;
        while end < fragments.len() && !can_break[end] && !fragments[end - 1].breaks_after {
            end += 1;
        }
        let too_long = fragments[start..end].iter().filter(|fragment| !is_space(fragment)).map(advance).sum::<i64>() > limit;
        for at in start..end {
            apart[at] = !is_space(&fragments[at]) && match breaks(&fragments[at], styles) {
                Breaks::Never => false,
                Breaks::IfNeeded => too_long,
                Breaks::Always => true,
            };
        }
        start = end;
    }
    if !apart.contains(&true) {
        return Vec::new();
    }

    let mut places = Vec::with_capacity(fragments.len() + 1);
    let mut made = Vec::with_capacity(fragments.len() * 2);
    let mut may_break = Vec::with_capacity(fragments.len() * 2);
    let mut at_need = Vec::with_capacity(fragments.len() * 2);
    for (at, fragment) in core::mem::take(fragments).into_iter().enumerate() {
        places.push(made.len());
        may_break.push(can_break[at]);
        at_need.push(at > 0 && apart[at] && apart[at - 1]);
        if !apart[at] {
            made.push(fragment);
            continue;
        }
        let always = breaks(&fragment, styles) == Breaks::Always;
        letters(fragment, cache, &mut made);
        may_break.resize(made.len(), always);
        at_need.resize(made.len(), true);
    }
    places.push(made.len());
    for inline_box in boxes {
        inline_box.start = places[inline_box.start];
        inline_box.end = places[inline_box.end];
    }
    (*fragments, *can_break) = (made, may_break);
    at_need
}

/// Signs that belong to the letter before them.
fn continues(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36f | 0x1ab0..=0x1aff | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0x200d | 0x1f3fb..=0x1f3ff)
}

fn letters(fragment: InlineFragment, cache: &mut TextMeasureCache, out: &mut Vec<InlineFragment>) {
    let text = fragment.layout_box.text.clone().unwrap_or_default();
    let mut starts: Vec<usize> = Vec::new();
    let mut before = None;
    for (at, c) in text.char_indices() {
        if before.is_none() || !continues(c) && before != Some('\u{200d}') {
            starts.push(at);
        }
        before = Some(c);
    }
    if starts.len() < 2 {
        out.push(fragment);
        return;
    }
    let bx = &fragment.layout_box;
    let mut fine = |text: &str| {
        let (width, _, drift) = cache.measure_fine(text, bx.font_size, bx.custom_font_id, bx.bold, bx.italic);
        width * FINE + drift
    };
    // Letters stand as far apart as in the whole word.
    let end = |at: usize| starts.get(at + 1).copied().unwrap_or(text.len());
    let mut widths: Vec<i32> = (0..starts.len()).map(|at| {
        let next = &text[end(at)..end(at + 1).max(end(at))];
        if next.is_empty() { fine(&text[starts[at]..]) } else { fine(&text[starts[at]..end(at + 1)]) - fine(next) }
    }).collect();
    // The rest is letter spacing.
    let rest = advance(&fragment) as i32 - widths.iter().sum::<i32>();
    let count = widths.len() as i32;
    for (at, width) in widths.iter_mut().enumerate() {
        let at = at as i32;
        *width += rest * (at + 1) / count - rest * at / count;
    }
    let (height, breaks_after) = (fragment.height, fragment.breaks_after);
    for (at, width) in widths.iter().enumerate() {
        let mut layout_box = fragment.layout_box.clone();
        layout_box.text = Some(String::from(&text[starts[at]..end(at)]));
        let whole = whole_pixels(*width);
        layout_box.width = whole;
        out.push(InlineFragment {
            width: whole,
            drift: width - whole * FINE,
            height,
            layout_box,
            breaks_after: breaks_after && at + 1 == widths.len(),
        });
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use alloc::{string::String, vec::Vec};

    fn lines(style: &str, html: &str) -> Vec<String> {
        fn walk(b: &crate::LayoutBox, out: &mut Vec<String>) {
            if matches!(b.box_type, crate::layout::BoxType::LineBox) {
                fn text(b: &crate::LayoutBox, out: &mut String) {
                    out.push_str(b.text.as_deref().unwrap_or(""));
                    b.children.iter().for_each(|child| text(child, out));
                }
                let mut line = String::new();
                text(b, &mut line);
                out.push(line);
                return;
            }
            b.children.iter().for_each(|child| walk(child, out));
        }
        // Each byte is 10 pixels wide.
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html_no_js(&alloc::format!(
            "<body style='margin:0;font:20px/30px serif'><div style='width:50px;{style}'>{html}</div></body>"));
        let mut out = Vec::new();
        walk(page.layout_root_ref().unwrap(), &mut out);
        out
    }

    #[test]
    fn long_words_break_where_the_style_allows_it() {
        for (style, html, expected) in [
            ("", "abcdefgh ij", &["abcdefgh", "ij"][..]),
            ("overflow-wrap:break-word", "abcdefgh ij", &["abcde", "fgh", "ij"]),
            ("overflow-wrap:break-word", "ab cdefghij", &["ab", "cdefg", "hij"]),
            ("overflow-wrap:break-word", "ab cdef", &["ab", "cdef"]),
            ("overflow-wrap:anywhere", "abc<b>def</b>ghijkl", &["abcde", "fghij", "kl"]),
            ("word-break:break-word", "abcdefg", &["abcde", "fg"]),
            ("word-break:break-all", "ab cdefghij", &["ab cd", "efghi", "j"]),
            ("overflow-wrap:break-word;white-space:nowrap", "abcdefgh", &["abcdefgh"]),
            ("overflow-wrap:break-word;white-space:pre-wrap", "abcdefgh\ni", &["abcde", "fgh", "i"]),
            ("overflow-wrap:break-word;width:min-content", "abcdefgh ij", &["abcdefgh", "ij"]),
            ("overflow-wrap:anywhere;width:min-content", "abc", &["a", "b", "c"]),
            ("overflow-wrap:break-word", "x<i style='border:1px solid'></i> <b>abcdefg</b>", &["x", "abcde", "fg"]),
        ] {
            assert_eq!(lines(style, html), expected, "{style}: {html}");
        }
    }
}
