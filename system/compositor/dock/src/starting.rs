//! Programs between their start and their first window. Runtimes for foreign
//! programs load for seconds, and the window then belongs to another process.
use alloc::string::String;

use crate::types::{DockItem, Icon};

/// A program without a window by then has none to show.
pub const GIVE_UP_MS: u32 = 120_000;
/// An auto-hidden Dock comes out for a start that takes longer than this.
pub const SHOW_AFTER_MS: u32 = 1_000;
pub const SHOW_UNTIL_MS: u32 = 4_000;

const HOP_MS: u32 = 620;
/// Hop and rest. While at rest nothing is drawn.
const CYCLE_MS: u32 = 900;
const HEIGHT: i32 = 15;

/// Hops at a steady pace. It always lands before it ends.
#[derive(Clone, Copy)]
pub struct Bounce {
    since: u32,
    /// Number of hops, 0 until `settle`.
    hops: u32,
    lift: i32,
}

impl Bounce {
    pub fn new(now: u32, hops: u32) -> Self {
        Self { since: now, hops, lift: 0 }
    }

    /// Finish the hop that has begun.
    pub fn settle(&mut self, now: u32) {
        let done = now.wrapping_sub(self.since);
        self.hops = (done / CYCLE_MS + (done % CYCLE_MS != 0) as u32).max(1);
    }

    pub fn ended(&self, now: u32) -> bool {
        self.hops != 0 && now.wrapping_sub(self.since) >= (self.hops - 1) * CYCLE_MS + HOP_MS
    }

    /// True if the icon has moved.
    pub fn advance(&mut self, now: u32) -> bool {
        let t = (now.wrapping_sub(self.since) % CYCLE_MS) as i32;
        let hop = HOP_MS as i32;
        let lift = if t >= hop || self.ended(now) { 0 } else { HEIGHT * 4 * t * (hop - t) / (hop * hop) };
        core::mem::replace(&mut self.lift, lift) != lift
    }
}

/// The start a slot waits for.
#[derive(Clone, Copy)]
pub struct Start {
    pub tid: u32,
    pub since: u32,
}

/// What a running program looks like. Its later windows can belong to
/// processes that only carry the name of the runtime.
pub struct Look {
    pub tid: u32,
    pub name: String,
    pub bin_path: String,
    /// File name of a Windows program with icons of its own, and the largest.
    pub file: Option<(String, u32)>,
    pub icon: Option<Icon>,
    pub icon_hires: Option<Icon>,
}

impl DockItem {
    pub fn lift(&self) -> i32 {
        self.bounce.map_or(0, |b| b.lift)
    }

    pub fn active(&self) -> bool {
        self.running || self.start.is_some()
    }
}

/// The slot that shows this start: a free pinned one or the group.
pub fn slot(items: &[DockItem], path: &str) -> Option<usize> {
    items.iter().position(|i| {
        i.start.is_none() && i.bin_path == path && path != "/System/bin/wxeui"
            && (i.is_group() || i.pinned && i.tid == 0)
    })
}

/// Whether a window can belong to this start. A program with a window of its
/// own, such as the Terminal, starts others that are programs of their own.
pub fn may_own(owner: u32, start: u32, mut owners: impl Iterator<Item = u32>) -> bool {
    owner == start || owners.all(|tid| tid != start)
}

#[derive(Debug, PartialEq)]
pub enum Subject<'a> {
    Bundle(&'a str),
    /// A file that a runtime opens: its program and the file.
    File(&'a str, &'a str),
    /// An installed Android app.
    Package(&'a str),
}

/// What the user started. None for tools that have no window.
pub fn subject<'a>(path: &'a str, args: &'a str) -> Option<Subject<'a>> {
    if let Some(bundle) = path.strip_suffix('/').unwrap_or(path).strip_suffix(".app") {
        return Some(Subject::Bundle(&path[..bundle.len() + 4]));
    }
    if let Some(end) = path.find(".app/") {
        return Some(Subject::Bundle(&path[..end + 4]));
    }
    if !matches!(path, "/System/bin/wxe" | "/System/bin/axe" | "/System/bin/mxe" | "/System/bin/anypkg") {
        return None;
    }
    // The first word is the program itself, in quotes from the Finder.
    let rest = match args.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.1,
        None => args.split_once(' ')?.1,
    }.trim();
    if let Some(id) = rest.strip_prefix("open ").filter(|_| path.ends_with("/axe")) {
        return Some(Subject::Package(id.trim()));
    }
    let file = rest.trim_matches('"');
    file.starts_with('/').then_some(Subject::File(path, file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_started_by_a_program_with_a_window_are_their_own() {
        // The Terminal is 10, its window belongs to it. 30 came from its shell.
        assert!(may_own(10, 10, [10, 20].into_iter()));
        assert!(!may_own(30, 10, [20, 10].into_iter()));
        // A runtime has no window, its host 12 shows those of the program.
        assert!(may_own(12, 11, [10, 20].into_iter()));
        assert!(may_own(12, 11, core::iter::empty()));
    }

    #[test]
    fn hops_continue_until_the_window_and_land_softly() {
        let mut b = Bounce::new(u32::MAX - 100, 0);
        let at = |ms: u32| (u32::MAX - 100).wrapping_add(ms);
        assert!(b.advance(at(310)));
        assert_eq!(b.lift, HEIGHT);
        assert!(b.advance(at(700)) && b.lift == 0);
        assert!(!b.advance(at(850)));
        assert!(b.advance(at(60 * CYCLE_MS + 310)) && !b.ended(at(60 * CYCLE_MS + 310)));
        b.settle(at(60 * CYCLE_MS + 310));
        assert!(!b.ended(at(60 * CYCLE_MS + 600)));
        assert!(b.advance(at(60 * CYCLE_MS + 600)) && b.lift > 0);
        assert!(b.ended(at(60 * CYCLE_MS + HOP_MS)));
        assert!(b.advance(at(60 * CYCLE_MS + HOP_MS)) && b.lift == 0);
        // A window during the rest ends it at once.
        let mut b = Bounce::new(0, 0);
        b.settle(CYCLE_MS + 700);
        assert!(b.ended(CYCLE_MS + 700));
    }

    #[test]
    fn a_start_names_the_program_and_not_its_runtime() {
        use Subject::*;
        assert_eq!(subject("/Applications/Games/A B.app", ""), Some(Bundle("/Applications/Games/A B.app")));
        assert_eq!(subject("/Applications/L.app/LXE Shell", ""), Some(Bundle("/Applications/L.app")));
        assert_eq!(
            subject("/System/bin/wxe", "\"/System/bin/wxe\" /Users/a/My Files/WINWORD.EXE"),
            Some(File("/System/bin/wxe", "/Users/a/My Files/WINWORD.EXE"))
        );
        assert_eq!(subject("/System/bin/mxe", "mxe \"/a b.dmg\""), Some(File("/System/bin/mxe", "/a b.dmg")));
        assert_eq!(subject("/System/bin/axe", "axe open org.x.y"), Some(Package("org.x.y")));
        assert_eq!(subject("/System/bin/wxe", "wxe repair"), None);
        assert_eq!(subject("/System/bin/wxe", ""), None);
        assert_eq!(subject("/System/bin/ls", "ls /"), None);
    }

    #[test]
    fn a_start_takes_the_free_pin_or_the_group_but_no_single_window() {
        let item = |path: &str, tid, pinned, others: &[u32]| DockItem {
            bin_path: path.into(), tid, running: tid != 0, pinned, others: others.to_vec(), ..DockItem::default()
        };
        let mut items = vec![item("/a.app", 4, true, &[]), item("/b.app", 0, true, &[]), item("/c.app", 1, false, &[2, 3])];
        assert_eq!(slot(&items, "/a.app"), None);
        assert_eq!(slot(&items, "/b.app"), Some(1));
        assert_eq!(slot(&items, "/c.app"), Some(2));
        items[1].start = Some(Start { tid: 9, since: 0 });
        assert_eq!(slot(&items, "/b.app"), None);
    }
}
