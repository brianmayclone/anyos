//! One view: a page, its place on the screen of the program, its pictures.
use crate::picture::{self, join_rows, Canvas, Picture};
use alloc::{boxed::Box, vec, vec::Vec};
use libwebview::WebView;
use libwebwire::{Memory, Navigation, Open, Picture as Ready, PictureRead, Pointer, Report, ScriptResult, Scroll, State};

/// At most this many steps for the parts of one picture.
const PARTS: usize = 256;

pub struct Page {
    view: WebView,
    scripts: bool,
    watching: bool,
    navigation: Option<Navigation>,
    size: (u32, u32),
    shown: Option<Shown>,
    /// Number of the last memory.
    memories: u32,
    drawn: Vec<u32>,
    /// Something may look different.
    dirty: bool,
    told: Option<State>,
    /// Without scripts: the link under the pressed button, and where it is.
    pressed: Option<(usize, i32, i32)>,
}

/// Further than this from the press, a release is no click.
const STILL: i32 = 8;

/// Pictures for one size of the page.
struct Shown {
    memory: Memory,
    /// Arrives after the other side was told about the memory.
    canvas: Option<Box<dyn Canvas>>,
    picture: Picture,
    /// Pictures that the other side still reads.
    lent: Vec<bool>,
    /// Rows that no picture has shown yet.
    unseen: Option<(usize, usize)>,
}

impl Shown {
    fn new(memory: Memory) -> Self {
        let (width, height) = (memory.width as usize, memory.height as usize);
        Self {
            canvas: None,
            picture: Picture::new(width, height),
            lent: vec![false; memory.count as usize],
            unseen: Some((0, height)),
            memory,
        }
    }
}

impl Page {
    pub fn new(open: &Open) -> Self {
        let mut view = WebView::new_headless(open.width, open.height);
        view.paint_controls();
        view.set_base_background(open.background);
        view.set_url("about:blank");
        view.set_html("");
        Self { view, scripts: true, watching: false, navigation: None, size: (open.width, open.height), shown: None, memories: 0, drawn: Vec::new(), dirty: true, told: None, pressed: None }
    }

    pub fn load(&mut self, text: &str, base: &str, scripts: bool, broker: Option<crate::Broker>, decoder: Option<crate::Decoder>) {
        // Reset the runtime too. Timers and listeners belong to the old document.
        self.navigation = None;
        self.pressed = None;
        self.view.navigate_clear();
        self.scripts = scripts;
        self.view.set_url(if base.is_empty() { "about:blank" } else { base });
        self.view.scroll_offscreen(0);
        self.view.set_html_no_js(text);
        if let Some(decoder) = decoder {
            crate::images::show(&mut self.view, decoder);
        }
        if scripts {
            self.view.enable_html_clicks("");
            // Even offline, reject fetches explicitly instead of queueing work
            // for a legacy HTTP client that this service does not have.
            self.view.js_runtime().set_script_transport(base, broker.unwrap_or(|_| None));
            self.view.js_runtime().begin_loading();
            self.view.execute_document_scripts();
            self.view.js_runtime().queue_window_load();
            self.script_navigation();
        }
        self.dirty = true;
        // The new page is a new state, even if it looks the same.
        self.told = None;
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        self.view.resize(width, height);
        self.shown = None;
        self.dirty = true;
    }

    /// The memory that `Report::Memory` announced.
    pub fn share(&mut self, number: u32, canvas: Box<dyn Canvas>) {
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.memory.memory == number) {
            shown.canvas = Some(canvas);
        }
    }

    /// A picture of an older memory may still be on its way back.
    pub fn picture_read(&mut self, read: &PictureRead) {
        let shown = self.shown.as_mut().filter(|shown| shown.memory.memory == read.memory);
        if let Some(lent) = shown.and_then(|shown| shown.lent.get_mut(read.number as usize)) {
            *lent = false;
        }
    }

    pub fn watch_navigation(&mut self, enabled: bool) {
        if self.watching != enabled {
            self.navigation = None;
            self.view.take_pending_navigation_requests();
            self.watching = enabled;
        }
    }

    fn destination(&self, url: &str, replace: bool) -> Option<Navigation> {
        let page = self.view.current_url();
        let base = self.view.dom().and_then(|dom| dom.base_url(page));
        let address = libwebview::js::resolve_from_base(base.as_deref().unwrap_or(page), url.trim());
        let (scheme, _) = address.split_once(':')?;
        let web = ["https", "http"].iter().any(|known| scheme.eq_ignore_ascii_case(known)) && address[scheme.len()..].starts_with("://");
        // Text of an app may link to places in the app, or to a mail address.
        let own = !self.scripts
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            && !["javascript", "data", "blob", "file", "about"].iter().any(|no| scheme.eq_ignore_ascii_case(no));
        if !(web || own)
            || address.len() > libwebwire::LONGEST - 8
        {
            return None;
        }
        Some(Navigation { address, replace })
    }

    // Drain after each action so a later click wins over an earlier script.
    fn script_navigation(&mut self) -> bool {
        let requests = self.view.take_pending_navigation_requests();
        if self.watching {
            for request in requests.into_iter().rev().filter(|r| r.download.is_none()) {
                if let Some(nav) = self.destination(&request.url, request.replace) {
                    self.navigation = Some(nav);
                    return true;
                }
            }
        }
        false
    }

    pub fn pointer(&mut self, event: &Pointer) {
        let (x, y, scroll) = (event.x / 1000, event.y / 1000, self.view.offscreen_scroll());
        if !self.scripts {
            return self.follow(event, x, y, scroll);
        }
        self.dirty = true;
        match (event.action, event.button) {
            (0, _) => {
                self.view.handle_mouse_move_at_viewport(x, y, scroll);
            }
            (1, 0) => {
                self.view.set_press_time(event.time);
                self.view.mouse_button_click_target(x, y, scroll, true);
            }
            (2, 0) => {
                let target = self.view.mouse_button_click_target(x, y, scroll, false);
                if let Some(id) = target {
                    let allowed = self.view.dispatch_click(target, x, y, scroll);
                    if !self.script_navigation() && allowed && self.watching
                        && self.view.link_download_for_node(id).is_none()
                    {
                        if let Some(nav) = self.view.link_url_for_node(id).and_then(|url| self.destination(url, false)) {
                            self.navigation = Some(nav);
                        }
                    }
                    return;
                }
            }
            (3, _) => self.view.mouse_left(),
            // The other buttons have nothing to do yet.
            _ => {}
        }
        self.script_navigation();
    }

    /// Only looks where the pointer is, so nothing of the page can run.
    fn follow(&mut self, event: &Pointer, x: i32, y: i32, scroll: i32) {
        let link = |page: &Self| page.view.hit_test_node_viewport(x, y, scroll).filter(|&id| page.view.link_url_for_node(id).is_some());
        match (event.action, event.button) {
            (1, 0) => self.pressed = link(self).map(|id| (id, x, y + scroll)),
            (2, 0) => {
                let Some((id, from_x, from_y)) = self.pressed.take() else { return };
                let near = (x - from_x).abs() <= STILL && (y + scroll - from_y).abs() <= STILL;
                if near && self.watching && link(self).is_some() && self.view.link_download_for_node(id).is_none() {
                    if let Some(nav) = self.view.link_url_for_node(id).and_then(|url| self.destination(url, false)) {
                        self.navigation = Some(nav);
                    }
                }
            }
            (3, _) => self.pressed = None,
            _ => {}
        }
    }

    pub fn scroll(&mut self, scroll: &Scroll) {
        let from = if scroll.relative { self.view.offscreen_scroll() } else { 0 };
        self.view.scroll_offscreen(from.saturating_add(scroll.y));
        self.dirty = true;
    }

    pub fn script(&mut self, source: &str) -> ScriptResult {
        if !self.scripts {
            return ScriptResult { json: Default::default(), error: "Scripts disabled".into() };
        }
        self.dirty = true;
        let result = self.view.run_script(source);
        self.script_navigation();
        match result {
            Ok(json) => ScriptResult { json, error: Default::default() },
            Err(error) => ScriptResult { json: Default::default(), error },
        }
    }

    /// Let time pass, then say what is new.
    pub fn step(&mut self, passed_ms: u32, out: &mut Vec<Report>) {
        self.dirty |= if self.scripts {
            self.view.tick(u64::from(passed_ms))
        } else {
            self.view.tick_visual_only(u64::from(passed_ms))
        };
        if let Some(y) = self.view.take_page_scroll_request() {
            self.view.scroll_offscreen(y);
            self.dirty = true;
        }
        // A page that became shorter ends earlier.
        self.view.scroll_offscreen(self.view.offscreen_scroll());
        self.script_navigation();
        if let Some(nav) = self.navigation.take() {
            out.push(nav.into());
        }
        let state = self.state();
        if self.told.as_ref() != Some(&state) {
            out.push(state.clone().into());
            self.told = Some(state);
        }
        self.draw(out);
    }

    /// Something happens without a message from the other side.
    pub fn is_busy(&self) -> bool {
        self.dirty || self.view.has_visual_work() || (self.scripts && self.view.has_pending_js_work())
    }

    fn state(&self) -> State {
        State {
            address: self.view.current_url().into(),
            title: self.view.get_title().unwrap_or_default(),
            progress: 1000,
            back: false,
            forward: false,
            scroll_x: 0,
            scroll_y: self.view.offscreen_scroll(),
            content_width: self.size.0,
            content_height: self.view.total_height().max(0) as u32,
        }
    }

    fn draw(&mut self, out: &mut Vec<Report>) {
        let shown = self.shown.get_or_insert_with(|| {
            self.memories += 1;
            let memory = picture::layout(self.memories, self.size.0, self.size.1);
            out.push(memory.clone().into());
            Shown::new(memory)
        });
        if self.dirty {
            let y = self.view.offscreen_scroll();
            let unfinished = (0..PARTS).all(|_| self.view.render_viewport_at(y));
            let (width, height) = (self.size.0 as usize, self.size.1 as usize);
            self.drawn.clear();
            self.drawn.resize(width * height, 0);
            self.view.snapshot_viewport_pixels(&mut self.drawn, width, height, y);
            shown.unseen = join_rows(shown.unseen, shown.picture.update(&self.drawn));
            self.dirty = unfinished;
        }
        let (Some(rows), Some(canvas)) = (shown.unseen, shown.canvas.as_mut()) else { return };
        // All pictures are being read: a later step shows the newest state.
        let Some(number) = shown.lent.iter().position(|lent| !lent) else { return };
        shown.picture.deliver(number, shown.memory.stride as usize / 4, &mut **canvas);
        shown.lent[number] = true;
        shown.unseen = None;
        let changed = vec![shown.picture.rows(rows)];
        out.push(Ready { memory: shown.memory.memory, number: number as u32, changed }.into());
    }
}
