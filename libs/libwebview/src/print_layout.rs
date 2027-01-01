//! Paginate a separate layout of the current document. No scripts run here.
use super::{css::Medium, style, WebView};
use alloc::{boxed::Box, sync::Arc, vec::Vec};

/// Print coordinates are CSS pixels inside the paper margins.
pub struct PrintLayout {
    view: Box<WebView>,
    slices: Vec<(i32, i32)>,
}

impl WebView {
    /// Lay out all pages before painting only those requested by the user.
    #[cfg(feature = "printing")]
    pub fn print_pdf(&mut self, title: &str, paper: &libprint::pages::Paper) -> Option<Vec<u8>> {
        let (width, height) = paper.dimensions();
        let layout = self.print_layout(width, height, libprint::pages::MOST_PAGES)?;
        let root = layout.view.layout_root_ref()?;
        paper.pdf(title, layout.page_count(), |index, page| {
            crate::renderer::print::paint(root, &self.images, page, width, layout.view.bg_color_cached, layout.slices[index])
        })
    }

    /// Resolve loaded styles for paper without changing the displayed cascade,
    /// geometry, scroll offset or script realm. The caller supplies the page cap.
    pub fn print_layout(&mut self, width: u32, height: u32, limit: usize) -> Option<PrintLayout> {
        if width == 0 || height == 0 || width > 4096 || height > 4096 || limit == 0 {
            return None;
        }
        if self.inline_sheets_dirty {
            self.current_stylesheets()?;
        }
        let dom = self.dom_val.as_ref()?;
        let (w, h) = (width as i32, height as i32);
        let mut view = Box::new(Self::new_headless(width, height));
        view.web_fonts = self.web_fonts.clone();
        view.current_url.clone_from(&self.current_url);
        view.skip_progressive_layout = true;
        view.inline_sheets_dirty = false;
        view.prepared_stylesheets = Some(Arc::new(style::PreparedStylesheets::prepare_for(
            &mut view.sheet_cache, &self.sheets_for(Medium::Print, w, h), w, h, Medium::Print, 100,
        )));
        // As for child-frame layout, lend the decoded images for sizing only.
        core::mem::swap(&mut view.images, &mut self.images);
        view.layout_document(dom, None, false);
        core::mem::swap(&mut view.images, &mut self.images);

        let mut breaks = Vec::new();
        for (id, style) in view.resolved_styles_cache.iter().enumerate() {
            let parts = &style.columns;
            if !parts.page_before && !parts.page_after {
                continue;
            }
            let Some((_, top, _, size)) = view.node_bounds(id) else { continue };
            if parts.page_before {
                breaks.push(top);
            }
            if parts.page_after {
                breaks.push(top.saturating_add(size));
            }
        }
        let slices = paginate(view.total_height(), h, breaks, limit)?;
        Some(PrintLayout { view, slices })
    }
}

impl PrintLayout {
    /// Count all pages before the print dialog's range is applied.
    pub fn page_count(&self) -> usize {
        self.slices.len()
    }
}

/// Each slice ends at the next forced break or the paper edge, whichever
/// comes first. Coincident breaks must not produce an extra empty page.
fn paginate(total: i32, height: i32, mut breaks: Vec<i32>, limit: usize) -> Option<Vec<(i32, i32)>> {
    breaks.retain(|&at| at > 0 && at < total);
    breaks.sort_unstable();
    breaks.push(total);
    let mut pages = Vec::new();
    let mut top = 0i32;
    for end in breaks {
        while top < end {
            if pages.len() == limit {
                return None;
            }
            let bottom = top.saturating_add(height).min(end);
            pages.push((top, bottom));
            top = bottom;
        }
    }
    (!pages.is_empty()).then_some(pages)
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn forced_breaks_restart_the_page_and_respect_the_limit() {
        assert_eq!(paginate(250, 100, alloc::vec![0, 60, 60, 250], 3).unwrap(),
            [(0, 60), (60, 160), (160, 250)]);
        assert!(paginate(i32::MAX, 10, Vec::new(), 3).is_none());
    }

    #[test]
    fn print_rules_and_page_breaks_leave_screen_geometry_and_scroll_alone() {
        let mut screen = WebView::new_headless(320, 100);
        screen.set_html_no_js(r#"<style>body{margin:0}div{height:120px}
            @media print { div{height:40px} #b{break-before:page} }
            </style><style media="print">#b{height:55px}</style>
            <body><div id=a>A</div><div id=b>B</div></body>"#);
        let id = screen.dom().unwrap().nodes_with_id("b")[0];
        screen.offscreen_scroll = 60;
        let before = screen.node_bounds(id).unwrap();
        assert_eq!(before.3, 120);
        for (w, h) in [(640, 900), (900, 640)] {
            let print = screen.print_layout(w, h, 5).unwrap();
            assert_eq!(print.page_count(), 2);
            assert_eq!(print.slices[0], (0, 40));
            assert_eq!(print.view.node_bounds(id).unwrap().3, 55);
            assert_eq!(screen.node_bounds(id), Some(before));
            assert_eq!(screen.scroll_state_y(), 60);
        }
    }
}

#[cfg(all(test, feature = "host", feature = "printing"))]
mod pdf_tests {
    use super::*;
    use libprint::pages::Paper;
    const LIMIT: usize = 8 * 1024 * 1024;

    #[test]
    fn only_selected_pages_are_painted() {
        let mut screen = WebView::new_headless(320, 100);
        screen.set_html_no_js("<style>p{margin:0}#next{break-before:page}</style><body><p>First</p><p id=next>ABC</p>");
        let has = |data: &[u8], needle: &[u8]| data.windows(needle.len()).any(|part| part == needle);
        for size in [(595., 842.), (842., 595.)] {
            let paper = Paper::with_limits(size, Some((2, 2)), LIMIT);
            let data = screen.print_pdf("local", &paper).unwrap();
            assert!(has(&data, b"/Count 1 "));
            assert!(has(&data, b"/Subtype /Form"));
            assert!(!has(&data, b"/Subtype /Image"));
            let options = Paper::with_limits(size, Some((3, 3)), LIMIT);
            assert!(screen.print_pdf("local", &options).is_none());
        }
    }

    #[test]
    fn missing_outline_uses_the_rendered_page() {
        let mut screen = WebView::new_headless(320, 100);
        let paper = Paper::with_limits((595., 842.), None, LIMIT);
        // Only the tilde lacks an outline in the host test font.
        for (text, bitmap) in [("ABC", false), ("A~C", true)] {
            screen.set_html_no_js(&alloc::format!("<body><p>{text}</p>"));
            let data = screen.print_pdf("fallback", &paper).unwrap();
            assert_eq!(data.windows(15).any(|s| s == b"/Subtype /Image"), bitmap);
        }
    }

    #[test]
    fn combining_text_uses_the_shaped_image() {
        let mut screen = WebView::new_headless(320, 100);
        screen.set_html_no_js("<body><p>é</p>");
        let data = screen.print_pdf("local", &Paper::with_limits((595., 842.), None, LIMIT)).unwrap();
        assert!(data.windows(15).any(|s| s == b"/Subtype /Image"));
    }

    /// Text is in the file, also where the page is a picture.
    #[test]
    fn printed_text_is_found() {
        let mut screen = WebView::new_headless(320, 100);
        let paper = Paper::with_limits((595., 842.), None, LIMIT);
        let has = |data: &[u8], needle: &[u8]| data.windows(needle.len()).any(|part| part == needle);
        for (style, bitmap) in [("", false), ("font-family:Ahem;opacity:0.5", true)] {
            screen.set_html_no_js(&alloc::format!("<body><p style='{style}'>ABC</p>"));
            let data = screen.print_pdf("local", &paper).unwrap();
            assert_eq!(has(&data, b"/Subtype /Image"), bitmap);
            // The widths name each letter of the text.
            for code in [b"65 [", b"66 [", b"67 ["] {
                assert!(has(&data, code), "{style}");
            }
        }
        screen.set_html_no_js("<body><p style='opacity:0'>ABC</p>");
        assert!(!has(&screen.print_pdf("local", &paper).unwrap(), b"/ToUnicode"));
    }

    /// What a page covers cannot be found, whatever it is covered with.
    #[test]
    fn covered_text_is_left_out() {
        let mut screen = WebView::new_headless(320, 100);
        let paper = Paper::with_limits((595., 842.), None, LIMIT);
        let has = |data: &[u8], needle: &[u8]| data.windows(needle.len()).any(|part| part == needle);
        for look in [
            "background:#000", "background:#000;border-radius:6px", "background:#000;opacity:0.98",
            "background:linear-gradient(#000,#333)", "background:#000;transform:rotate(1deg)",
            "backdrop-filter:blur(8px)",
        ] {
            for (left, found) in [(-50, false), (300, true)] {
                // Only Ahem is drawn by the host tests.
                screen.set_html_no_js(&alloc::format!("<body style='margin:0;font:16px/20px Ahem'><p style='margin:0;padding:20px 0'>ABC</p>\
                    <div style='position:absolute;left:{left}px;top:0;width:200px;height:60px;{look}'></div>\
                    <p style='margin-top:80px'>XYZ</p>"));
                let data = screen.print_pdf("local", &paper).unwrap();
                assert!(has(&data, b"88 ["), "{look}");
                for code in [b"65 [", b"66 [", b"67 ["] {
                    assert_eq!(has(&data, code), found, "{look} {left}");
                }
            }
        }
        // Outlines below a bar would be in the file, so the page becomes a picture.
        for (left, radius, picture) in [(-50, 0, true), (-50, 6, true), (300, 0, false)] {
            screen.set_html_no_js(&alloc::format!("<body style='margin:0'><p style='margin:0;padding:20px 0'>ABC</p>\
                <div style='position:absolute;left:{left}px;top:0;width:200px;height:60px;background:#000;border-radius:{radius}px'></div>"));
            let data = screen.print_pdf("local", &paper).unwrap();
            assert_eq!(has(&data, b"/Subtype /Image"), picture);
            assert_eq!(has(&data, b"65 ["), !picture);
            // Neither the text nor its outlines are left.
            assert_eq!(has(&data, b"/Subtype /Form"), !picture);
        }
    }

    /// A label on the bar does not bring back what is below it, and only the
    /// covered part of a line is left out.
    #[test]
    fn only_the_seen_part_is_found() {
        let mut screen = WebView::new_headless(320, 100);
        let paper = Paper::with_limits((595., 842.), None, LIMIT);
        let has = |data: &[u8], needle: &[u8]| data.windows(needle.len()).any(|part| part == needle);
        screen.set_html_no_js("<body style='margin:0;font:16px/20px Ahem'><p style='margin:0;padding:20px 0'>ABC <span style='position:relative'>DEF\
            <b style='position:absolute;left:-2px;top:-4px;width:90px;height:40px;background:#000;border-radius:3px;color:#fff;font-weight:400'>XYZ</b></span></p>\
            <p>G_H</p>");
        let data = screen.print_pdf("local", &paper).unwrap();
        for (letter, found) in [('A', true), ('C', true), ('D', false), ('E', false), ('F', false), ('X', true), ('Z', true), ('G', true), ('_', true), ('H', true)] {
            assert_eq!(has(&data, alloc::format!("{} [", letter as u32).as_bytes()), found, "{letter}");
        }
    }

    /// Underlined text stays text on a page without pictures.
    #[test]
    fn a_line_does_not_make_a_picture() {
        let mut screen = WebView::new_headless(320, 100);
        screen.set_html_no_js("<body><p><u>ABC</u> <s>XYZ</s></p>");
        let data = screen.print_pdf("local", &Paper::with_limits((595., 842.), None, LIMIT)).unwrap();
        assert!(!data.windows(15).any(|s| s == b"/Subtype /Image"));
    }
}
