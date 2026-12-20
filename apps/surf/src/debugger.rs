// SPDX-License-Identifier: MIT
//! Per-document script snapshots and the UI/worker debugger rendezvous.
//! The worker retains the actual VM stack. Only atomics cross the UI boundary.
use crate::tab::TabState;
use alloc::{format, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use libwebview::js::{ScriptEntry, ScriptMode};

pub struct Source {
    pub name: String,
    pub text: Option<String>,
    pub slot: Option<usize>,
    pub points: Vec<u32>,
}

#[derive(Default)]
pub struct Page {
    url: String,
    pub files: Vec<Source>,
    pub selected: usize,
    pub session: Option<Arc<Session>>,
    pub shown: bool,
}

impl Page {
    pub fn received(&mut self, slot: usize, text: &str) {
        if let Some(source) = self.files.get_mut(slot) {
            source.text = Some(String::from(text));
        }
    }

    pub fn detach(&mut self) {
        if let Some(session) = self.session.take() {
            session.command.store(DETACH, Ordering::Release);
        }
        self.shown = false;
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.detach();
    }
}

pub fn collect(tab: &mut TabState, entries: &[ScriptEntry]) {
    let page = &mut tab.debugger;
    page.detach();
    let mut previous = core::mem::take(&mut page.files);
    if page.url != tab.url_text {
        previous.clear();
        page.selected = 0;
        page.url.clone_from(&tab.url_text);
    }
    for (slot, entry) in entries.iter().enumerate() {
        let (name, text, mode) = match entry {
            ScriptEntry::Inline { text, mode } => {
                (format!("Inline {}.js", slot + 1), Some(text.clone()), mode)
            }
            ScriptEntry::External { src, mode } => (src.clone(), None, mode),
        };
        let points = previous
            .get_mut(slot)
            .filter(|old| old.name == name)
            .map(|old| core::mem::take(&mut old.points))
            .unwrap_or_default();
        page.files.push(Source {
            name,
            text,
            points,
            slot: (!matches!(mode, ScriptMode::Module)).then_some(slot),
        });
    }
    if let Some(dom) = tab.webview.dom() {
        use libwebview::dom::{NodeType, Tag};
        for (id, node) in dom.nodes.iter().enumerate() {
            if matches!(
                node.node_type,
                NodeType::Element {
                    tag: Tag::Style,
                    ..
                }
            ) {
                page.files.push(Source {
                    name: format!("Inline {}.css", page.files.len() + 1),
                    text: Some(dom.text_content(id)),
                    slot: None,
                    points: Vec::new(),
                });
            }
        }
    }
    if page.selected >= page.files.len() {
        page.selected = 0;
    }
}

const RUN: u32 = 0;
const PAUSED: u32 = 1;
pub const INTO: u32 = 2;
pub const OVER: u32 = 3;
pub const OUT: u32 = 4;
const DETACH: u32 = 5;
pub const CONTINUE: u32 = RUN;

pub struct Session {
    pub slot: usize,
    cancelled: Arc<AtomicBool>,
    points: Vec<u32>,
    command: AtomicU32,
    line: AtomicU32,
    depth: AtomicUsize,
}

impl Session {
    pub fn paused(&self) -> Option<u32> {
        (self.command.load(Ordering::Acquire) == PAUSED).then(|| self.line.load(Ordering::Relaxed))
    }

    pub fn resume(&self, command: u32) {
        let _ = self
            .command
            .compare_exchange(PAUSED, command, Ordering::AcqRel, Ordering::Acquire);
    }

    pub fn statement(&self, line: u32, depth: usize) {
        let command = self.command.load(Ordering::Acquire);
        if command == DETACH || self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        let previous = self.depth.load(Ordering::Relaxed);
        let step = match command {
            INTO => true,
            OVER => depth <= previous,
            OUT => depth < previous,
            _ => false,
        };
        if !step && self.points.binary_search(&line).is_err() {
            return;
        }
        self.line.store(line, Ordering::Relaxed);
        self.depth.store(depth, Ordering::Relaxed);
        // Detaching while a stop is being published must always win.
        if self
            .command
            .compare_exchange(command, PAUSED, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        while self.command.load(Ordering::Acquire) == PAUSED
            && !self.cancelled.load(Ordering::Relaxed)
        {
            anyos_std::process::sleep(12);
        }
    }
}

pub fn arm(index: usize, slot: usize) -> Option<Arc<Session>> {
    let st = crate::state();
    if !st.devtools.open || st.active_tab != index {
        return None;
    }
    let tab = st.tabs.get_mut(index)?;
    let source = tab.debugger.files.get(slot)?;
    if source.points.is_empty() || source.slot != Some(slot) {
        return None;
    }
    let session = Arc::new(Session {
        slot,
        cancelled: tab.load_state.cancelled.clone(),
        points: source.points.clone(),
        command: AtomicU32::new(RUN),
        line: AtomicU32::new(0),
        depth: AtomicUsize::new(0),
    });
    tab.debugger.session = Some(session.clone());
    tab.debugger.shown = false;
    Some(session)
}
