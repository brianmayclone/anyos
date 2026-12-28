//! One view: a page, its place on the screen of the program, its pictures.
use crate::picture::{self, join_rows, Canvas, Picture};
use alloc::{boxed::Box, vec, vec::Vec};
use libwebview::js::{ScriptEntry, ScriptExecutionLimits, ScriptMode, FAILED_SCRIPT};
use libwebview::WebView;
use libwebwire::{LoadText, Memory, Open, Picture as Ready, PictureRead, Pointer, Report, ScriptResult, Scroll, State};

/// At most this many steps for the parts of one picture.
const PARTS: usize = 256;

pub struct Page {
    view: WebView,
    size: (u32, u32),
    shown: Option<Shown>,
    /// Number of the last memory.
    memories: u32,
    drawn: Vec<u32>,
    /// Something may look different.
    dirty: bool,
    told: Option<State>,
}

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
        Self { view, size: (open.width, open.height), shown: None, memories: 0, drawn: Vec::new(), dirty: true, told: None }
    }

    pub fn load(&mut self, page: &LoadText) {
        let base = if page.base.is_empty() { "about:blank" } else { &page.base };
        // Nothing of the old page may remain.
        self.view.clear();
        self.view.clear_stylesheets();
        self.view.set_url(base);
        self.view.scroll_offscreen(0);
        self.view.set_html_no_js(&page.text);
        // This text has no headers that could forbid it.
        self.view.enable_html_clicks("");
        self.view.js_runtime().begin_loading();
        self.run_scripts();
        self.dirty = true;
        // The new page is a new state, even if it looks the same.
        self.told = None;
    }

    /// All in the order of the text. Nothing is loaded yet, so scripts with
    /// an address of their own count as failed.
    fn run_scripts(&mut self) {
        let mut slots = Vec::new();
        let mut sources = Vec::new();
        for (slot, entry) in self.view.script_entries().into_iter().enumerate() {
            slots.push(Some(slot));
            sources.push(match entry {
                ScriptEntry::Inline { text, mode } if !matches!(mode, ScriptMode::Module) => text,
                _ => FAILED_SCRIPT.into(),
            });
        }
        let limits = ScriptExecutionLimits { max_scripts: usize::MAX, max_script_bytes: None, step_limit: None };
        self.view.execute_indexed_js(&sources, limits, &slots);
        self.view.js_runtime().queue_window_load();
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

    pub fn pointer(&mut self, event: &Pointer) {
        let (x, y, scroll) = (event.x / 1000, event.y / 1000, self.view.offscreen_scroll());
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
                if target.is_some() {
                    self.view.dispatch_click(target, x, y, scroll);
                }
            }
            (3, _) => self.view.mouse_left(),
            // The other buttons have nothing to do yet.
            _ => {}
        }
    }

    pub fn scroll(&mut self, scroll: &Scroll) {
        let from = if scroll.relative { self.view.offscreen_scroll() } else { 0 };
        self.view.scroll_offscreen(from.saturating_add(scroll.y));
        self.dirty = true;
    }

    pub fn script(&mut self, source: &str) -> ScriptResult {
        self.dirty = true;
        match self.view.run_script(source) {
            Ok(json) => ScriptResult { json, error: Default::default() },
            Err(error) => ScriptResult { json: Default::default(), error },
        }
    }

    /// Let time pass, then say what is new.
    pub fn step(&mut self, passed_ms: u32, out: &mut Vec<Report>) {
        self.dirty |= self.view.tick(u64::from(passed_ms));
        if let Some(y) = self.view.take_page_scroll_request() {
            self.view.scroll_offscreen(y);
            self.dirty = true;
        }
        // A page that became shorter ends earlier.
        self.view.scroll_offscreen(self.view.offscreen_scroll());
        let state = self.state();
        if self.told.as_ref() != Some(&state) {
            out.push(state.clone().into());
            self.told = Some(state);
        }
        self.draw(out);
    }

    /// Something happens without a message from the other side.
    pub fn is_busy(&self) -> bool {
        self.dirty || self.view.has_visual_work() || self.view.has_pending_js_work()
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
