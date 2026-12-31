//! A selection of the messages, with repeated ones combined. A view only
//! holds numbers. New messages extend it without looking at the old ones.
use crate::{Level, Note, Origin, Record, Stamp, Store};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    All,
    Crashes,
    From(Origin),
}

impl Section {
    pub fn holds(self, record: &Record) -> bool {
        match self {
            Section::All => true,
            Section::Crashes => record.is_crash(),
            Section::From(origin) => record.origin() == origin,
        }
    }
}

pub struct Filter {
    pub section: Section,
    pub least: Level,
    pub since: Option<Stamp>,
    pub program: Option<u16>,
    /// Lower case. Empty finds everything.
    query: String,
    /// Which sentences contain the search text, in the language of the user.
    sentences: Vec<bool>,
}

impl Default for Filter {
    fn default() -> Self {
        Filter { section: Section::All, least: Level::Info, since: None, program: None, query: String::new(), sentences: Vec::new() }
    }
}

impl Filter {
    /// `t` translates, so that people find what they read on the screen.
    pub fn search(&mut self, text: &str, t: &dyn Fn(&str) -> String) {
        self.query = text.trim().to_lowercase();
        self.sentences = crate::explain::NOTES.iter()
            .map(|note| !self.query.is_empty() && *note != Note::None && t(note.text()).to_lowercase().contains(&self.query))
            .collect();
    }

    pub fn searches(&self) -> bool {
        !self.query.is_empty()
    }

    pub fn accepts(&self, store: &Store, record: &Record) -> bool {
        self.section.holds(record)
            && record.level() >= self.least
            && self.since.is_none_or(|since| record.time >= since)
            && self.program.is_none_or(|program| record.program_id() == program)
            && (self.query.is_empty()
                || self.sentences.get(record.note() as usize) == Some(&true)
                || contains(store.program(record), &self.query)
                || contains(store.text(record), &self.query))
    }
}

/// `needle` is in lower case. Text without other letters needs no copy.
fn contains(text: &str, needle: &str) -> bool {
    if text.is_ascii() {
        let (text, needle) = (text.as_bytes(), needle.as_bytes());
        return text.len() >= needle.len() && text.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle));
    }
    text.to_lowercase().contains(needle)
}

/// Equal messages in one row. The numbers are those of the store.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    pub first: u32,
    pub last: u32,
    pub count: u32,
}

/// An equal message among so many rows before belongs to that row ...
const NEAR: usize = 8;
/// ... unless this many seconds passed since.
const PAUSE: u32 = 600;

#[derive(Default)]
pub struct View {
    groups: Vec<Group>,
    /// Messages of the store that were looked at.
    seen: usize,
    shown: usize,
    generation: u32,
    /// Every message gets a row of its own.
    pub separate: bool,
}

impl View {
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Messages in all rows together.
    pub fn messages(&self) -> usize {
        self.shown
    }

    pub fn clear(&mut self) {
        self.groups.clear();
        (self.seen, self.shown) = (0, 0);
    }

    /// Adds what is new in the store. Returns the first row that changed, or
    /// `None` if nothing did.
    pub fn update(&mut self, store: &Store, filter: &Filter) -> Option<usize> {
        let mut changed = None;
        if self.generation != store.generation() || self.seen > store.len() {
            self.clear();
            self.generation = store.generation();
            changed = Some(0);
        }
        for (at, record) in store.records().iter().enumerate().skip(self.seen) {
            if !filter.accepts(store, record) {
                continue;
            }
            self.shown += 1;
            let from = self.groups.len().saturating_sub(NEAR);
            let near = if self.separate { None } else {
                (from..self.groups.len()).rev().find(|&row| {
                    let last = &store.records()[self.groups[row].last as usize];
                    record.time.0.abs_diff(last.time.0) <= PAUSE && store.same(last, record)
                })
            };
            let row = match near {
                Some(row) => {
                    self.groups[row].last = at as u32;
                    self.groups[row].count += 1;
                    row
                }
                None => {
                    self.groups.push(Group { first: at as u32, last: at as u32, count: 1 });
                    self.groups.len() - 1
                }
            };
            changed = Some(changed.map_or(row, |c: usize| c.min(row)));
        }
        self.seen = store.len();
        changed
    }

    /// The row that counts this message.
    pub fn row_of(&self, store: &Store, key: crate::Key) -> Option<usize> {
        let at = store.records().iter().rposition(|r| r.key() == key)?;
        let record = &store.records()[at];
        self.groups.iter().rposition(|g| {
            let last = g.last as usize;
            last == at || (g.count > 1 && (g.first as usize..last).contains(&at) && store.same(&store.records()[last], record))
        })
    }

    /// The messages of a row, the newest first.
    pub fn members<'a>(&self, store: &'a Store, filter: &'a Filter, group: Group) -> impl Iterator<Item = &'a Record> + 'a {
        let range = store.records().get(group.first as usize..=group.last as usize).unwrap_or(&[]);
        let last = store.records().get(group.last as usize);
        let one = group.count == 1;
        range.iter().rev().filter(move |r| if one { last.is_some_and(|l| core::ptr::eq(l, *r)) } else { filter.accepts(store, r) && last.is_some_and(|l| store.same(l, r)) })
            .take(group.count as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(lines: &[(u32, &str)]) -> Store {
        let mut store = Store::default();
        for (second, text) in lines {
            store.feed(format!("[2026-12-31 {:02}:{:02}:{:02}] {text}\n", 10 + second / 3600, second / 60 % 60, second % 60).as_bytes());
        }
        store
    }

    fn rows(store: &Store, filter: &Filter) -> Vec<(String, u32)> {
        let mut view = View::default();
        view.update(store, filter);
        view.groups().iter().map(|g| (store.text(&store.records()[g.last as usize]).to_string(), g.count)).collect()
    }

    fn plain(text: &str) -> String {
        text.into()
    }

    #[test]
    fn equal_messages_become_one_row() {
        let store = store(&[(0, "WARN  a: x"), (1, "WARN  b: y"), (2, "WARN  a: x"), (3, "ERROR a: x"), (4, "WARN  a: x"), (2000, "WARN  a: x")]);
        let filter = Filter::default();
        assert_eq!(rows(&store, &filter), [("x".into(), 3), ("y".into(), 1), ("x".into(), 1), ("x".into(), 1)]);
        let mut view = View::default();
        view.update(&store, &filter);
        assert_eq!(view.messages(), 6);
        assert_eq!(view.members(&store, &filter, view.groups()[0]).count(), 3);
        assert_eq!(view.members(&store, &filter, view.groups()[1]).count(), 1);
        let mut view = View { separate: true, ..View::default() };
        view.update(&store, &filter);
        assert_eq!(view.groups().len(), 6);
    }

    #[test]
    fn a_flood_with_changing_numbers_is_one_row() {
        let lines: Vec<String> = (0..500).map(|n| format!("KERN  [{n}] [tcp-gap] port={n} rcv_nxt={}", n * 7)).collect();
        let store = store(&lines.iter().map(|l| (5, l.as_str())).collect::<Vec<_>>());
        let filter = Filter { least: Level::Technical, ..Filter::default() };
        assert_eq!(rows(&store, &filter).iter().map(|r| r.1).collect::<Vec<_>>(), [500]);
        assert!(rows(&store, &Filter::default()).is_empty());
    }

    #[test]
    fn filters_work_together() {
        let store = store(&[(0, "INFO  Mail: Grüße gesendet"), (60, "ERROR Mail: lost"), (61, "INFO  wxe: x"), (62, "KERN  [1] ntpd: sync failed")]);
        let mut filter = Filter::default();
        filter.search("GRÜSSE", &plain);
        assert_eq!(rows(&store, &filter).len(), 0, "ß and SS differ");
        filter.search(" grüße", &plain);
        assert_eq!(rows(&store, &filter).len(), 1);
        filter.search("uhr", &|s| if s.starts_with("The clock") { "Die Uhr ging nicht.".into() } else { s.into() });
        assert_eq!(rows(&store, &filter), [("sync failed".into(), 1)]);
        filter.search("", &plain);
        filter.section = Section::From(Origin::Windows);
        assert_eq!(rows(&store, &filter).len(), 1);
        filter = Filter { least: Level::Error, ..Filter::default() };
        assert_eq!(rows(&store, &filter), [("lost".into(), 1)]);
        filter = Filter { since: Stamp::parse("2026-12-31 10:01:01"), ..Filter::default() };
        assert_eq!(rows(&store, &filter).len(), 2);
        filter = Filter { program: store.programs().iter().find(|p| p.1 == "Mail").map(|p| p.0), ..Filter::default() };
        assert_eq!(rows(&store, &filter).len(), 2);
    }

    #[test]
    fn growing_step_by_step_gives_the_same_rows() {
        let lines: Vec<String> = (0..300).map(|n| format!("[2026-12-31 10:00:00] INFO  p{}: m{}\n", n % 3, n % 5)).collect();
        let (mut all, mut grown, filter) = (Store::default(), Store::default(), Filter::default());
        let mut view = View::default();
        for line in &lines {
            all.feed(line.as_bytes());
            grown.feed(line.as_bytes());
            assert!(view.update(&grown, &filter).is_some());
            assert_eq!(view.update(&grown, &filter), None);
        }
        let mut once = View::default();
        once.update(&all, &filter);
        assert_eq!(once.groups(), view.groups());
    }

    #[test]
    fn a_large_log_is_fast() {
        let mut store = Store::default();
        for n in 0..120_000u32 {
            store.feed(format!("[2026-12-31 10:{:02}:{:02}] KERN  [{n}] AHCI: port {n} said something of usual length\n", n / 60 % 60, n % 60).as_bytes());
        }
        let mut filter = Filter { least: Level::Technical, ..Filter::default() };
        filter.search("port 119999", &plain);
        let start = std::time::Instant::now();
        assert_eq!(rows(&store, &filter).len(), 1);
        assert!(start.elapsed().as_millis() < 2000, "{:?}", start.elapsed());
    }
}
