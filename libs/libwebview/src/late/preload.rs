//! `<link rel=preload>` (HTML, section 4.6.7.18).
//!
//! Pages fetch a style sheet this way and turn the link into one as soon as it
//! tells `load`. Without the event they stay without their looks.

use alloc::{string::String, sync::Arc, vec::Vec};

use crate::{
    css::{self, MediaList, Stylesheet},
    dom::{Dom, Tag},
    js::{Destination, LateReply},
    WebView,
};

const MAX_PRELOADS: usize = 128;

#[derive(Default)]
pub(super) struct Preloads {
    /// Every link that was asked for, until it changes.
    asked: Vec<Wish>,
    open: Vec<(u32, Wish)>,
    requested: usize,
    ready: Arc<Vec<Ready>>,
}

/// A style sheet that waits for a link to use it. Scripts read its values in
/// the same moment they turn the link into a style sheet.
pub(crate) struct Ready {
    href: String,
    sheet: Stylesheet,
}

#[derive(Clone, PartialEq)]
struct Wish {
    link: usize,
    href: String,
    kind: Destination,
}

impl WebView {
    /// Called when the `<style>` and `<link>` elements were read again.
    pub(super) fn want_preloads(&mut self, dom: &Dom) {
        let (width, height) = (self.viewport_width, self.viewport_height as i32);
        let wishes: Vec<Wish> = self.sheet_nodes.owners()
            // The file itself comes from its later use. Only a script that
            // may listen needs to know about it now.
            .filter(|&link| dom.tag(link) == Some(Tag::Link) && self.js_runtime.link_is_watched(dom, link))
            .filter(|&link| dom.attr(link, "media").is_none_or(|media| MediaList::parse(media).matches_scaled(width, height, dom.scale_percent)))
            .filter_map(|link| wish(dom, link))
            .collect();
        self.late.preloads.asked.retain(|known| wishes.contains(known));
        for wish in wishes {
            if self.late.preloads.requested >= MAX_PRELOADS || self.late.preloads.asked.contains(&wish) {
                continue;
            }
            self.late.preloads.requested += 1;
            let serial = self.next_late();
            self.js_runtime.request_late(serial, wish.kind, &wish.href);
            self.late.preloads.asked.push(wish.clone());
            self.late.preloads.open.push((serial, wish));
        }
    }

    /// Returns false if the answer belongs to something else.
    pub(super) fn finish_preload(&mut self, serial: u32, reply: Option<&LateReply>) -> bool {
        let Some(at) = self.late.preloads.open.iter().position(|(id, _)| *id == serial) else { return false };
        let (_, wish) = self.late.preloads.open.swap_remove(at);
        self.js_runtime.queue_link_event(wish.link, &wish.href, "preload", reply.is_some());
        if let Some(reply) = reply.filter(|reply| wish.kind == Destination::Style && reply.is_style_sheet()) {
            let text = String::from_utf8_lossy(&reply.body);
            let mut sheet = css::parse_stylesheet(&css::rewrite_urls(&text, |url| reply.resolve(url)));
            // Those come with the sheet that the page loads for the link.
            sheet.imports.clear();
            let mut ready: Vec<Ready> = self.late.preloads.ready.iter().filter(|known| known.href != wish.href)
                .map(|known| Ready { href: known.href.clone(), sheet: known.sheet.clone() }).collect();
            ready.push(Ready { href: wish.href, sheet });
            self.late.preloads.ready = Arc::new(ready);
        }
        true
    }

    pub(crate) fn preloaded_sheets(&self) -> Arc<Vec<Ready>> {
        self.late.preloads.ready.clone()
    }

    pub(crate) fn set_preloaded_sheets(&mut self, sheets: Arc<Vec<Ready>>) {
        self.late.preloads.ready = sheets;
    }

    /// The preloaded sheet of a link whose own one has not arrived yet.
    pub(crate) fn preloaded_sheet(&self, dom: &Dom, link: usize) -> Option<(String, &Stylesheet)> {
        if self.late.preloads.ready.is_empty()
            || self.external_sheets.iter().any(|sheet| sheet.source_order.as_slice() == [link, usize::MAX])
        {
            return None;
        }
        let href = super::sheet_link(dom, link)?;
        let ready = self.late.preloads.ready.iter().find(|ready| ready.href == href)?;
        Some((href, &ready.sheet))
    }
}

fn wish(dom: &Dom, link: usize) -> Option<Wish> {
    if !dom.attr(link, "rel")?.split_ascii_whitespace().any(|word| word.eq_ignore_ascii_case("preload")) {
        return None;
    }
    // Links without a known kind load nothing.
    let kind = match dom.attr(link, "as")?.to_ascii_lowercase().as_str() {
        "style" => Destination::Style,
        "script" => Destination::Script,
        "image" => Destination::Image,
        "font" => Destination::Font,
        "fetch" => Destination::Page,
        _ => return None,
    };
    let href = dom.attr(link, "href").filter(|href| !href.trim().is_empty())?;
    dom.is_connected(link).then(|| Wish { link, href: String::from(href), kind })
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::js::{ScriptRequest, ScriptResponse};

    const PAGE: &str = "https://page.test/index.html";

    fn serve(request: &ScriptRequest) -> Option<ScriptResponse> {
        let found = matches!(request.url.as_str(), "https://page.test/a.css" | "https://page.test/b.css" | "https://page.test/c.js");
        Some(ScriptResponse { status: if found { 200 } else { 404 }, body: b"p{}".to_vec(), ..Default::default() })
    }

    #[test]
    fn preloads_tell_their_end_once() {
        let mut page = WebView::new_child_frame(300, 200);
        page.set_url(PAGE);
        page.set_html_dom_only("<link rel=preload as=style href=a.css onload=\"this.onload=null;this.rel='stylesheet';log.push('a')\"><p>x</p>");
        page.enable_html_clicks("");
        page.js_runtime().set_script_transport(PAGE, serve);
        page.execute_js(&[String::from(r#"
            window.log = [];
            function add(kind, href, more) {
                const link = document.createElement('link');
                link.rel = 'preload'; link.as = kind; link.href = href;
                Object.assign(link, more);
                link.onload = e => log.push(e.type + ' ' + href); link.onerror = e => log.push(e.type + ' ' + href);
                document.head.append(link);
            }
            add('style', 'b.css'); add('script', 'c.js'); add('image', 'none.png');
            add('nonsense', 'b.css?1'); add('style', 'b.css?2', { media: 'print' });
        "#)]);
        page.relayout();
        for _ in 0..8 {
            page.run_timers(16);
            page.take_late();
            page.relayout();
        }
        page.execute_js(&[String::from("console.log(log.sort().join())")]);
        assert_eq!(page.js_console().last().map(String::as_str), Some("a,error none.png,load b.css,load c.js"));
        assert!(!page.js_runtime().has_pending_js_work());
    }

    #[test]
    fn values_of_a_preloaded_sheet_count_at_once() {
        let mut page = WebView::new_child_frame(300, 200);
        page.set_url(PAGE);
        page.set_html_dom_only("<body><p>x</p></body>");
        page.js_runtime().set_script_transport(PAGE, |_| Some(ScriptResponse {
            status: 200, body: b"body{--icon:<svg/>;color:#010203}".to_vec(), ..Default::default()
        }));
        page.execute_js(&[String::from(r#"
            const link = document.createElement('link');
            link.rel = 'preload'; link.as = 'style'; link.href = 'a.css';
            const icon = () => getComputedStyle(document.body).getPropertyValue('--icon');
            link.onload = () => { link.onload = null; const before = icon(); link.rel = 'stylesheet'; console.log('[' + before + icon() + ']'); };
            document.head.append(link);
        "#)]);
        for _ in 0..8 {
            page.run_timers(16);
            page.take_late();
            page.relayout();
        }
        assert_eq!(page.js_console().last().map(String::as_str), Some("[<svg/>]"));
        assert_eq!(page.inline_sheets.len(), 1);
        // The sheet that the page loads for the link takes its place.
        let link = (0..page.dom().unwrap().nodes.len()).find(|&id| page.dom().unwrap().tag(id) == Some(Tag::Link)).unwrap();
        let mut sheet = css::parse_stylesheet("body{color:#040506}");
        sheet.source_order = alloc::vec![link, usize::MAX];
        page.add_parsed_stylesheet(sheet);
        page.relayout();
        assert_eq!((page.inline_sheets.len(), page.external_sheets.len()), (0, 1));
    }
}
