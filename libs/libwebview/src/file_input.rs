//! `<input type="file">`: what the page wants, and the files the user chose.
//! https://html.spec.whatwg.org/multipage/input.html#file-upload-state-(type=file)
//!
//! A click asks the host with [`DomMutation::ChooseFiles`]. The host shows
//! its dialog and answers with [`WebView::choose_files`].

use alloc::{string::String, vec::Vec};

use crate::dom::{Dom, NodeId, Tag};
use crate::js::{self, DomMutation};
use crate::WebView;
use libjs::JsValue;

/// What the page asks the user for.
#[derive(Debug, PartialEq)]
pub struct FileWish {
    pub many: bool,
    /// Extensions without the dot, separated by commas. Empty for all files.
    pub kinds: String,
}

pub struct ChosenFile {
    pub name: String,
    pub data: Vec<u8>,
    /// Milliseconds since 1970, if known.
    pub modified: Option<f64>,
}

/// Media types and the extensions of their files.
const TYPES: &[(&str, &str)] = &[
    ("image/png", "png"), ("image/jpeg", "jpg,jpeg"), ("image/gif", "gif"), ("image/webp", "webp"),
    ("image/bmp", "bmp"), ("image/svg+xml", "svg"), ("image/x-icon", "ico"), ("image/avif", "avif"),
    ("image/tiff", "tif,tiff"), ("image/heic", "heic"),
    ("audio/mpeg", "mp3"), ("audio/wav", "wav"), ("audio/ogg", "ogg"), ("audio/flac", "flac"), ("audio/mp4", "m4a"),
    ("video/mp4", "mp4"), ("video/webm", "webm"), ("video/quicktime", "mov"), ("video/x-matroska", "mkv"),
    ("text/plain", "txt,log"), ("text/html", "html,htm"), ("text/css", "css"), ("text/csv", "csv"),
    ("text/markdown", "md"), ("text/xml", "xml"), ("text/javascript", "js"), ("text/calendar", "ics"),
    ("application/json", "json"), ("application/pdf", "pdf"), ("application/zip", "zip"),
    ("application/gzip", "gz"), ("application/x-tar", "tar"), ("application/rtf", "rtf"),
    ("application/msword", "doc"), ("application/vnd.ms-excel", "xls"), ("application/vnd.ms-powerpoint", "ppt"),
    ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", "docx"),
    ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "xlsx"),
    ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "pptx"),
    ("application/vnd.oasis.opendocument.text", "odt"), ("application/vnd.oasis.opendocument.spreadsheet", "ods"),
];

/// The type of a file by its name, empty if unknown.
fn media_type(name: &str) -> &'static str {
    let Some((_, end)) = name.rsplit_once('.') else { return "" };
    TYPES.iter().find(|(_, ends)| ends.split(',').any(|known| known.eq_ignore_ascii_case(end))).map_or("", |(kind, _)| kind)
}

/// Extensions for an `accept` attribute. One entry we cannot translate lifts
/// the limit, the user must be able to choose what the page would take.
fn kinds(accept: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for entry in accept.split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
        let entry = entry.to_ascii_lowercase();
        let before = out.len();
        if let Some(end) = entry.strip_prefix('.') {
            out.push(end.into());
        } else {
            let group = entry.strip_suffix('*').filter(|group| group.len() > 1 && group.ends_with('/'));
            for (kind, ends) in TYPES {
                if *kind == entry || group.is_some_and(|group| kind.starts_with(group)) {
                    out.extend(ends.split(',').map(String::from));
                }
            }
        }
        if out.len() == before {
            return String::new();
        }
    }
    out.sort();
    out.dedup();
    out.join(",")
}

pub(crate) fn is_file_input(dom: &Dom, id: NodeId) -> bool {
    dom.tag(id) == Some(Tag::Input) && dom.attr(id, "type").is_some_and(|kind| kind.trim().eq_ignore_ascii_case("file"))
}

impl WebView {
    /// What this element asks for. `None` if it takes no files.
    pub fn file_wish(&self, node: NodeId) -> Option<FileWish> {
        let dom = self.dom()?;
        dom.nodes.get(node)?;
        if !is_file_input(dom, node) || dom.attr(node, "disabled").is_some() {
            return None;
        }
        Some(FileWish {
            many: dom.attr(node, "multiple").is_some(),
            kinds: kinds(dom.attr(node, "accept").unwrap_or("")),
        })
    }

    /// The default action of a click: a file field, or the label of one, asks
    /// for files. Says whether it did.
    pub(crate) fn click_wants_files(&mut self, clicked: NodeId) -> bool {
        let Some(field) = self.control_for(clicked).filter(|&id| self.file_wish(id).is_some()) else { return false };
        // The click on a label becomes one on its field.
        if field != clicked && !self.dispatch_dom_event_and_apply(field, "click", &js::EventData::None) {
            return true;
        }
        self.js_runtime.mutations.push(DomMutation::ChooseFiles { node_id: field });
        true
    }

    /// The user chose files for this element. The page hears of it.
    pub fn choose_files(&mut self, node: NodeId, files: Vec<ChosenFile>) {
        if files.is_empty() || self.file_wish(node).is_none() {
            return;
        }
        let Some(element) = self.frame_element(node) else { return };
        let Some(dom) = self.dom_val.take() else { return };
        self.js_runtime.prepare_window(&dom, &self.current_url);
        self.js_runtime.run_with_dom(&dom, |engine| {
            js::form_data::set_files(engine.vm(), &element, files.into_iter()
                .map(|file| (media_type(&file.name), file)).collect());
            JsValue::Undefined
        });
        self.dom_val = Some(dom);
        for event in ["input", "change"] {
            self.dispatch_dom_event_and_apply(node, event, &js::EventData::None);
        }
    }

    /// Body and content type of a form that is sent as `multipart/form-data`.
    pub fn multipart_form(&mut self, submitter: NodeId) -> (Vec<u8>, String) {
        let mut entries = Vec::new();
        for (name, value, field) in self.form_entries(submitter) {
            let Some(field) = field.and_then(|field| self.frame_element(field)) else {
                entries.push((name, JsValue::String(value.into())));
                continue;
            };
            let Some(dom) = self.dom_val.take() else { break };
            self.js_runtime.run_with_dom(&dom, |engine| {
                let files = js::form_data::files_of(engine.vm(), &field);
                entries.extend(files.into_iter().map(|file| (name.clone(), file)));
                JsValue::Undefined
            });
            self.dom_val = Some(dom);
        }
        js::form_data::encode(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, vec};

    fn page(html: &str) -> WebView {
        let mut page = WebView::new_headless(400, 300);
        page.set_url("https://site.test/");
        page.set_html_no_js(html);
        page.execute_js(&["globalThis.log = [];".into()]);
        page
    }

    fn node(page: &WebView, selector: &str) -> NodeId {
        js::selector::find_first(page.dom().unwrap(), selector).unwrap()
    }

    fn eval(page: &mut WebView, source: &str) -> String {
        page.execute_js(&[format!("console.log({source})")]);
        page.js_console().last().cloned().unwrap_or_default()
    }

    fn asked(page: &mut WebView) -> Vec<NodeId> {
        page.js_runtime().take_mutations().into_iter().filter_map(|change| match change {
            DomMutation::ChooseFiles { node_id } => Some(node_id),
            _ => None,
        }).collect()
    }

    fn text(name: &str, data: &str) -> ChosenFile {
        ChosenFile { name: name.into(), data: data.as_bytes().into(), modified: Some(5.0) }
    }

    #[test]
    fn accept_becomes_extensions() {
        for (accept, expected) in [
            ("", ""),
            (".PDF, .docx", "docx,pdf"),
            ("image/jpeg,.png", "jpeg,jpg,png"),
            ("text/csv", "csv"),
            ("application/x-unknown,.txt", ""),
            ("*/*", ""),
        ] {
            assert_eq!(kinds(accept), expected, "{accept}");
        }
        assert!(kinds("image/*").contains("webp") && !kinds("image/*").contains("mp4"));
    }

    #[test]
    fn fields_labels_and_scripts_ask_for_files() {
        let mut page = page("<input id=a type=file multiple accept=.txt><label for=b>Pick</label>
            <input id=b type=file style='display:none'><input id=c type=file disabled><button>x</button>");
        let (a, b, c) = (node(&page, "#a"), node(&page, "#b"), node(&page, "#c"));
        assert_eq!(page.file_wish(a), Some(FileWish { many: true, kinds: "txt".into() }));
        for (clicked, field) in [(a, Some(a)), (node(&page, "label"), Some(b)), (c, None), (node(&page, "button"), None)] {
            page.dispatch_click(Some(clicked), 0, 0, 0);
            assert_eq!(asked(&mut page), field.into_iter().collect::<Vec<_>>(), "{clicked}");
        }
        page.execute_js(&["document.querySelector('#b').click(); document.querySelector('#c').click()".into()]);
        assert_eq!(asked(&mut page), [b]);
        page.execute_js(&["for (const e of document.querySelectorAll('input')) e.addEventListener('click', e => e.preventDefault())".into()]);
        page.dispatch_click(Some(a), 0, 0, 0);
        let label = node(&page, "label");
        page.dispatch_click(Some(label), 0, 0, 0);
        page.execute_js(&["document.querySelector('#b').click()".into()]);
        assert!(asked(&mut page).is_empty());
    }

    #[test]
    fn the_page_gets_the_files_and_hears_of_them() {
        let mut page = page("<input type=file multiple>");
        page.execute_js(&["globalThis.i = document.querySelector('input');
            for (const n of ['input', 'change']) i.addEventListener(n, e => log.push(e.type + e.target.files.length));".into()]);
        assert_eq!(eval(&mut page, "i.files.length + ' ' + (i.value === '')"), "0 true");
        let field = node(&page, "input");
        page.choose_files(field, vec![text("a.txt", "one"), text("b.bin", "three")]);
        assert_eq!(eval(&mut page, "log.join() + ' ' + (i.files instanceof FileList)"), "input2,change2 true");
        assert_eq!(eval(&mut page, "[...i.files].map(f => [f.name, f.size, f.type, f.lastModified, f instanceof File]).join('|')"),
            "a.txt,3,text/plain,5,true|b.bin,5,,5,true");
        assert_eq!(eval(&mut page, "/a\\.txt$/.test(i.value)"), "true");
        assert_eq!(eval(&mut page, "(i.value = '', i.files.length)"), "0");
    }

    #[test]
    fn a_form_sends_its_files() {
        let mut page = page("<form method=post enctype=multipart/form-data><input type=hidden name=t value='ä'>
            <input name=gone value=there style='display:none'><input type=file name=f><input type=file name=none><button>x</button></form>");
        let field = node(&page, "[name=f]");
        page.choose_files(field, vec![text("a\"b.txt", "\u{1}data")]);
        let button = node(&page, "button");
        let (body, kind) = page.multipart_form(button);
        let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
        assert_eq!(String::from_utf8(body).unwrap(), format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"t\"\r\n\r\nä\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"gone\"\r\n\r\nthere\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a%22b.txt\"\r\nContent-Type: text/plain\r\n\r\n\u{1}data\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"none\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n\
             --{boundary}--\r\n"));
        assert_eq!(page.collect_form_data_for_node(button).iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("&"),
            "t=ä&gone=there&f=a\"b.txt&none=");
    }
}
