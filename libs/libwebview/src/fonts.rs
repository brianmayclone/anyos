//! Which font files a page needs, https://www.w3.org/TR/css-fonts-4/#font-face-loading
//!
//! A page may declare dozens of faces. Only those that show text are fetched.
use crate::{css::FontFaceRule, dom::{NodeType, Tag}, style::{ComputedStyle, Display}, WebView};
use alloc::{string::String, vec::Vec};

/// Family in lower case, weight and slant.
type Face = (String, u32, bool);

#[derive(Default)]
pub(crate) struct FontRequests {
    /// Handed to the embedder, loaded or not.
    asked: Vec<Face>,
    failed: Vec<Face>,
    /// Styles and sheets seen by the last look, which need no second one.
    seen: Option<(usize, u64, usize, usize)>,
}

fn key(face: &FontFaceRule) -> Face {
    (face.family.to_ascii_lowercase(), face.weight.clamp(100, 900), face.italic)
}

impl WebView {
    /// Faces that visible text needs and nobody asked for yet, in document
    /// order. To be called after a layout.
    pub fn wanted_fonts(&mut self) -> Vec<FontFaceRule> {
        let styles = alloc::sync::Arc::clone(&self.resolved_styles_cache);
        let state = (
            alloc::sync::Arc::as_ptr(&styles) as usize,
            self.style_reuse.last_pass().0,
            self.external_sheets.len(),
            self.inline_sheets.len(),
        );
        if styles.is_empty() || self.fonts.seen == Some(state) {
            return Vec::new();
        }
        self.fonts.seen = Some(state);
        let mut rules: Vec<FontFaceRule> = self.all_font_faces().into_iter()
            .filter(|rule| !rule.src_url.is_empty()).cloned().collect();
        // Of several rules for one face the last one counts (section 11.4).
        let mut known = alloc::collections::BTreeSet::new();
        rules.reverse();
        rules.retain(|rule| known.insert(key(rule)));
        rules.reverse();
        let mut wanted = Vec::new();
        if rules.is_empty() {
            return wanted;
        }
        let faces: Vec<_> = rules.iter().enumerate().map(|(index, rule)| {
            let (family, weight, italic) = key(rule);
            (family, weight, italic, index as u32)
        }).collect();
        for (families, weight, italic) in self.styles_of_text(&styles) {
            for family in families.split(',') {
                let family = family.trim().trim_matches(['\'', '"']).trim();
                let mut usable = faces.clone();
                usable.retain(|(name, weight, italic, _)| {
                    name.eq_ignore_ascii_case(family)
                        && !self.fonts.failed.iter().any(|face| (&face.0, &face.1, &face.2) == (name, weight, italic))
                });
                let Some(index) = crate::choose_web_font(&usable, family, weight, italic) else { continue };
                let rule = &rules[index as usize];
                let face = key(rule);
                if !self.fonts.asked.contains(&face) {
                    self.fonts.asked.push(face);
                    wanted.push(rule.clone());
                }
                break;
            }
        }
        wanted
    }

    /// The file of a face was missing or unusable, so the next one counts.
    pub fn font_failed(&mut self, family: &str, weight: u32, italic: bool) {
        self.fonts.failed.push((family.to_ascii_lowercase(), weight.clamp(100, 900), italic));
        self.fonts.seen = None;
    }

    /// Every combination of families, weight and slant that shows text.
    fn styles_of_text(&self, styles: &[ComputedStyle]) -> Vec<(String, u32, bool)> {
        let mut found: Vec<(String, u32, bool)> = Vec::new();
        let Some(dom) = self.dom_val.as_ref() else { return found };
        let mut note = |style: &ComputedStyle| {
            let Some(family) = style.font_family.as_ref() else { return };
            let family: &str = family;
            let weight = u32::from(style.font_weight.0);
            let italic = matches!(style.font_style, crate::style::FontStyleVal::Italic);
            if !found.iter().any(|(f, w, i)| f == family && *w == weight && *i == italic) {
                found.push((String::from(family), weight, italic));
            }
        };
        let mut open: Vec<usize> = (0..dom.nodes.len()).filter(|&id| dom.nodes[id].parent.is_none()).collect();
        open.reverse();
        while let Some(id) = open.pop() {
            let Some(style) = styles.get(id) else { continue };
            match &dom.nodes[id].node_type {
                NodeType::Comment(_) => continue,
                NodeType::Text(text) => {
                    let parent = dom.nodes[id].parent.and_then(|id| styles.get(id));
                    if let Some(parent) = parent.filter(|_| !text.trim().is_empty()) {
                        note(parent);
                    }
                    continue;
                }
                NodeType::Element { tag, .. } => {
                    if style.display == Display::None {
                        continue;
                    }
                    if matches!(tag, Tag::Input | Tag::Textarea | Tag::Select) {
                        note(style);
                    }
                }
            }
            for generated in [&self.resolved_pseudo_styles.before, &self.resolved_pseudo_styles.after] {
                if let Some(style) = generated.get(id).and_then(|style| style.as_deref()) {
                    note(style);
                }
            }
            open.extend(dom.nodes[id].children.iter().rev());
        }
        found
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;
    use alloc::{string::String, vec::Vec};

    const FACES: &str = "<style>
        @font-face{font-family:A;font-weight:400;src:url(a4.woff2)}
        @font-face{font-family:A;font-weight:700;src:url(a7.woff2)}
        @font-face{font-family:A;font-weight:400;font-style:italic;src:url(a4i.woff2)}
        @font-face{font-family:B;src:url(b.woff2)}
        @font-face{font-family:Icons;src:url(i.woff2)}
        body{font-family:A,B,sans-serif}</style>";

    fn page(body: &str) -> WebView {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(&alloc::format!("{FACES}<body>{body}"));
        page
    }

    fn files(page: &mut WebView) -> Vec<String> {
        page.wanted_fonts().into_iter().map(|face| face.src_url).collect()
    }

    #[test]
    fn only_faces_of_shown_text_are_wanted_once() {
        for (body, expected) in [
            ("text", "a4.woff2"),
            ("<b>bold</b>", "a7.woff2"),
            ("<p style='font-weight:600'>x<em>y</em>", "a7.woff2 a4i.woff2"),
            ("<p style='font-family:b'>x", "b.woff2"),
            ("<div style='display:none'><b>x</b></div> <i> </i>", ""),
            ("<style>s::before{content:'\\e001';font-family:Icons}</style><s></s>", "i.woff2"),
            ("<p style='font-family:serif'>x", ""),
        ] {
            let mut page = page(body);
            assert_eq!(files(&mut page).join(" "), expected, "{body}");
            assert!(files(&mut page).is_empty());
            page.relayout();
            assert!(files(&mut page).is_empty());
        }
    }

    #[test]
    fn a_missing_file_leads_to_the_next_face_and_family() {
        let mut page = page("text");
        assert_eq!(files(&mut page), ["a4.woff2"]);
        for (family, weight, italic, next) in
            [("A", 400, false, "a7.woff2"), ("A", 700, false, "a4i.woff2"), ("a", 400, true, "b.woff2")]
        {
            page.font_failed(family, weight, italic);
            assert_eq!(files(&mut page), [next]);
        }
        page.font_failed("B", 400, false);
        assert!(files(&mut page).is_empty());
    }
}
