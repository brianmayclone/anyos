//! HTML for the `RichTextEditor`, the subset an email composer needs.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use super::rich_text_doc::*;
use super::rich_text_img::{b64_decode, b64_encode, decode_image, ImageData};

impl Doc {
    // ── HTML export ──────────────────────────────────────────────────

    /// Serialize as an HTML fragment (no `<html>`/`<body>`).
    pub fn to_html(&self, base_size: u16) -> String {
        self.to_html_ex(base_size, false)
    }

    /// Like `to_html`; `embed` writes images as `data:` URIs (otherwise `cid:`).
    pub fn to_html_ex(&self, base_size: u16, embed: bool) -> String {
        let mut out = String::new();
        let mut open_list: u8 = 0;
        let mut in_sig = false;
        for pi in 0..self.paras.len() {
            let p = self.paras[pi];
            let (s, e) = self.para_range(pi);
            if in_sig && !p.sig {
                if open_list != 0 {
                    out.push_str(if open_list == 1 { "</ul>\n" } else { "</ol>\n" });
                    open_list = 0;
                }
                out.push_str("</div>\n");
                in_sig = false;
            }
            if open_list != 0 && open_list != p.list {
                out.push_str(if open_list == 1 { "</ul>\n" } else { "</ol>\n" });
                open_list = 0;
            }
            if p.sig && !in_sig {
                out.push_str("<div class=\"anymail-signature\">\n");
                in_sig = true;
            }
            for _ in 0..p.quote {
                out.push_str(
                    "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:2px solid #cccccc;padding-left:1ex\">",
                );
            }
            let mut css = String::new();
            if p.align == 1 {
                css.push_str("text-align:center;");
            } else if p.align == 2 {
                css.push_str("text-align:right;");
            } else if p.align == 3 {
                css.push_str("text-align:justify;");
            }
            let left = p.indent as i32 * 24 + if p.list == 0 { p.left / 15 } else { 0 };
            if left > 0 {
                css.push_str(&format!("margin-left:{}px;", left));
            }
            let style_attr = if css.is_empty() {
                String::new()
            } else {
                format!(" style=\"{}\"", css)
            };
            if p.list != 0 {
                if open_list == 0 {
                    out.push_str(["<ul>", "<ol>", "<ol type=\"a\">", "<ol type=\"A\">", "<ol type=\"i\">", "<ol type=\"I\">"][p.list as usize - 1]);
                    open_list = p.list;
                }
                out.push_str(&format!("<li{}>", style_attr));
            } else {
                out.push_str(&format!("<div{}>", style_attr));
            }
            if s == e {
                if p.list == 0 {
                    out.push_str("<br>");
                }
            } else {
                self.html_runs(s, e, base_size, embed, &mut out);
            }
            out.push_str(if p.list != 0 { "</li>" } else { "</div>" });
            for _ in 0..p.quote {
                out.push_str("</blockquote>");
            }
            out.push('\n');
        }
        if open_list != 0 {
            out.push_str(if open_list == 1 { "</ul>\n" } else { "</ol>\n" });
        }
        if in_sig {
            out.push_str("</div>\n");
        }
        out
    }

    fn html_runs(&self, s: usize, e: usize, base_size: u16, embed: bool, out: &mut String) {
        let mut i = s;
        while i < e {
            let st = self.styles[i];
            let mut j = i + 1;
            while j < e && self.styles[j] == st {
                j += 1;
            }
            let mut css = String::new();
            if st.color != 0 {
                css.push_str(&format!("color:#{:06x};", st.color & 0xFF_FFFF));
            }
            if st.back != 0 {
                css.push_str(&format!("background-color:#{:06x};", st.back & 0xFF_FFFF));
            }
            if st.half_points != 0 {
                css.push_str(&format!("font-size:{}.{}pt;", st.half_points / 2, st.half_points % 2 * 5));
            } else if st.size != 0 && st.size as u16 != base_size {
                css.push_str(&format!("font-size:{}px;", st.size));
            }
            if st.font == FONT_MONO {
                css.push_str("font-family:'Courier New',monospace;");
            } else if st.font >= FONT_NAMED {
                let mut name = String::new();
                html_escape(self.font_name(st.font), &mut name, true);
                css.push_str(&format!("font-family:'{}';", name.replace(['\'', ';'], "")));
            }
            let mut closers: Vec<&str> = Vec::new();
            if st.link != 0 {
                out.push_str("<a href=\"");
                html_escape(self.link_url(st.link), out, true);
                out.push_str("\">");
                closers.push("</a>");
            }
            if !css.is_empty() {
                out.push_str(&format!("<span style=\"{}\">", css));
                closers.push("</span>");
            }
            if st.flags & F_BOLD != 0 {
                out.push_str("<b>");
                closers.push("</b>");
            }
            if st.flags & F_ITALIC != 0 {
                out.push_str("<i>");
                closers.push("</i>");
            }
            if st.flags & F_UNDER != 0 {
                out.push_str("<u>");
                closers.push("</u>");
            }
            if st.flags & F_STRIKE != 0 {
                out.push_str("<s>");
                closers.push("</s>");
            }
            if st.flags & F_SUPER != 0 {
                out.push_str("<sup>");
                closers.push("</sup>");
            } else if st.flags & F_SUB != 0 {
                out.push_str("<sub>");
                closers.push("</sub>");
            }
            for k in i..j {
                let c = self.chars[k];
                if c == OBJ_CHAR {
                    if let Some(img) = self.image(st.image) {
                        out.push_str("<img src=\"");
                        if embed {
                            out.push_str("data:");
                            out.push_str(&img.mime);
                            out.push_str(";base64,");
                            out.push_str(&b64_encode(&img.data));
                        } else {
                            out.push_str("cid:");
                            out.push_str(&img.cid);
                        }
                        out.push_str(&format!(
                            "\" width=\"{}\" height=\"{}\" alt=\"\">",
                            img.dw, img.dh
                        ));
                    } else if let Some(object) = self.object(st.object) {
                        html_escape(&object.label, out, false);
                    }
                } else if c == LINE_BREAK {
                    out.push_str("<br>");
                } else if c == '\t' {
                    out.push_str("&nbsp;&nbsp;&nbsp; ");
                } else if c == ' ' {
                    let prev_space = k > s && self.chars[k - 1] == ' ';
                    let next_none = k + 1 >= e;
                    if k == s || prev_space || next_none {
                        out.push_str("&nbsp;");
                    } else {
                        out.push(' ');
                    }
                } else {
                    let mut tmp = [0u8; 4];
                    html_escape(c.encode_utf8(&mut tmp), out, false);
                }
            }
            while let Some(c) = closers.pop() {
                out.push_str(c);
            }
            i = j;
        }
    }

    // ── HTML import ──────────────────────────────────────────────────

    /// Replace the document with the contents of an HTML fragment/document.
    pub fn set_html(&mut self, html: &str) {
        self.clear();
        let mut im = Importer::new();
        im.run(self, html);
        im.finish(self);
    }
}

fn html_escape(s: &str, out: &mut String, attr: bool) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

// ── Importer ─────────────────────────────────────────────────────────

struct Frame {
    tag: String,
    saved: Style,
    saved_align: u8,
    saved_quote: u8,
    saved_pre: bool,
    saved_sig: bool,
}

struct Importer {
    style: Style,
    align: u8,
    quote: u8,
    pre: bool,
    list_stack: Vec<u8>,
    frames: Vec<Frame>,
    /// Paragraph has received content (or was explicitly opened).
    started: bool,
    last_space: bool,
    skip_depth: usize,
    skip_tag: String,
    pending_li: u8,
    in_sig: bool,
}

impl Importer {
    fn new() -> Self {
        Importer {
            style: Style::DEFAULT,
            align: 0,
            quote: 0,
            pre: false,
            list_stack: Vec::new(),
            frames: Vec::new(),
            started: false,
            last_space: true,
            skip_depth: 0,
            skip_tag: String::new(),
            pending_li: 0,
            in_sig: false,
        }
    }

    fn para_attr(&self) -> Para {
        Para {
            align: self.align,
            list: self.pending_li,
            quote: self.quote.min(6),
            indent: if self.pending_li != 0 {
                (self.list_stack.len().saturating_sub(1)).min(5) as u8
            } else {
                0
            },
            sig: self.in_sig,
            ..Para::DEFAULT
        }
    }

    fn ensure_started(&mut self, doc: &mut Doc) {
        if !self.started {
            self.started = true;
            self.last_space = true;
            let p = self.para_attr();
            doc.set_last_para(p);
        }
    }

    /// End the current paragraph if it has content.
    fn block_break(&mut self, doc: &mut Doc) {
        if self.started {
            doc.end_para(Style::DEFAULT);
            self.started = false;
            self.last_space = true;
        }
    }

    fn text(&mut self, doc: &mut Doc, s: &str) {
        for ch in s.chars() {
            if self.pre {
                self.ensure_started(doc);
                if ch == '\n' {
                    doc.end_para(self.style);
                    let p = self.para_attr();
                    doc.set_last_para(p);
                } else if ch != '\r' && ch != OBJ_CHAR {
                    doc.push(if ch == '\t' { ' ' } else { ch }, self.style);
                }
                continue;
            }
            if ch.is_whitespace() && ch != '\u{a0}' {
                if self.last_space {
                    continue;
                }
                self.ensure_started(doc);
                doc.push(' ', self.style);
                self.last_space = true;
            } else if ch == '\u{200b}' || ch == '\u{feff}' || ch == OBJ_CHAR {
                continue;
            } else {
                self.ensure_started(doc);
                doc.push(if ch == '\u{a0}' { ' ' } else { ch }, self.style);
                self.last_space = ch == '\u{a0}';
            }
        }
    }

    fn open(&mut self, doc: &mut Doc, name: &str, attrs: &str, self_close: bool) {
        let saved = Frame {
            tag: String::from(name),
            saved: self.style,
            saved_align: self.align,
            saved_quote: self.quote,
            saved_pre: self.pre,
            saved_sig: self.in_sig,
        };
        let mut push_frame = !self_close;
        match name {
            "script" | "style" | "head" | "title" | "template" => {
                if !self_close {
                    self.skip_depth = 1;
                    self.skip_tag = String::from(name);
                }
                return;
            }
            "br" => {
                self.ensure_started(doc);
                doc.end_para(self.style);
                self.started = false;
                self.last_space = true;
                push_frame = false;
            }
            "hr" => {
                self.block_break(doc);
                self.ensure_started(doc);
                for _ in 0..24 {
                    doc.push('\u{2500}', Style::DEFAULT);
                }
                self.block_break(doc);
                push_frame = false;
            }
            "img" => {
                let src = attr_value(attrs, "src").unwrap_or_default();
                let img = if let Some(rest) = src.strip_prefix("data:") {
                    rest.split_once(',').and_then(|(meta, body)| {
                        if meta.contains("base64") {
                            b64_decode(body).and_then(|d| decode_image(d, None))
                        } else {
                            None
                        }
                    }).map(Rc::new)
                } else if let Some(cid) = src.strip_prefix("cid:") {
                    let cid = cid.trim().trim_start_matches('<').trim_end_matches('>');
                    doc.resources.iter().find(|r| r.cid == cid).cloned()
                } else {
                    None
                };
                match img {
                    Some(img) => {
                        let id = doc.import_image(&img);
                        if id != 0 {
                            self.ensure_started(doc);
                            doc.push(OBJ_CHAR, Style { image: id, ..self.style });
                            self.last_space = false;
                        }
                    }
                    None => {
                        let alt = attr_value(attrs, "alt").unwrap_or_default();
                        if !alt.is_empty() {
                            self.text(doc, &format!("[{}]", alt));
                        }
                    }
                }
                push_frame = false;
            }
            "b" | "strong" => self.style.flags |= F_BOLD,
            "i" | "em" | "cite" | "dfn" | "var" => self.style.flags |= F_ITALIC,
            "u" | "ins" => self.style.flags |= F_UNDER,
            "s" | "strike" | "del" => self.style.flags |= F_STRIKE,
            "sup" => self.style.flags = self.style.flags & !F_SUB | F_SUPER,
            "sub" => self.style.flags = self.style.flags & !F_SUPER | F_SUB,
            "code" | "tt" | "kbd" | "samp" => self.style.font = FONT_MONO,
            "pre" => {
                self.block_break(doc);
                self.pre = true;
                self.style.font = FONT_MONO;
            }
            "a" => {
                if let Some(h) = attr_value(attrs, "href") {
                    if !h.is_empty() && !h.starts_with('#') {
                        self.style.link = doc.link_id(&h);
                    }
                }
            }
            "font" => {
                if let Some(c) = attr_value(attrs, "color").and_then(|v| parse_color(&v)) {
                    self.style.color = c;
                }
                if let Some(f) = attr_value(attrs, "face") {
                    if is_mono_family(&f) {
                        self.style.font = FONT_MONO;
                    }
                }
                if let Some(sz) = attr_value(attrs, "size") {
                    let px = match sz.trim() {
                        "1" => 10,
                        "2" => 13,
                        "3" => 0,
                        "4" => 18,
                        "5" => 24,
                        "6" => 32,
                        "7" => 48,
                        _ => 0,
                    };
                    self.style.size = px;
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.block_break(doc);
                self.style.flags |= F_BOLD;
                self.style.size = match name {
                    "h1" => 28,
                    "h2" => 22,
                    "h3" => 18,
                    _ => 0,
                };
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "tr" | "table"
            | "tbody" | "thead" | "address" | "form" | "main" | "nav" | "aside" | "dl" | "dt"
            | "dd" | "figure" | "figcaption" | "center" | "fieldset" => {
                self.block_break(doc);
                if name == "center" {
                    self.align = 1;
                }
                if name == "dd" {
                    // rendered as a plain paragraph
                }
            }
            "td" | "th" => {
                if self.started && !self.last_space {
                    self.text(doc, " ");
                }
            }
            "blockquote" => {
                self.block_break(doc);
                self.quote = self.quote.saturating_add(1);
            }
            "ul" | "ol" => {
                self.block_break(doc);
                self.list_stack.push(match attr_value(attrs, "type").as_deref() {
                    _ if name == "ul" => 1,
                    Some("a") => 3,
                    Some("A") => 4,
                    Some("i") => 5,
                    Some("I") => 6,
                    _ => 2,
                });
            }
            "li" => {
                self.block_break(doc);
                self.pending_li = *self.list_stack.last().unwrap_or(&1);
                self.ensure_started(doc);
                push_frame = !self_close;
            }
            _ => {}
        }
        // Generic inline style / alignment attributes.
        if let Some(style) = attr_value(attrs, "style") {
            self.apply_css(&style);
        }
        if let Some(a) = attr_value(attrs, "align") {
            self.align = align_value(&a).unwrap_or(self.align);
        }
        if let Some(c) = attr_value(attrs, "class") {
            if c.contains("anymail-signature") || c.contains("moz-signature") {
                self.block_break(doc);
                self.in_sig = true;
            }
        }
        if push_frame {
            self.frames.push(saved);
        }
    }

    fn apply_css(&mut self, css: &str) {
        for decl in css.split(';') {
            let mut kv = decl.splitn(2, ':');
            let key = kv.next().unwrap_or("").trim().to_ascii_lowercase();
            let val = kv.next().unwrap_or("").trim();
            let low = val.to_ascii_lowercase();
            match key.as_str() {
                "color" => {
                    if let Some(c) = parse_color(&low) {
                        self.style.color = c;
                    }
                }
                "background-color" | "background" => {
                    if let Some(c) = parse_color(&low) {
                        self.style.back = c;
                    }
                }
                "font-weight" => {
                    let bold = low == "bold"
                        || low == "bolder"
                        || low.parse::<u32>().map(|n| n >= 600).unwrap_or(false);
                    if bold {
                        self.style.flags |= F_BOLD;
                    } else if low == "normal" {
                        self.style.flags &= !F_BOLD;
                    }
                }
                "font-style" => {
                    if low == "italic" || low == "oblique" {
                        self.style.flags |= F_ITALIC;
                    } else if low == "normal" {
                        self.style.flags &= !F_ITALIC;
                    }
                }
                "text-decoration" | "text-decoration-line" => {
                    if low.contains("underline") {
                        self.style.flags |= F_UNDER;
                    }
                    if low.contains("line-through") {
                        self.style.flags |= F_STRIKE;
                    }
                }
                "font-family" => {
                    if is_mono_family(&low) {
                        self.style.font = FONT_MONO;
                    }
                }
                "font-size" => {
                    if let Some(px) = parse_size_px(&low) {
                        self.style.size = px;
                        self.style.half_points = 0;
                    }
                }
                "text-align" => {
                    if let Some(a) = align_value(&low) {
                        self.align = a;
                    }
                }
                _ => {}
            }
        }
    }

    fn close(&mut self, doc: &mut Doc, name: &str) {
        if matches!(name, "br" | "hr" | "img") {
            return;
        }
        // Find the matching frame (tolerate unbalanced markup).
        let pos = match self.frames.iter().rposition(|f| f.tag == name) {
            Some(p) => p,
            None => return,
        };
        while self.frames.len() > pos {
            let f = self.frames.pop().unwrap();
            if f.tag == name {
                self.restore(doc, &f);
                break;
            }
            self.restore(doc, &f);
        }
    }

    fn restore(&mut self, doc: &mut Doc, f: &Frame) {
        match f.tag.as_str() {
            "p" | "div" | "section" | "article" | "header" | "footer" | "tr" | "table"
            | "tbody" | "thead" | "address" | "form" | "main" | "nav" | "aside" | "dl" | "dt"
            | "dd" | "figure" | "figcaption" | "center" | "fieldset" | "h1" | "h2" | "h3"
            | "h4" | "h5" | "h6" | "pre" | "blockquote" => self.block_break(doc),
            "li" => {
                self.block_break(doc);
                self.pending_li = 0;
            }
            "ul" | "ol" => {
                self.block_break(doc);
                self.list_stack.pop();
                if self.list_stack.is_empty() {
                    self.pending_li = 0;
                }
            }
            _ => {}
        }
        self.style = f.saved;
        self.align = f.saved_align;
        self.quote = f.saved_quote;
        self.pre = f.saved_pre;
        if self.in_sig && !f.saved_sig {
            self.block_break(doc);
        }
        self.in_sig = f.saved_sig;
    }

    fn run(&mut self, doc: &mut Doc, html: &str) {
        let b = html.as_bytes();
        let mut i = 0usize;
        let mut text = String::new();
        while i < b.len() {
            if b[i] != b'<' {
                let start = i;
                while i < b.len() && b[i] != b'<' {
                    i += 1;
                }
                if self.skip_depth == 0 {
                    text.clear();
                    decode_entities(&html[start..i], &mut text);
                    let t = core::mem::take(&mut text);
                    self.text(doc, &t);
                    text = t;
                }
                continue;
            }
            // Tag, comment or doctype.
            if html[i..].starts_with("<!--") {
                match html[i + 4..].find("-->") {
                    Some(p) => i = i + 4 + p + 3,
                    None => break,
                }
                continue;
            }
            let end = match find_tag_end(b, i) {
                Some(e) => e,
                None => break,
            };
            let inner = &html[i + 1..end];
            i = end + 1;
            if inner.starts_with('!') || inner.starts_with('?') {
                continue;
            }
            let (closing, inner) = match inner.strip_prefix('/') {
                Some(r) => (true, r),
                None => (false, inner),
            };
            let self_close = inner.ends_with('/');
            let inner = inner.trim_end_matches('/');
            let name_end = inner
                .find(|c: char| c.is_whitespace())
                .unwrap_or(inner.len());
            let name = inner[..name_end].to_ascii_lowercase();
            let attrs = &inner[name_end..];
            if self.skip_depth > 0 {
                if closing && name == self.skip_tag {
                    self.skip_depth = 0;
                }
                continue;
            }
            if closing {
                self.close(doc, &name);
            } else {
                self.open(doc, &name, attrs, self_close);
            }
        }
    }

    fn finish(&mut self, doc: &mut Doc) {
        // A trailing empty paragraph created by block breaks is dropped.
        if !self.started && doc.paras.len() > 1 && doc.chars.last() == Some(&'\n') {
            doc.chars.pop();
            doc.styles.pop();
            doc.paras.pop();
        }
    }
}

fn find_tag_end(b: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut quote = 0u8;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn attr_value(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(p) = lower[from..].find(name) {
        let at = from + p;
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric()
            && lower.as_bytes()[at - 1] != b'-';
        let rest = &attrs[at + name.len()..];
        let rest_t = rest.trim_start();
        if before_ok && rest_t.starts_with('=') {
            let v = rest_t[1..].trim_start();
            let val = if let Some(q) = v.strip_prefix('"') {
                q.split('"').next().unwrap_or("")
            } else if let Some(q) = v.strip_prefix('\'') {
                q.split('\'').next().unwrap_or("")
            } else {
                v.split(|c: char| c.is_whitespace()).next().unwrap_or("")
            };
            let mut out = String::new();
            decode_entities(val, &mut out);
            return Some(out);
        }
        from = at + name.len();
    }
    None
}

fn align_value(s: &str) -> Option<u8> {
    match s.trim().to_ascii_lowercase().as_str() {
        "center" => Some(1),
        "right" | "end" => Some(2),
        "left" | "start" | "justify" => Some(0),
        _ => None,
    }
}

fn is_mono_family(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.contains("mono") || l.contains("courier") || l.contains("consolas")
}

fn parse_size_px(s: &str) -> Option<u8> {
    let s = s.trim();
    let px = if let Some(n) = s.strip_suffix("px") {
        n.trim().parse::<f32>().ok()?
    } else if let Some(n) = s.strip_suffix("pt") {
        n.trim().parse::<f32>().ok()? * 4.0 / 3.0
    } else {
        match s {
            "xx-small" => 9.0,
            "x-small" => 10.0,
            "small" => 12.0,
            "medium" => return None,
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            _ => return None,
        }
    };
    if px < 6.0 || px > 120.0 {
        return None;
    }
    Some(px as u8)
}

pub fn parse_color(s: &str) -> Option<u32> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let v = u32::from_str_radix(h, 16).ok()?;
        return match h.len() {
            6 => Some(0xFF00_0000 | v),
            3 => {
                let r = (v >> 8) & 0xF;
                let g = (v >> 4) & 0xF;
                let b = v & 0xF;
                Some(0xFF00_0000 | (r * 17) << 16 | (g * 17) << 8 | b * 17)
            }
            _ => None,
        };
    }
    if let Some(inner) = s.strip_prefix("rgb(").or_else(|| s.strip_prefix("rgba(")) {
        let inner = inner.trim_end_matches(')');
        let mut it = inner.split(|c| c == ',' || c == ' ' || c == '/').filter(|p| !p.is_empty());
        let r = it.next()?.trim().parse::<f32>().ok()? as u32;
        let g = it.next()?.trim().parse::<f32>().ok()? as u32;
        let b = it.next()?.trim().parse::<f32>().ok()? as u32;
        return Some(0xFF00_0000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255));
    }
    let rgb = match s {
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        "red" => 0xFF0000,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "gray" | "grey" => 0x808080,
        "silver" => 0xC0C0C0,
        "orange" => 0xFFA500,
        "yellow" => 0xFFFF00,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        "navy" => 0x000080,
        "teal" => 0x008080,
        "lime" => 0x00FF00,
        "aqua" | "cyan" => 0x00FFFF,
        "fuchsia" | "magenta" => 0xFF00FF,
        "olive" => 0x808000,
        _ => return None,
    };
    Some(0xFF00_0000 | rgb)
}

fn decode_entities(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut i = 0usize;
    let mut run_start = 0usize;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(semi) = s[i..].find(';') {
                if semi <= 10 {
                    let ent = &s[i + 1..i + semi];
                    let rep: Option<char> = if let Some(num) = ent.strip_prefix('#') {
                        let v = if let Some(h) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                            u32::from_str_radix(h, 16).ok()
                        } else {
                            num.parse::<u32>().ok()
                        };
                        v.and_then(char::from_u32)
                    } else {
                        match ent {
                            "amp" => Some('&'),
                            "lt" => Some('<'),
                            "gt" => Some('>'),
                            "quot" => Some('"'),
                            "apos" => Some('\''),
                            "nbsp" => Some('\u{a0}'),
                            "auml" => Some('ä'),
                            "Auml" => Some('Ä'),
                            "ouml" => Some('ö'),
                            "Ouml" => Some('Ö'),
                            "uuml" => Some('ü'),
                            "Uuml" => Some('Ü'),
                            "szlig" => Some('ß'),
                            "euro" => Some('€'),
                            "copy" => Some('©'),
                            "reg" => Some('®'),
                            "hellip" => Some('…'),
                            "ndash" => Some('–'),
                            "mdash" => Some('—'),
                            "laquo" => Some('«'),
                            "raquo" => Some('»'),
                            "bull" => Some('•'),
                            "eacute" => Some('é'),
                            "egrave" => Some('è'),
                            "agrave" => Some('à'),
                            "ccedil" => Some('ç'),
                            _ => None,
                        }
                    };
                    if let Some(c) = rep {
                        out.push_str(&s[run_start..i]);
                        out.push(c);
                        i += semi + 1;
                        run_start = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&s[run_start..]);
}
