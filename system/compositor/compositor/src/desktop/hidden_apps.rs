//! Programs that the user has hidden, and the windows they get back.
//! Without other dependencies, so `tests/hidden_apps.rs` runs it on the host.

use alloc::vec::Vec;

struct Entry {
    tid: u32,
    /// Hidden with the program. One that was minimized before is not among them.
    windows: Vec<u32>,
    /// Windows that it opens from now on stay out of sight as well.
    quiet: bool,
}

#[derive(Default)]
pub(crate) struct HiddenApps(Vec<Entry>);

impl HiddenApps {
    /// The user hides a program with these windows.
    pub fn hide(&mut self, tid: u32, windows: Vec<u32>) {
        match self.0.iter_mut().find(|e| e.tid == tid) {
            Some(entry) => {
                entry.quiet = true;
                entry.windows.extend(windows);
            }
            None => self.0.push(Entry { tid, windows, quiet: true }),
        }
    }

    /// The program is shown again, or has ended: the windows it gets back.
    pub fn show(&mut self, tid: u32) -> Option<Vec<u32>> {
        let at = self.0.iter().position(|e| e.tid == tid)?;
        Some(self.0.remove(at).windows)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The user turned to its symbol in the menu bar. What it opens now is the
    /// answer, while the other windows wait until the program is shown.
    pub fn answer(&mut self, tid: u32) {
        if let Some(entry) = self.0.iter_mut().find(|e| e.tid == tid) {
            entry.quiet = false;
        }
    }

    /// Does a window of this program stay out of sight?
    pub fn quiet(&self, tid: u32) -> bool {
        self.0.iter().any(|e| e.tid == tid && e.quiet)
    }

    /// Another window of a quiet program went out of sight.
    pub fn add(&mut self, tid: u32, window: u32) {
        if let Some(entry) = self.0.iter_mut().find(|e| e.tid == tid && !e.windows.contains(&window)) {
            entry.windows.push(window);
        }
    }

    pub fn closed(&mut self, tid: u32, id: u32) {
        if let Some(entry) = self.0.iter_mut().find(|e| e.tid == tid) {
            entry.windows.retain(|&win| win != id);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn owners(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().map(|e| e.tid)
    }
}
