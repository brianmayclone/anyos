//! Reorder one unbroken display-list text run. DOM, layout and search keep
//! logical text. Runs separated by markup are not a single bidi paragraph.
use alloc::{boxed::Box, string::String, vec::Vec};
use unicode_bidi::{bidi_class, BidiClass, Level, ParagraphBidiInfo};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone)]
pub(super) struct Visual {
    pub text: String,
    // Source byte index for each displayed character. Mirrored punctuation
    // need not have the same encoded length as its logical counterpart.
    source: Vec<usize>,
    // Keep visual byte boundaries for selection. Only the font engine
    // receives Arabic words in logical order for contextual shaping.
    pub paint: Option<String>,
    // Optional (x offset, color) per character for background-clip: text.
    // Keeping one command lets selection use the mapping above.
    pub gradient: Vec<(i32, u32)>,
}

impl Visual {
    /// A visual boundary need not be a UTF-8 boundary in the shaped word.
    pub fn measure_prefix(&self, end: usize) -> alloc::borrow::Cow<'_, str> {
        use alloc::borrow::Cow;
        let prefix = &self.text[..end];
        if let Some(paint) = &self.paint {
            if end == self.text.len() { return Cow::Borrowed(paint); }
            if let Some(part) = paint_order(prefix, &self.source) {
                return Cow::Owned(part);
            }
        }
        Cow::Borrowed(prefix)
    }

    pub fn copy(&self, logical: &str, start: usize, end: usize) -> String {
        if start == 0 && end == self.text.len() {
            return String::from(logical);
        }
        let mut offsets: Vec<_> = self
            .text
            .char_indices()
            .zip(&self.source)
            .filter_map(|((i, _), &at)| (start..end).contains(&i).then_some(at))
            .collect();
        offsets.sort_unstable();
        offsets
            .into_iter()
            .filter_map(|at| logical[at..].chars().next())
            .collect()
    }
}

pub(super) fn shown<'a>(logical: &'a str, visual: Option<&'a Visual>) -> &'a str {
    visual.map_or(logical, |v| v.text.as_str())
}

fn paint_order(text: &str, source: &[usize]) -> Option<String> {
    let mut result = None;
    let mut chars = text.char_indices().zip(source).peekable();
    while let Some(((start, ch), &offset)) = chars.next() {
        if !libfont_client::shapes_arabic(ch) { continue; }
        let mut word = alloc::vec![(offset, ch)];
        while let Some(((_, c), &at)) = chars.next_if(|((_, c), _)| libfont_client::shapes_arabic(*c)) {
            word.push((at, c));
        }
        if !word.is_sorted() {
            word.sort_unstable_by_key(|&(at, _)| at);
            let end = chars.peek().map_or(text.len(), |((i, _), _)| *i);
            let out = result.get_or_insert_with(|| String::from(text));
            out.replace_range(start..end, &word.iter().map(|&(_, c)| c).collect::<String>());
        }
    }
    result
}

pub(super) fn visual(text: &str, rtl: bool) -> Option<Box<Visual>> {
    // Skip bidi allocation for ordinary left-to-right runs.
    if text.is_empty()
        || (!rtl
            && (text.is_ascii()
                || !text.chars().any(|c| {
                    matches!(
                        bidi_class(c),
                        BidiClass::R
                            | BidiClass::AL
                            | BidiClass::AN
                            | BidiClass::RLI
                            | BidiClass::RLE
                            | BidiClass::RLO
                    )
                })))
    {
        return None;
    }
    let base = if rtl { Level::rtl() } else { Level::ltr() };
    let bidi = ParagraphBidiInfo::new(text, Some(base));
    let (levels, runs) = bidi.visual_runs(0..text.len());
    let mut result = String::with_capacity(text.len());
    let mut source = Vec::new();
    for run in runs {
        let part = &text[run.clone()];
        if levels[run.start].is_rtl() {
            // UAX #9 L3/L4. Keep a base together with its marks, and mirror
            // punctuation only at odd resolved levels.
            for (offset, cluster) in part.grapheme_indices(true).rev() {
                for (i, ch) in cluster.char_indices() {
                    result.push(unicode_bidi_mirroring::get_mirrored(ch).unwrap_or(ch));
                    source.push(run.start + offset + i);
                }
            }
        } else {
            result.push_str(part);
            source.extend(part.char_indices().map(|(i, _)| run.start + i));
        }
    }
    // Even identical strings can have reversed source positions.
    if result == text && source.is_sorted() {
        return None;
    }
    Some(Box::new(Visual {
        paint: paint_order(&result, &source),
        text: result,
        source,
        gradient: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_words_are_shaped_without_reordering_their_neighbours() {
        let logical = "سَلَام 123 אב";
        let v = visual(logical, true).unwrap();
        assert_eq!(v.paint.as_deref(), Some("בא 123 سَلَام"));
        assert_eq!(v.copy(logical, 0, v.text.len()), logical);
        let v = visual("123 لا", true).unwrap();
        assert_eq!(v.text, "ال 123");
        assert_eq!(v.measure_prefix("ال ".len()), "لا ");
        assert_eq!(v.measure_prefix(v.text.len()), "لا 123");
        assert!(visual("אב 123", true).unwrap().paint.is_none());
    }

    #[test]
    fn rtl_letters_without_explicit_direction() {
        assert_eq!(visual("مرحبا", false).unwrap().text, "ابحرم");
        assert_eq!(visual("ABC אבג 123", false).unwrap().text, "ABC 123 גבא");
        assert!(visual("abc 123", false).is_none());
        assert!(visual("中文", false).is_none());
    }

    #[test]
    fn numbers_marks_and_logical_copy() {
        let logical = "אבּג (123)";
        let v = visual(logical, true).unwrap();
        assert_eq!(v.text, "(123) גבּא");
        assert_eq!(v.copy(logical, 0, 1), ")");
        assert_eq!(v.copy(logical, 1, 4), "123");
        assert_eq!(v.copy(logical, 6, v.text.len()), "אבּג");
        assert_eq!(v.copy(logical, 0, v.text.len()), logical);
    }

    #[test]
    fn gradient_stays_one_selectable_run() {
        use super::super::types::{DisplayList, DrawKind};
        let mut page = crate::WebView::new_headless(400, 200);
        page.set_html_no_js("<body style='margin:0'><span style='background:linear-gradient(to right,red,blue);background-clip:text;color:transparent'>אבג</span></body>");
        let mut list = DisplayList::new();
        list.rebuild(page.layout_root_ref().unwrap(), None);
        let (cmd, display) = list
            .cmds
            .iter()
            .find_map(|cmd| match &cmd.kind {
                DrawKind::Text {
                    visual: Some(v), ..
                } => Some((cmd, v)),
                _ => None,
            })
            .unwrap();
        assert_eq!(display.text, "גבא");
        assert_eq!(display.gradient.len(), 3);
        assert!(display.gradient[0].0 < display.gradient[2].0);
        assert_ne!(display.gradient[0].1, display.gradient[2].1);
        let word = list
            .word_selection_at(cmd.src_x + 2, cmd.src_y + cmd.src_h / 2)
            .unwrap();
        assert_eq!(list.selected_text(&word), "אבג");
    }

    #[test]
    fn direction_hint_inherits_and_author_css_wins() {
        use super::super::types::{DisplayList, DrawKind};
        let check = |html: &str, right: bool| {
            let mut page = crate::WebView::new_headless(400, 200);
            page.set_html_no_js(html);
            let mut list = DisplayList::new();
            list.rebuild(page.layout_root_ref().unwrap(), None);
            let (cmd, display) = list
                .cmds
                .iter()
                .find_map(|cmd| match &cmd.kind {
                    DrawKind::Text {
                        text,
                        visual: Some(v),
                        ..
                    } if text == "אבג abc" => Some((cmd, &v.text)),
                    _ => None,
                })
                .unwrap();
            let word = list
                .word_selection_at(cmd.src_x + 2, cmd.src_y + cmd.src_h / 2)
                .unwrap();
            assert_eq!(list.selected_text(&word), if right { "abc" } else { "אבג" });
            if right {
                assert_eq!(display, "abc גבא");
                assert_eq!(cmd.src_x + cmd.src_w, 400);
            } else {
                assert_eq!(display, "גבא abc");
                assert_eq!(cmd.src_x, 0);
            }
        };
        check(
            "<body style='margin:0' dir=RTL><div>אבג abc</div></body>",
            true,
        );
        check(
            "<body style='margin:0'><div dir=rtl style='direction:ltr'>אבג abc</div></body>",
            false,
        );
    }
}
