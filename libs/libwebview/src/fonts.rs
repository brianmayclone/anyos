//! Which font files a page needs, https://www.w3.org/TR/css-fonts-4/#font-face-loading
//!
//! A page may declare dozens of faces. Only those that show text are fetched.
use crate::{css::FontFaceRule, dom::{NodeType, Tag}, style::{ComputedStyle, Display}, WebView};
use alloc::{string::String, vec::Vec};
use crate::js::fonts::State;

/// Family in lower case, weight and slant.
pub(crate) type Face = (String, u32, bool);

#[derive(Default)]
pub(crate) struct FontRequests {
    /// Handed to the embedder, loaded or not.
    asked: Vec<Face>,
    failed: Vec<Face>,
    /// Styles and sheets seen by the last look, which need no second one.
    seen: Option<(usize, u64, usize, usize)>,
    /// The cascade and the numbers of faces scripts know about.
    told: Option<(alloc::sync::Weak<crate::style::PreparedStylesheets>, [usize; 3])>,
}

pub(crate) fn key(face: &FontFaceRule) -> Face {
    (face.family.to_ascii_lowercase(), face.weight.clamp(100, 900), face.italic)
}

fn lower(face: &Face) -> Face {
    (face.0.to_ascii_lowercase(), face.1, face.2)
}

/// One entry of a `font-family` list.
pub(crate) fn family_name(entry: &str) -> &str {
    entry.trim().trim_matches(['\'', '"']).trim()
}

impl WebView {
    /// The usable rules, one for each face. Of several the last one counts
    /// (section 11.4).
    fn font_rules(&self) -> Vec<FontFaceRule> {
        let mut rules: Vec<FontFaceRule> = self.all_font_faces().into_iter()
            .filter(|rule| !rule.src_url.is_empty()).cloned().collect();
        let mut known = alloc::collections::BTreeSet::new();
        rules.reverse();
        rules.retain(|rule| known.insert(key(rule)));
        rules.reverse();
        rules
    }

    /// Scripts have asked for fonts since the last `wanted_fonts`.
    pub fn scripts_want_fonts(&self) -> bool {
        self.js_runtime.fonts.borrow().news
    }

    /// Tell scripts which faces there are and what became of them.
    pub(crate) fn publish_fonts(&mut self) {
        if self.js_runtime.is_away() {
            return;
        }
        let Some(prepared) = self.prepared_stylesheets.as_ref().map(alloc::sync::Arc::downgrade) else { return };
        let counts = [self.fonts.asked.len(), self.fonts.failed.len(), self.web_fonts.len()];
        if self.fonts.told.as_ref().is_some_and(|(sheets, told)| sheets.ptr_eq(&prepared) && *told == counts) {
            return;
        }
        self.fonts.told = Some((prepared, counts));
        let mut faces: Vec<_> = self.font_rules().into_iter().map(|rule| (rule, 0)).collect();
        faces.extend(self.js_runtime.fonts.borrow().own.iter().map(|own| (own.rule.clone(), own.id)));
        let faces = faces.into_iter().map(|(rule, own)| {
            let face = key(&rule);
            let state = if self.fonts.failed.contains(&face) {
                State::Failed
            } else if self.has_web_font_style(&face.0, face.1, face.2) {
                State::Loaded
            } else if self.fonts.asked.contains(&face) {
                State::Loading
            } else {
                State::Unloaded
            };
            ((rule.family, face.1, face.2), state, own)
        }).collect();
        self.js_runtime.publish_fonts(faces);
    }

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
        if styles.is_empty() || self.fonts.seen == Some(state) && !self.scripts_want_fonts() {
            return Vec::new();
        }
        self.fonts.seen = Some(state);
        let mut rules = self.font_rules();
        let mut wanted = Vec::new();
        let asked = {
            let mut scripts = self.js_runtime.fonts.borrow_mut();
            scripts.news = false;
            for own in &scripts.own {
                let face = key(&own.rule);
                if own.shown || scripts.asked.iter().any(|asked| lower(asked) == face) {
                    rules.retain(|rule| key(rule) != face);
                    rules.push(own.rule.clone());
                }
            }
            core::mem::take(&mut scripts.asked)
        };
        if rules.is_empty() {
            return wanted;
        }
        let faces: Vec<_> = rules.iter().enumerate().map(|(index, rule)| {
            let (family, weight, italic) = key(rule);
            (family, weight, italic, index as u32)
        }).collect();
        for face in asked.iter().map(lower) {
            let rule = rules.iter().find(|rule| key(rule) == face);
            if let Some(rule) = rule.filter(|_| !self.fonts.asked.contains(&face)) {
                self.fonts.asked.push(face);
                wanted.push(rule.clone());
            }
        }
        for (families, weight, italic) in self.styles_of_text(&styles) {
            for family in families.split(',') {
                let family = family_name(family);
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
        if !wanted.is_empty() {
            self.publish_fonts();
        }
        wanted
    }

    /// The file of a face was missing or unusable, so the next one counts.
    pub fn font_failed(&mut self, family: &str, weight: u32, italic: bool) {
        self.fonts.failed.push((family.to_ascii_lowercase(), weight.clamp(100, 900), italic));
        self.fonts.seen = None;
    }

    /// The weights that a variable font has to show, with a font for each.
    pub(crate) fn cuts(&self, family: &str, weight: u32, italic: bool, font_id: u32) -> Vec<(u32, u32)> {
        let Some(first) = libfont_client::weight(font_id, weight) else { return Vec::new() };
        let mut cuts = alloc::vec![(weight, first)];
        let face = (String::from(family), weight, italic);
        let own = self.js_runtime.fonts.borrow().own.iter().find(|own| key(&own.rule) == face).map(|own| own.rule.weights);
        let range = own.or_else(|| self.font_rules().iter().find(|rule| key(rule) == face).map(|rule| rule.weights));
        let Some((low, high)) = range.filter(|(low, high)| low < high) else { return cuts };
        let mut weights: Vec<u32> = (1..10).map(|step| step * 100).collect();
        weights.extend(self.styles_of_text(&self.resolved_styles_cache).into_iter()
            .filter(|(families, _, _)| families.split(',').any(|entry| family_name(entry).eq_ignore_ascii_case(family)))
            .map(|(_, weight, _)| weight));
        for weight in weights {
            if (low..=high).contains(&weight) && !cuts.iter().any(|cut| cut.0 == weight) {
                cuts.extend(libfont_client::weight(font_id, weight).map(|id| (weight, id)));
            }
        }
        cuts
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

    fn logged(page: &mut WebView) -> String {
        for _ in 0..8 {
            page.tick(20);
        }
        let dom = page.dom_val.take().unwrap();
        let log = page.js_runtime.eval_with_dom("log.splice(0).join(' ')", &dom).to_js_string();
        page.dom_val = Some(dom);
        log
    }

    #[test]
    fn a_variable_font_serves_every_weight_in_its_range() {
        let mut page = page("<style>@font-face{font-family:V;font-weight:100 800;src:url(v.woff2)}
            p{font-family:V}</style><p style=font-weight:180>A</p><p style=font-weight:900>B</p>");
        let face = page.wanted_fonts().remove(0);
        page.register_web_font_with_style(&face.family, face.weight, face.italic, 5000);
        for (weight, id) in [(180, 5180), (400, 5400), (700, 5700), (900, 5800)] {
            assert_eq!(page.web_font_id_for_style("V", weight, false), Some(id), "{weight}");
        }
        // One weight of such a file, as font services give it.
        page.register_web_font_with_style("Other", 300, false, 5000);
        assert_eq!(page.web_font_id_for_style("Other", 700, false), Some(5300));
    }

    #[test]
    fn scripts_ask_for_fonts_and_hear_when_they_are_there() {
        let mut page = page("<b>x</b>");
        page.execute_js(&["var log = [], say = x => log.push(x), f = document.fonts;\
            say(f.size); say(f.status); say(f instanceof FontFaceSet); say(f.check('12px b')); say(f.check('12px none'));\
            f.ready.then(() => say('ready'));\
            f.onloading = () => say('loading'); f.onloadingdone = e => say('done:' + e.fontfaces.map(x => x.family));\
            f.load('italic 12px \"A\", serif').then(l => say(l.length + l[0].family + l[0].style + l[0].weight));\
            f.load('12px none').then(l => say('none' + l.length)); f.load('12').catch(e => say(e.name));\
            f.load('12px Icons').catch(e => say('failed:' + e.name))".into()]);
        let first = logged(&mut page);
        assert!(first.starts_with("5 loaded true false true") && first.contains("none0") && first.contains("SyntaxError"), "{first}");
        assert!(page.scripts_want_fonts());
        assert_eq!(files(&mut page), ["a4i.woff2", "i.woff2", "a7.woff2"]);
        assert!(!page.scripts_want_fonts() && files(&mut page).is_empty());
        page.register_web_font_with_style("A", 400, true, 7);
        page.relayout();
        assert_eq!(logged(&mut page), "1Aitalic400");
        page.font_failed("Icons", 400, false);
        page.register_web_font_with_style("A", 700, false, 8);
        page.relayout();
        assert_eq!(logged(&mut page), "failed:NetworkError done:A,A ready");
        page.execute_js(&["f.ready.then(x => say(x === f)); say(f.check('italic 12px A') + f.status)".into()]);
        assert_eq!(logged(&mut page), "trueloaded true");
    }

    #[test]
    fn scripts_bring_fonts_of_their_own() {
        let mut page = page("<p style='font-family:Mine'>x");
        page.execute_js(&["var log = [], say = x => log.push(x), f = document.fonts;\
            var m = new FontFace('Mine', 'url(m.woff2)', { weight: '700' }); say(m.status + f.size);\
            m.loaded.then(x => say(x === m)); m.load().then(() => { f.add(m); say(f.has(m) + ':' + f.size + f.delete(m) + f.size) });\
            var d = new FontFace('Data', new Uint8Array([1, 2, 3, 4])); say(d.status);\
            new FontFace('Bad', 'nothing').loaded.catch(e => say(e.name))".into()]);
        assert_eq!(logged(&mut page), "unloaded5 loading SyntaxError");
        assert_eq!(files(&mut page), ["m.woff2", "data:font/ttf;base64,AQIDBA=="]);
        page.register_web_font_with_style("Mine", 700, false, 9);
        page.relayout();
        assert_eq!(logged(&mut page), "true true:6true5");
    }
}
