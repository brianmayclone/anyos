//! Subresources the engine requests itself, over the transport of scripts.
//!
//! The embedder loads what the markup of a page names. Nobody tells it about
//! the `@import` rules of a `<style>` element, and it never sees a child
//! document again once that is alive. There the engine also loads style sheet
//! links, images and fonts.
//!
//! The view knows what is missing, but only the script runtime can send
//! requests, possibly on another thread. Both exchange plain data.

use alloc::{string::String, sync::Arc, vec::Vec};

use crate::{
    css,
    dom::{Dom, Tag},
    js::{Destination, LateReply},
    WebView,
};

mod preload;

type Pixels = (Vec<u32>, u32, u32);
/// Decode a raster or vector picture.
type Picture = fn(&[u8]) -> Option<Pixels>;
/// Register a font. Without bytes, the rule itself contains the file.
type Font = fn(&css::FontFaceRule, Option<&[u8]>) -> Option<u32>;

const MAX_SHEETS: usize = 64;
const MAX_IMAGES: usize = 256;

#[derive(Default)]
pub(crate) struct Late {
    serial: u32,
    roots: Vec<Root>,
    images: Vec<(u32, String)>,
    asked_images: alloc::collections::BTreeSet<String>,
    fonts: Vec<(u32, css::FontFaceRule)>,
    preloads: preload::Preloads,
    loaders: Option<(Picture, Font)>,
}

/// One `@import` of a `<style>` element, or one link, with everything the
/// loaded sheet imports.
struct Root {
    order: Vec<usize>,
    href: String,
    /// Requests under way, and the place of each sheet in the cascade.
    open: Vec<(u32, Vec<usize>)>,
    requested: usize,
    failed: bool,
}

impl WebView {
    /// Let a child document load its own images and fonts.
    pub fn set_frame_loaders(&mut self, picture: Picture, font: Font) {
        self.late.loaders = Some((picture, font));
        self.inline_sheets_dirty = true;
    }

    fn next_late(&mut self) -> u32 {
        self.late.serial = self.late.serial.wrapping_add(1);
        self.late.serial
    }

    /// Called when the `<style>` and `<link>` elements were read again.
    pub(crate) fn want_late_sheets(&mut self, dom: &Dom) {
        self.want_preloads(dom);
        let mut wanted: Vec<(Vec<usize>, String)> = Vec::new();
        for (_, sheet) in &self.inline_sheets {
            let Some((_, place)) = sheet.source_order.split_last() else { continue };
            for (index, href) in sheet.imports.iter().enumerate() {
                let mut order = place.to_vec();
                // Constructed sheets must not import anything.
                if order.is_empty() {
                    continue;
                }
                order.extend_from_slice(&[index, usize::MAX]);
                wanted.push((order, href.clone()));
            }
        }
        if self.late.loaders.is_some() {
            wanted.extend((0..dom.nodes.len()).filter_map(|node| Some((alloc::vec![node, usize::MAX], sheet_link(dom, node)?))));
        }
        if wanted.is_empty() && self.late.roots.is_empty() {
            return;
        }

        let mut roots = core::mem::take(&mut self.late.roots);
        let before = self.external_sheets.len();
        roots.retain(|root| {
            let keep = wanted.iter().any(|(order, href)| *order == root.order && *href == root.href);
            if !keep {
                let place = &root.order[..root.order.len() - 1];
                self.external_sheets.retain(|sheet| !sheet.source_order.starts_with(place));
            }
            keep
        });
        if self.external_sheets.len() != before {
            self.prepared_stylesheets = None;
            self.keyframes_dirty = true;
        }
        self.late.roots = roots;
        for (order, href) in wanted {
            if self.late.roots.len() >= MAX_SHEETS || self.late.roots.iter().any(|root| root.order == order) {
                continue;
            }
            let foreign = self.external_sheets.iter().any(|sheet| sheet.source_order == order);
            let mut root = Root { order, href, open: Vec::new(), requested: 1, failed: false };
            if !foreign {
                let serial = self.next_late();
                root.open.push((serial, root.order.clone()));
                self.js_runtime.request_late(serial, Destination::Style, &root.href);
            }
            self.late.roots.push(root);
        }
    }

    /// Images of a child document, found while painting.
    pub(crate) fn want_late_image(&mut self, src: &str) {
        if self.late.loaders.is_none() || src.is_empty() || src.starts_with("data:") || src.starts_with("blob:")
            || self.late.asked_images.len() >= MAX_IMAGES || !self.late.asked_images.insert(String::from(src))
        {
            return;
        }
        let serial = self.next_late();
        self.late.images.push((serial, String::from(src)));
        self.js_runtime.request_late(serial, Destination::Image, src);
    }

    /// Fonts of a child document. Returns true if the layout is out of date.
    pub(crate) fn want_late_fonts(&mut self) -> bool {
        let Some((_, load)) = self.late.loaders else { return false };
        if self.late.roots.iter().any(|root| !root.open.is_empty()) {
            // The rules may still change.
            return false;
        }
        let mut changed = false;
        for face in self.wanted_fonts() {
            if face.src_url.starts_with("data:") {
                self.late_font(&face, load(&face, None));
                changed = true;
                continue;
            }
            let serial = self.next_late();
            self.js_runtime.request_late(serial, Destination::Font, &face.src_url);
            self.late.fonts.push((serial, face));
        }
        changed
    }

    fn late_font(&mut self, face: &css::FontFaceRule, id: Option<u32>) {
        match id {
            Some(id) => self.register_web_font_with_style(&face.family, face.weight, face.italic, id),
            None => self.font_failed(&face.family, face.weight, face.italic),
        }
    }

    /// Whether the engine loads the images and links of this document.
    pub(crate) fn loads_late(&self) -> bool {
        self.late.loaders.is_some()
    }

    /// Use the answers that have arrived. Returns true if the document needs
    /// a new layout.
    pub(crate) fn take_late(&mut self) -> bool {
        let mut changed = false;
        for (serial, reply) in self.js_runtime.take_late_replies() {
            if let Some(at) = self.late.images.iter().position(|(id, _)| *id == serial) {
                let (_, src) = self.late.images.swap_remove(at);
                let picture = self.late.loaders.and_then(|(decode, _)| decode(&reply?.body));
                if let Some((pixels, w, h)) = picture {
                    changed |= self.add_image_and_get_layout_effect(&src, pixels, w, h);
                }
                self.image_finished(&src);
                self.late_paint = true;
            } else if let Some(at) = self.late.fonts.iter().position(|(id, _)| *id == serial) {
                let (_, face) = self.late.fonts.swap_remove(at);
                let id = self.late.loaders.and_then(|(_, load)| load(&face, Some(&reply?.body)));
                self.late_font(&face, id);
                changed = true;
            } else if !self.finish_preload(serial, reply.is_some()) {
                changed |= self.late_sheet(serial, reply);
            }
        }
        changed
    }

    fn late_sheet(&mut self, serial: u32, reply: Option<LateReply>) -> bool {
        // An answer for a replaced sheet has no owner any more.
        let Some(at) = self.late.roots.iter().position(|root| root.open.iter().any(|open| open.0 == serial)) else {
            return false;
        };
        let mut root = self.late.roots.swap_remove(at);
        let slot = root.open.iter().position(|open| open.0 == serial).unwrap_or(0);
        let (_, order) = root.open.swap_remove(slot);
        match reply.filter(LateReply::is_style_sheet) {
            Some(reply) => {
                let text = String::from_utf8_lossy(&reply.body);
                let text = css::rewrite_urls(&text, |url| reply.resolve(url));
                let mut sheet = css::parse_stylesheet(&text);
                for (index, href) in sheet.imports.iter().enumerate() {
                    if root.requested >= MAX_SHEETS {
                        break;
                    }
                    let mut place = order[..order.len() - 1].to_vec();
                    place.extend_from_slice(&[index, usize::MAX]);
                    let serial = self.next_late();
                    self.js_runtime.request_late(serial, Destination::Style, &reply.resolve(href));
                    root.open.push((serial, place));
                    root.requested += 1;
                }
                if order.len() == 2 && self.sheet_is_readable(order[0], &reply.resolve(""), None) {
                    sheet.text = Some(Arc::from(text));
                }
                sheet.source_order = order;
                self.external_sheets.push(Arc::new(sheet));
                self.prepared_stylesheets = None;
                self.keyframes_dirty = true;
            }
            None => root.failed = true,
        }
        let done = root.open.is_empty();
        if done && root.order.len() == 2 {
            self.js_runtime.queue_stylesheet_event(root.order[0], &root.href, !root.failed);
        }
        self.late.roots.push(root);
        // One new layout for a sheet and all its parts.
        done
    }

    /// The same for a page of its own. Child documents wait for the paint.
    pub(crate) fn apply_late(&mut self) -> bool {
        if self.loads_late() || !self.take_late() {
            return false;
        }
        self.relayout();
        true
    }

    pub(crate) fn clear_late(&mut self) {
        self.late = Late::default();
    }
}

/// The address of a connected `<link rel=stylesheet>`.
fn sheet_link(dom: &Dom, node: usize) -> Option<String> {
    if dom.tag(node) != Some(Tag::Link) || dom.attr(node, "disabled").is_some() {
        return None;
    }
    let rel = dom.attr(node, "rel")?;
    let href = dom.attr(node, "href").filter(|href| !href.trim().is_empty())?;
    if !rel.split_ascii_whitespace().any(|word| word.eq_ignore_ascii_case("stylesheet")) {
        return None;
    }
    dom.is_connected(node).then(|| String::from(href))
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::js::{ScriptRequest, ScriptResponse};

    const PAGE: &str = "https://page.test/dir/index.html";

    fn serve(request: &ScriptRequest) -> Option<ScriptResponse> {
        let field = |name: &str, value: &str| (String::from(name), String::from(value));
        let css = field("content-type", "text/css");
        let (headers, body) = match request.url.as_str() {
            "https://cdn.test/a/top.css" => (vec![css], "@import 'sub/deep.css'; p{color:#010101;height:11px} b{height:20px}"),
            "https://cdn.test/a/sub/deep.css" => (vec![css], "p{color:#020202;width:22px} b{height:10px}"),
            "https://page.test/dir/late.css" => (vec![css], "p{background:url(../pic.png)}"),
            "https://page.test/pic.png" => (vec![field("content-type", "image/png")], "PIC"),
            "https://page.test/f.woff" => (vec![], "FONT"),
            "https://cdn.test/wrong.css" => (vec![field("content-type", "text/html"), field("x-content-type-options", "nosniff")], "p{height:99px}"),
            _ => return Some(ScriptResponse { status: 404, ..Default::default() }),
        };
        assert_eq!(request.destination, match request.url.rsplit('.').next()? {
            "css" => Destination::Style, "png" => Destination::Image, _ => Destination::Font,
        });
        Some(ScriptResponse { status: 200, headers, body: body.into(), ..Default::default() })
    }

    fn open(html: &str, frame: bool) -> WebView {
        let mut page = WebView::new_child_frame(300, 200);
        page.set_url(PAGE);
        page.set_html_dom_only(html);
        page.js_runtime().set_script_transport(PAGE, serve);
        if frame {
            page.set_frame_loaders(
                |data| (data == b"PIC").then(|| (vec![0xff112233; 4], 2, 2)),
                |face, data| (face.family == "F" && data == Some(b"FONT")).then_some(0),
            );
        }
        page.execute_js(&[String::from("window.log = [];")]);
        page.relayout();
        page
    }

    fn settle(page: &mut WebView) {
        for _ in 0..8 {
            page.run_timers(16);
            if page.take_late() || page.want_late_fonts() {
                page.relayout();
            }
        }
    }

    fn color(page: &WebView) -> u32 {
        let dom = page.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(Tag::P)).unwrap();
        page.resolved_style_ref(node).unwrap().color
    }

    #[test]
    fn style_elements_load_their_imports_in_cascade_order() {
        let mut page = open("<style>@import 'https://cdn.test/a/top.css'; p{color:#030303}</style><p>x</p><b></b>", false);
        settle(&mut page);
        assert_eq!(color(&page), 0xff030303);
        assert_eq!(page.external_sheets.len(), 2);
        // Inserted by a script, then changed and removed again.
        page.execute_js(&[String::from("var s = document.createElement('style'); s.textContent = '@import url(https://cdn.test/a/sub/deep.css);'; document.body.append(s);")]);
        settle(&mut page);
        assert_eq!((color(&page), page.external_sheets.len()), (0xff020202, 3));
        page.execute_js(&[String::from("s.textContent = '@import url(https://cdn.test/wrong.css);'")]);
        settle(&mut page);
        assert_eq!((color(&page), page.external_sheets.len()), (0xff030303, 2));
        page.execute_js(&[String::from("document.querySelector('style').remove()")]);
        settle(&mut page);
        assert_eq!(page.external_sheets.len(), 0);
        assert!(!page.js_runtime().has_pending_js_work());
    }

    #[test]
    fn a_child_document_loads_late_links_images_and_fonts_itself() {
        let mut page = open("<style>@font-face{font-family:F;src:url(/f.woff)} p{font-family:F}</style><p>x</p><img src='/none.png'>", true);
        page.set_frame_image_renderers(|_, _, _| None, |_| None, None);
        page.execute_js(&[String::from(r#"
            for (const name of ['late.css', 'missing.css']) {
                const link = document.createElement('link');
                link.rel = 'stylesheet'; link.href = name;
                link.onload = () => log.push('+' + name); link.onerror = () => log.push('-' + name);
                document.head.append(link);
            }
            document.querySelector('img').onerror = () => log.push('-img');
        "#)]);
        for _ in 0..3 {
            settle(&mut page);
            page.refresh_frame_svgs();
        }
        settle(&mut page);
        assert!(page.images.has_pixels_for("https://page.test/pic.png"));
        assert!(page.has_web_font_style("F", 400, false));
        page.execute_js(&[String::from("document.title = log.sort().join()")]);
        assert_eq!(page.get_title().as_deref(), Some("+late.css,-img,-missing.css"));
        assert!(!page.js_runtime().has_pending_js_work());
    }

    #[test]
    fn arrivals_during_a_script_reach_the_page() {
        let mut page = open("<head><link rel=stylesheet href=a.css></head><p>x</p>", false);
        page.execute_js(&[String::from("document.querySelector('link').onload = () => log.push('sheet');")]);
        let state = page.take_js_execution_state().unwrap();
        let link = (0..state.dom.nodes.len()).find(|&id| state.dom.tag(id) == Some(Tag::Link)).unwrap();
        page.js_runtime().register_module_source("./part.js", "export const part = 7;");
        page.queue_stylesheet_event(link, "a.css", true);
        page.finish_js_execution_state(state);
        page.execute_js(&[String::from("import { part } from './part.js'; log.push(part);")]);
        settle(&mut page);
        page.execute_js(&[String::from("document.title = log.join()")]);
        assert_eq!(page.get_title().as_deref(), Some("7,sheet"));
    }

    #[test]
    fn a_page_opened_during_a_script_gets_its_modules() {
        let mut page = open("<p>old</p>", false);
        let running = page.take_js_execution_state().unwrap();
        page.navigate_clear();
        drop(running);
        page.set_url("https://site.test/new/");
        page.set_html_dom_only("<p>new</p>");
        page.js_runtime().register_module_source("./part.js", "export const part = 7;");
        let mut state = page.take_js_execution_state().unwrap();
        state.execute_script_at(None, "import { part } from './part.js'; document.title = part;".into());
        page.finish_js_execution_state(state);
        assert_eq!(page.get_title().as_deref(), Some("7"));
    }
}
