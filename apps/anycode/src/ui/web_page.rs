// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Shows a page of an extension with the web engine of the system.
//!
//! The engine loads nothing by itself. Styles, fonts, pictures and scripts
//! come from here, and only from folders that the extension named.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::json::Value;
use libanyui_client as ui;
use libanyui_client::Widget;
use libwebview::dom::Tag;
use libwebview::inline_svg;
use libwebview::js::{EventData, ScriptEntry, ScriptMode};
use libwebview::{ControlInput, WebView};

use crate::logic::page_files;
use crate::logic::page_worker::{self, Job, Worker};

const PRELUDE: &str = include_str!("web_page.js");
const CONTROLS: &str = "body { margin: 0; padding: 0 20px; color: var(--vscode-foreground); \
    background-color: var(--anycode-page-background); font-family: var(--vscode-font-family); font-size: var(--vscode-font-size); } \
    a { color: var(--vscode-textLink-foreground); } img, video { max-width: 100%; } \
    code, pre { font-family: var(--vscode-editor-font-family); }";
/// Names of fonts that the system has under another name.
const PLAIN: &[&str] = &["sans-serif", "system-ui", "-apple-system", "segoe ui", "segoe wpc", "helvetica", "helvetica neue", "arial", "roboto", "ubuntu", "droid sans", "inter", "serif", "georgia"];
const FIXED: &[&str] = &["monospace", "consolas", "courier", "courier new", "menlo", "monaco", "sf mono", "fira code", "source code pro", "ubuntu mono", "jetbrains mono"];
/// Input waits while a script runs, but not without end.
const INPUTS: usize = 256;
const LARGEST_GRAPHIC: u32 = 2048;

/// What a click on a link asks for.
pub enum Wish {
    Link(String),
    Log(String),
    /// Steps of an editor are known to the extension.
    Undo { redo: bool },
}

enum Input {
    /// With the time and the layout the user saw: it may wait for the page.
    Pointer { at: (i32, i32, i32), down: Option<bool>, control: u32, time: u32, mark: i32 },
    Key(ui::KeyEvent, bool),
    Control(u32, usize, ControlInput),
    Click(u32),
    Wheel(i32, i32, i32),
    Leave,
}

pub struct WebPage {
    pub id: String,
    pub holder: ui::View,
    /// It edits a file.
    pub edits: bool,
    view: WebView,
    worker: Worker,
    /// A script has the document right now.
    busy: bool,
    /// Waits for the document.
    base_color: Option<u32>,
    loaded: bool,
    scripts: VecDeque<(Option<usize>, String)>,
    /// Scripts of the page have run, messages may come.
    started: bool,
    messages: VecDeque<String>,
    inputs: VecDeque<Input>,
    font_ids: Vec<u32>,
    links: Vec<(usize, String)>,
    pictures: Vec<String>,
    drawings: Vec<(usize, u64)>,
    /// The document has changed, new resources may be needed.
    look: bool,
    size: (u32, u32),
    scroll: i32,
    paint: bool,
    clock: u32,
    /// The page was told that it is complete.
    complete: bool,
    wishes: Vec<Wish>,
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Text for a script, quoted.
/// What a page gets from us: the colours and plain controls.
/// What a page shows where it has no background of its own.
fn background(colors: &[(String, String)]) -> u32 {
    let text = colors.iter().find(|(n, _)| n == "--anycode-page-background").map_or("", |(_, v)| v.as_str());
    let rgb = text.strip_prefix('#').and_then(|t| t.get(..6)).and_then(|t| u32::from_str_radix(t, 16).ok());
    rgb.map_or(ui::theme::colors().editor_bg, |c| 0xFF00_0000 | c)
}

fn declarations(colors: &[(String, String)]) -> String {
    colors.iter().map(|(name, value)| format!("{name}:{value};")).collect()
}

/// The letter in the layout of the user.
fn letter(key: &ui::KeyEvent) -> char {
    char::from_u32(key.char_code).unwrap_or_default().to_ascii_uppercase()
}

fn quoted(text: &str) -> String {
    Value::from(text).to_json_string().replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn decode_picture(data: &[u8]) -> Option<(Vec<u32>, u32, u32)> {
    let info = libimage_client::probe(data)?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w as u64 * h as u64 > 16_000_000 {
        return None;
    }
    let mut pixels = alloc::vec![0u32; (w * h) as usize];
    let mut scratch = alloc::vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(data, &mut pixels, &mut scratch).ok()?;
    Some((pixels, w, h))
}

fn decode_graphic(data: &[u8], target: Option<(u32, u32)>) -> Option<(Vec<u32>, u32, u32)> {
    let (w, h) = target.or_else(|| libsvg_client::probe(data).map(|(w, h)| (w as u32, h as u32))).unwrap_or((256, 256));
    let (w, h) = (w.clamp(1, LARGEST_GRAPHIC), h.clamp(1, LARGEST_GRAPHIC));
    // The renderer does not smooth edges. Draw larger and scale down.
    let times = if w.max(h) <= 256 { 3 } else if w.max(h) <= 768 { 2 } else { 1 };
    let mut large = alloc::vec![0u32; (w * h * times * times) as usize];
    if !libsvg_client::render_to_size(data, &mut large, w * times, h * times, 0) {
        return None;
    }
    if times == 1 {
        return Some((large, w, h));
    }
    let mut pixels = alloc::vec![0u32; (w * h) as usize];
    libimage_client::scale_image(&large, w * times, h * times, &mut pixels, w, h, libimage_client::MODE_SCALE)
        .then_some((pixels, w, h))
}

fn is_graphic(kind: &str, data: &[u8]) -> bool {
    kind.contains("svg") || data.trim_ascii_start().starts_with(b"<")
}

fn key_data(event: ui::KeyEvent) -> Option<EventData> {
    let named = match event.keycode {
        ui::KEY_ENTER => ("Enter", "Enter", 13, 13),
        ui::KEY_BACKSPACE => ("Backspace", "Backspace", 8, 0),
        ui::KEY_TAB => ("Tab", "Tab", 9, 0),
        ui::KEY_ESCAPE => ("Escape", "Escape", 27, 0),
        ui::KEY_SPACE => (" ", "Space", 32, 32),
        ui::KEY_LEFT => ("ArrowLeft", "ArrowLeft", 37, 0),
        ui::KEY_UP => ("ArrowUp", "ArrowUp", 38, 0),
        ui::KEY_RIGHT => ("ArrowRight", "ArrowRight", 39, 0),
        ui::KEY_DOWN => ("ArrowDown", "ArrowDown", 40, 0),
        ui::KEY_HOME => ("Home", "Home", 36, 0),
        ui::KEY_END => ("End", "End", 35, 0),
        ui::KEY_PAGE_UP => ("PageUp", "PageUp", 33, 0),
        ui::KEY_PAGE_DOWN => ("PageDown", "PageDown", 34, 0),
        ui::KEY_DELETE => ("Delete", "Delete", 46, 0),
        _ => ("", "", 0, 0),
    };
    let (key, code, key_code, char_code) = if named.0.is_empty() {
        let c = char::from_u32(event.char_code).filter(|c| !c.is_control())?;
        let upper = c.to_ascii_uppercase();
        let code = match upper {
            'A'..='Z' => format!("Key{upper}"),
            '0'..='9' => format!("Digit{upper}"),
            _ => String::new(),
        };
        (c.to_string(), code, upper as u32, event.char_code)
    } else {
        (String::from(named.0), String::from(named.1), named.2, named.3)
    };
    Some(EventData::Keyboard {
        key,
        code,
        key_code,
        which: key_code,
        char_code,
        ctrl_key: event.ctrl(),
        shift_key: event.shift(),
        alt_key: event.alt(),
        meta_key: false,
        repeat: false,
        is_composing: false,
    })
}

extern "C" fn on_event(control: u32, event: u32, page: u64) {
    if let Some(page) = crate::logic::webviews::by_number(page as u32) {
        page.event(control, event);
    }
}

extern "C" fn on_form(control: u32, event: u32, page: u64) {
    if let Some(page) = crate::logic::webviews::by_number(page as u32) {
        page.form_event(control, event);
    }
}

impl WebPage {
    pub fn new(id: &str, number: u32) -> Box<Self> {
        let holder = ui::View::new();
        holder.set_dock(ui::DOCK_FILL);
        let mut view = WebView::new(600, 400);
        view.set_link_callback(on_event, number as u64);
        view.set_submit_callback(on_form, number as u64);
        view.scroll_view().set_dock(ui::DOCK_FILL);
        view.scroll_view().set_visible(false);
        view.scroll_view().on_scroll(move |_| crate::logic::webviews::scrolled(number));
        holder.add(view.scroll_view());
        for family in PLAIN {
            view.register_system_font(family, 0);
            view.register_system_font_with_style(family, 700, false, 1);
            view.register_system_font_with_style(family, 400, true, 3);
        }
        for family in FIXED {
            view.register_system_font(family, 4);
        }
        Box::new(Self {
            id: String::from(id),
            holder,
            view,
            worker: Worker::new(id),
            busy: false,
            base_color: None,
            loaded: false,
            scripts: VecDeque::new(),
            started: false,
            messages: VecDeque::new(),
            inputs: VecDeque::new(),
            font_ids: Vec::new(),
            edits: false,
            links: Vec::new(),
            pictures: Vec::new(),
            drawings: Vec::new(),
            look: false,
            size: (0, 0),
            scroll: 0,
            paint: false,
            clock: anyos_std::sys::uptime_ms(),
            complete: false,
            wishes: Vec::new(),
        })
    }

    pub fn wishes(&mut self) -> Vec<Wish> {
        core::mem::take(&mut self.wishes)
    }

    fn address(&self) -> String {
        format!("https://{}.invalid/", self.id)
    }

    /// Where relative links of the document start: its `<base>`, if it has one.
    fn base(&self) -> String {
        let own = self.address();
        let Some(dom) = self.view.dom() else { return own };
        let link = (0..dom.nodes.len())
            .filter(|&id| dom.tag(id) == Some(Tag::Base) && dom.nodes[id].parent.is_some())
            .find_map(|id| dom.attr(id, "href"));
        link.map_or(own.clone(), |link| page_files::resolve(&own, link))
    }

    /// Shows new text. Scripts of the old text end.
    pub fn load(&mut self, html: &str, scripts: bool, colors: &[(String, String)], state: &str) {
        if self.busy {
            // The running script keeps the old document and goes with it.
            self.worker = Worker::new(&self.id);
            self.busy = false;
        }
        self.view.navigate_clear();
        self.view.clear_stylesheets();
        for id in self.font_ids.drain(..) {
            libfont_client::unload(id);
        }
        self.scripts.clear();
        self.messages.clear();
        self.inputs.clear();
        self.links.clear();
        self.pictures.clear();
        self.drawings.clear();
        self.complete = false;
        self.started = false;
        let address = self.address();
        let light = ui::theme::is_light();
        libwebview::set_preferred_color_scheme(!light);
        self.view.set_url(&address);
        self.view.set_base_background(background(colors));
        let colors = declarations(colors);
        self.view.add_stylesheet(&format!(":root{{{colors}}}{CONTROLS}"));
        self.view.set_html_dom_only(html);
        let runtime = self.view.js_runtime();
        runtime.own_document_realm();
        runtime.set_script_transport(&address, page_worker::answer);
        runtime.begin_loading();
        self.load_styles();

        let theme = if light { "vscode-light" } else { "vscode-dark" };
        let state = if state.is_empty() { "null" } else { state };
        let page = format!(
            "{{address:{},theme:{},colors:{},state:JSON.parse({})}}",
            quoted(&address), quoted(theme), quoted(&colors), quoted(state)
        );
        self.scripts.push_back((None, PRELUDE.replacen("(PAGE)", &format!("({page})"), 1)));
        if scripts {
            self.queue_scripts();
        }
        self.loaded = true;
        self.look = true;
        self.scroll = 0;
        self.view.scroll_view().set_state(0);
        self.fit(true);
        self.view.scroll_view().set_visible(true);
        self.clock = anyos_std::sys::uptime_ms();
    }

    /// Other colours, without starting the page anew.
    pub fn dress(&mut self, colors: &[(String, String)]) {
        if !self.loaded {
            return;
        }
        let light = ui::theme::is_light();
        libwebview::set_preferred_color_scheme(!light);
        let theme = if light { "vscode-light" } else { "vscode-dark" };
        self.base_color = Some(background(colors));
        self.scripts.push_back((None, format!("__anycodeDress({},{})", quoted(theme), quoted(&declarations(colors)))));
    }

    /// A message of the extension, as JSON.
    pub fn post(&mut self, message: String) {
        self.messages.push_back(message);
    }

    // ── What the document needs ──

    fn load_styles(&mut self) {
        let base = self.base();
        let mut wanted = Vec::new();
        if let Some(dom) = self.view.dom() {
            for id in 0..dom.nodes.len() {
                if dom.tag(id) != Some(Tag::Link) || dom.nodes[id].parent.is_none() {
                    continue;
                }
                let rel = dom.attr(id, "rel").unwrap_or("");
                if !rel.split_ascii_whitespace().any(|r| r.eq_ignore_ascii_case("stylesheet")) {
                    continue;
                }
                let href = dom.attr(id, "href").unwrap_or("");
                let link = (id, page_files::resolve(&base, href));
                if !self.links.contains(&link) {
                    wanted.push((link, String::from(href)));
                }
            }
        }
        for ((id, address), href) in wanted {
            self.links.push((id, address.clone()));
            let loaded = self.add_style(&address, alloc::vec![id, usize::MAX], 0);
            // The page knows the link by what stands in it.
            self.view.queue_stylesheet_event(id, &href, loaded);
        }
    }

    fn add_style(&mut self, address: &str, order: Vec<usize>, depth: usize) -> bool {
        let Some((_, data)) = self.fetch(address) else { return false };
        let text = String::from_utf8_lossy(&data);
        let text = libwebview::css::rewrite_urls(&text, |link| page_files::resolve(address, link));
        let mut sheet = libwebview::css::parse_stylesheet(&text);
        let imports = sheet.imports.clone();
        sheet.source_order = order.clone();
        self.view.add_parsed_stylesheet(sheet);
        if depth < 8 {
            for (i, import) in imports.iter().enumerate() {
                let mut place = order.clone();
                place.pop();
                place.extend([i, usize::MAX]);
                self.add_style(&page_files::resolve(address, import), place, depth + 1);
            }
        }
        true
    }

    fn fetch(&mut self, address: &str) -> Option<(String, Vec<u8>)> {
        if let Some((kind, data)) = page_files::data(address) {
            return Some((String::from(kind), data));
        }
        let data = page_worker::read(address);
        if data.is_none() {
            self.wishes.push(Wish::Log(format!("Not loaded: {}", address.get(..200).unwrap_or(address))));
        }
        Some((String::from(page_files::kind(page_files::split(address)?.1)), data?))
    }

    /// The files of the fonts in use. One that does not work makes room for
    /// the next choice.
    fn load_fonts(&mut self) {
        let base = self.base();
        for _ in 0..4 {
            let wanted = self.view.wanted_fonts();
            if wanted.is_empty() {
                return;
            }
            for face in wanted {
                let data = self.fetch(&page_files::resolve(&base, &face.src_url));
                match data.and_then(|(_, data)| libfont_client::load_data(&data)) {
                    Some(id) => {
                        self.font_ids.push(id);
                        self.view.register_web_font_with_style(&face.family, face.weight, face.italic, id);
                    }
                    None => self.view.font_failed(&face.family, face.weight, face.italic),
                }
            }
            self.view.relayout();
        }
    }

    fn load_pictures(&mut self) -> bool {
        let base = self.base();
        let mut wanted: Vec<(String, Option<(i32, i32)>)> = Vec::new();
        if let Some(dom) = self.view.dom() {
            for id in 0..dom.nodes.len() {
                if dom.tag(id) == Some(Tag::Img) {
                    if let Some(source) = dom.image_url(id) {
                        let size = self.view.node_bounds(id).map(|b| (b.2, b.3));
                        wanted.push((source, size));
                    }
                }
            }
        }
        wanted.extend(self.view.generated_image_urls().map(|(_, s)| (String::from(s), None)));
        wanted.extend(self.view.style_image_urls().map(|(_, s, size)| (String::from(s), size)));
        let mut layout = false;
        for (source, size) in wanted {
            if source.is_empty() || self.pictures.contains(&source) {
                continue;
            }
            self.pictures.push(source.clone());
            let Some((kind, data)) = self.fetch(&page_files::resolve(&base, &source)) else { continue };
            let picture = if is_graphic(&kind, &data) {
                // Its own shape counts, the place on the page only says how sharp.
                let shape = libsvg_client::probe(&data).filter(|(w, h)| *w >= 1.0 && *h >= 1.0);
                let target = shape.map(|(w, h)| {
                    let times = size.map_or(1.0, |(sw, _)| (sw as f32 / w).clamp(1.0, 8.0));
                    ((w * times) as u32, (h * times) as u32)
                });
                decode_graphic(&data, target)
            } else {
                decode_picture(&data)
            };
            if let Some((pixels, w, h)) = picture {
                layout |= self.view.add_image_and_get_layout_effect(&source, pixels, w, h);
                self.paint = true;
            }
        }
        layout
    }

    /// Drawings that stand in the document itself.
    fn load_drawings(&mut self) -> bool {
        let mut ready = Vec::new();
        {
            let Some(dom) = self.view.dom() else { return false };
            let mut local = inline_svg::LocalSvgRoots::new(dom);
            for id in 0..dom.nodes.len() {
                if dom.tag(id) != Some(Tag::Svg) {
                    continue;
                }
                let libwebview::dom::NodeType::Element { attrs, .. } = &dom.nodes[id].node_type else { continue };
                let Some(inner) = inline_svg::inner_markup(dom, id) else { continue };
                let inner = local.prepare(id, inner);
                let mut svg = String::from("<svg");
                for a in attrs.iter().filter(|a| !a.name.starts_with("on") && a.name != "xmlns") {
                    let value = a.value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
                    svg.push_str(&format!(" {}=\"{value}\"", inline_svg::attribute_name(&a.name)));
                }
                svg.push_str(" xmlns=\"http://www.w3.org/2000/svg\">");
                svg.push_str(&inner);
                svg.push_str("</svg>");
                let color = self.view.resolved_style_ref(id).map(|s| s.color);
                let svg = inline_svg::apply_svg_paints(&self.view, id, svg);
                let svg = inline_svg::apply_svg_inherited_color(svg, color);
                let target = inline_svg::raster_target(&self.view, id);
                let mark = hash(&svg) ^ target.map_or(0, |(w, h)| (w as u64) << 32 | h as u64);
                match self.drawings.iter_mut().find(|d| d.0 == id) {
                    Some(d) if d.1 == mark => continue,
                    Some(d) => d.1 = mark,
                    None => self.drawings.push((id, mark)),
                }
                ready.push((id, svg, target));
            }
        }
        let any = !ready.is_empty();
        for (id, svg, target) in ready {
            if let Some((pixels, w, h)) = decode_graphic(svg.as_bytes(), target) {
                self.view.add_image(&format!("__svg_{id}__"), pixels, w, h);
            }
        }
        any
    }

    // ── Scripts ──

    fn queue_scripts(&mut self) {
        let base = self.base();
        let (mut now, mut later) = (Vec::new(), Vec::new());
        let mut known = Vec::new();
        for (place, entry) in self.view.script_entries().into_iter().enumerate() {
            let (text, from, mode) = match entry {
                ScriptEntry::Inline { text, mode } => (text, base.clone(), mode),
                ScriptEntry::External { src, mode } => {
                    let address = page_files::resolve(&base, &src);
                    let Some((_, data)) = self.fetch(&address) else { continue };
                    (String::from_utf8_lossy(&data).into_owned(), address, mode)
                }
            };
            self.add_modules(&from, &text, &mut known, 0);
            let list = if matches!(mode, ScriptMode::Blocking) { &mut now } else { &mut later };
            if matches!(mode, ScriptMode::Module) {
                let name = if from == base { format!("{base}.anycode/module{place}") } else { from };
                self.view.js_runtime().register_module_source(&name, &text);
                list.push((Some(place), format!("__import__({});", quoted(&name))));
            } else {
                list.push((Some(place), text));
            }
        }
        self.scripts.extend(now);
        self.scripts.extend(later);
    }

    /// Modules are found by the name in the import, so all of them are read
    /// before the first one runs.
    fn add_modules(&mut self, from: &str, text: &str, known: &mut Vec<String>, depth: usize) {
        if depth > 32 {
            return;
        }
        let base = self.base();
        for name in libwebview::js::extract_module_specifiers_for_page(text, &base) {
            let Some(mapped) = self.view.mapped_module(&base, from, &name) else { continue };
            let address = page_files::resolve(from, &mapped);
            let new = !known.contains(&address);
            if page_files::split(&address).is_none() {
                continue;
            }
            let Some(data) = page_worker::read(&address) else { continue };
            let source = String::from_utf8_lossy(&data);
            let runtime = self.view.js_runtime();
            runtime.register_module_source(&name, &source);
            if new {
                runtime.register_module_source(&address, &source);
                known.push(address.clone());
                self.add_modules(&address, &source, known, depth + 1);
            }
        }
    }

    fn give(&mut self, job: Job) {
        let Some(state) = self.view.take_js_execution_state() else { return };
        self.busy = true;
        if let Err(mut state) = self.worker.run(job, state) {
            // No thread, then at least nothing is lost.
            state.run_timers_with_budget(0, 1);
            self.view.finish_js_execution_state(state);
            self.busy = false;
        }
    }

    fn next_job(&mut self) {
        let now = anyos_std::sys::uptime_ms();
        if let Some((place, text)) = self.scripts.pop_front() {
            let last = self.scripts.is_empty() && !self.started;
            self.give(Job::Script(place, text));
            if last {
                self.started = true;
            }
            return;
        }
        if let Some(message) = self.messages.pop_front() {
            self.give(Job::Script(None, format!("__anycodeTell({})", quoted(&message))));
            return;
        }
        let passed = now.wrapping_sub(self.clock);
        match self.view.next_js_task_delay_ms() {
            Some(delay) if passed as u64 >= delay.max(4) => {
                self.clock = now;
                self.give(Job::Time(passed as u64));
            }
            Some(_) => {}
            // Time without a timer does not count for the next one.
            None => self.clock = now,
        }
    }

    // ── Input ──

    fn event(&mut self, control: u32, event: u32) {
        let point = self.view.canvas_viewport_point(control);
        let input = match (event, point) {
            (ui::EVENT_SCROLL, Some((x, y, scroll))) => {
                Input::Wheel(x, y + scroll, ui::Canvas::wheel_delta(control).saturating_mul(-60))
            }
            (ui::EVENT_CLICK, Some(_)) => return,
            (ui::EVENT_MOUSE_MOVE, Some(at)) => self.pointer(at, None, control),
            (ui::EVENT_MOUSE_DOWN, Some(at)) => {
                ui::Control::from_id(control).focus();
                self.pointer(at, Some(true), control)
            }
            (ui::EVENT_MOUSE_UP, Some(at)) => self.pointer(at, Some(false), control),
            (ui::EVENT_KEY | ui::EVENT_KEY_UP, _) => {
                let key = ui::get_key_info();
                let letter = letter(&key);
                if event == ui::EVENT_KEY && key.ctrl() && !key.shift() && matches!(letter, 'A' | 'C') {
                    if letter == 'A' {
                        self.view.select_all();
                        self.paint = true;
                    } else if let Some(text) = self.view.selected_text().filter(|t| !t.is_empty()) {
                        ui::clipboard_set(&text);
                    }
                    return;
                }
                if event == ui::EVENT_KEY && self.undo_key() {
                    return;
                }
                Input::Key(key, event == ui::EVENT_KEY)
            }
            (ui::EVENT_MOUSE_LEAVE, _) => Input::Leave,
            (ui::EVENT_CLICK, None) => Input::Click(control),
            _ => return,
        };
        self.take(input);
    }

    /// Takes the keys for undo and redo in pages that edit a file.
    fn undo_key(&mut self) -> bool {
        let key = ui::get_key_info();
        let letter = letter(&key);
        let ours = self.edits && key.ctrl() && matches!(letter, 'Z' | 'Y');
        if ours {
            self.wishes.push(Wish::Undo { redo: letter == 'Y' || key.shift() });
            crate::logic::webviews::hurry();
        }
        ours
    }

    /// Fields with text have steps of their own, buttons and boxes do not.
    fn takes_text(&self, control: u32) -> bool {
        let Some(node) = self.view.node_id_for_control(control) else { return true };
        self.view.dom().is_none_or(|dom| match dom.tag(node) {
            Some(Tag::Button | Tag::Select) => false,
            Some(Tag::Input) => {
                !matches!(dom.attr(node, "type").unwrap_or(""), "button" | "submit" | "reset" | "checkbox" | "radio" | "range")
            }
            _ => true,
        })
    }

    fn form_event(&mut self, control: u32, event: u32) {
        if event == ui::EVENT_KEY && !self.takes_text(control) && self.undo_key() {
            return;
        }
        let input = match event {
            ui::EVENT_FOCUS => ControlInput::Focus,
            ui::EVENT_BLUR => ControlInput::Blur,
            ui::EVENT_CHANGE => ControlInput::Text,
            ui::EVENT_KEY | ui::EVENT_KEY_UP => match key_data(ui::get_key_info()) {
                Some(data) => ControlInput::Key { down: event == ui::EVENT_KEY, data },
                None => return,
            },
            _ => return self.take(Input::Click(control)),
        };
        if let Some(node) = self.view.node_id_for_control(control) {
            self.take(Input::Control(control, node, input));
        }
    }

    fn pointer(&self, at: (i32, i32, i32), down: Option<bool>, control: u32) -> Input {
        Input::Pointer { at, down, control, time: anyos_std::sys::uptime_ms(), mark: self.view.scroll_mark() }
    }

    fn take(&mut self, input: Input) {
        let moved = |i: &Input| matches!(i, Input::Pointer { down: None, .. });
        if moved(&input) && self.inputs.back().is_some_and(moved) {
            self.inputs.pop_back();
        }
        if self.inputs.len() >= INPUTS {
            self.inputs.clear();
        }
        self.inputs.push_back(input);
        crate::logic::webviews::hurry();
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Pointer { at: (x, y, scroll), down: None, mark, .. } => {
                let scroll = self.view.scroll_since(scroll, mark);
                self.paint |= self.view.handle_mouse_move_at_viewport(x, y, scroll);
            }
            Input::Pointer { at: (x, y, scroll), down: Some(down), control, time, mark } => {
                let scroll = self.view.scroll_since(scroll, mark);
                if down {
                    self.view.set_press_time(time);
                }
                let target = self.view.mouse_button_click_target(x, y, scroll, down);
                self.paint = true;
                let Some(target) = target else { return };
                let submit = self.view.hit_test_submit_viewport(x, y, scroll);
                if !self.view.dispatch_click(Some(target), x, y, scroll) {
                    return;
                }
                if let Some(link) = self.view.link_url_for_node(target).map(String::from) {
                    return self.follow(&link);
                }
                if let Some(node) = submit {
                    // Only scripts take forms. There is nowhere to send them.
                    self.view.dispatch_submit_for_node(node);
                    return;
                }
                if !self.view.set_range_for_canvas(control) {
                    self.view.focus_form_control_at_canvas(control);
                }
            }
            Input::Key(key, down) => {
                if let Some(data) = key_data(key) {
                    self.view.dispatch_canvas_key(down, data);
                }
            }
            Input::Control(control, node, input) => {
                if self.view.node_id_for_control(control) == Some(node) {
                    self.view.control_input(control, input);
                }
            }
            Input::Click(control) => {
                if !self.view.dispatch_click_for_control(control) {
                    return;
                }
                if let Some(link) = self.view.link_url_for(control).map(String::from) {
                    return self.follow(&link);
                }
                if self.view.submit_node_for_control(control).is_some() {
                    self.view.dispatch_submit_for_control(control);
                }
            }
            Input::Wheel(x, y, pixels) => {
                self.paint |= self.view.scroll_overflow_at(x, y, pixels);
            }
            Input::Leave => {
                self.paint |= self.view.set_hovered_node(None) | self.view.set_active_node(None);
            }
        }
    }

    fn follow(&mut self, link: &str) {
        let address = page_files::resolve(&self.base(), link);
        let own = self.address();
        match address.strip_prefix(own.as_str()) {
            Some(rest) if rest.starts_with('#') => {
                self.view.follow_fragment(&rest[1..]);
                self.paint = true;
            }
            // Another file would replace the page. VS Code does not do that either.
            Some(_) => {}
            None => self.wishes.push(Wish::Link(address)),
        }
    }

    // ── One turn ──

    fn fit(&mut self, force: bool) {
        let (w, h) = self.holder.get_size();
        if w == 0 || h == 0 || (!force && (w, h) == self.size) {
            return;
        }
        self.size = (w, h);
        self.view.resize(w, h);
        self.look = true;
        self.paint = true;
    }

    /// Does what is due. Returns the milliseconds until something may be due
    /// again, `u32::MAX` if only an event can bring new work.
    pub fn turn(&mut self, visible: bool) -> u32 {
        if !self.loaded {
            return u32::MAX;
        }
        if self.busy {
            if let Some(state) = self.worker.finished() {
                self.busy = false;
                if self.view.finish_js_execution_state(state) {
                    self.look = true;
                    self.paint = true;
                }
                self.after_script();
            }
        }
        if !self.busy {
            while let Some(input) = self.inputs.pop_front() {
                self.handle(input);
                self.look = true;
            }
            if visible {
                self.fit(false);
            }
            if core::mem::take(&mut self.look) {
                self.load_styles();
                self.load_fonts();
                let pictures = self.load_pictures();
                let drawings = self.load_drawings();
                if pictures || drawings {
                    self.view.relayout();
                    // Sizes are known only now.
                    self.load_drawings();
                }
                self.paint = true;
            }
            // The document is here only between two scripts.
            if let Some(color) = self.base_color.take() {
                self.view.set_base_background(color);
                self.paint = true;
            }
            self.next_job();
        }
        if visible {
            self.draw();
        }
        if self.busy {
            // The thread calls when it is done.
            return if self.paint || self.view.has_pending_tiles() { 16 } else { 250 };
        }
        if visible && (self.paint || self.view.has_visual_work()) || !self.scripts.is_empty() || !self.messages.is_empty() {
            return 16;
        }
        let quickest = if visible { 16 } else { 250 };
        self.view.next_js_task_delay_ms().map_or(u32::MAX, |d| (d.min(60_000) as u32).max(quickest))
    }

    pub fn scrolled(&mut self) {
        if !self.busy && self.view.follows_scrolling() {
            let scroll = self.view.scroll_view().get_state() as i32;
            self.scroll = scroll;
            self.paint |= self.view.render_scroll_frame_at(scroll);
        }
    }

    fn draw(&mut self) {
        if let Some(y) = self.view.take_page_scroll_request() {
            let (x, _) = self.view.scroll_view().scroll_offsets();
            self.view.scroll_view().set_scroll_offsets(x, y);
            self.paint = true;
        }
        if !self.busy && self.view.has_visual_work() {
            self.paint |= self.view.tick_visual_only(16);
        }
        let scroll = self.view.scroll_view().get_state() as i32;
        if self.paint || scroll != self.scroll || self.view.has_pending_tiles() {
            self.scroll = scroll;
            self.paint = self.view.render_viewport_at(scroll);
        }
        // A long page shows its start first, the rest follows.
        if !self.busy && !self.paint && self.view.complete_deferred_layout() {
            self.paint = true;
        }
    }

    fn after_script(&mut self) {
        if self.started && self.scripts.is_empty() && !self.complete {
            let runtime = self.view.js_runtime();
            runtime.queue_document_ready();
            runtime.queue_window_load();
            self.complete = true;
        }
        for line in self.view.js_console() {
            self.wishes.push(Wish::Log(line.clone()));
        }
        self.view.clear_js_console();
        for request in self.view.take_pending_navigation_requests() {
            self.follow(&request.url);
        }
    }
}

impl Drop for WebPage {
    fn drop(&mut self) {
        page_worker::open_folders(&self.id, None);
        for id in self.font_ids.drain(..) {
            libfont_client::unload(id);
        }
        self.holder.remove();
    }
}
