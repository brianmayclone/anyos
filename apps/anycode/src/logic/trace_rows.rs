//! What a recording shows on the time axis: for each thread what it runs and
//! its system calls, for a driver also what happens to its device.
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::i18n::decimal;

use super::profile::{short_name, Call, EventKind, Places, Profile};
use crate::util::number::fixed;

/// More rows nobody looks through. The most active threads stay.
const MOST_THREADS: usize = 100;
/// If there are more, the shortest are left out.
const MOST_BARS: usize = 200_000;
/// Microseconds between samples that show one run.
const CLOSE: u64 = 2500;
/// See `anyos_std::debug::SEVERAL_CALLS`.
const SEVERAL: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Program,
    System,
    /// The driver under test, or what it calls.
    Driver,
    Call,
    /// Many different short ones.
    Several,
    /// A system call that never returned.
    Open,
    Event(EventKind),
    Memory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Thread(u32),
    Calls(u32),
    Memory,
    Registers,
    Interrupts,
    Messages,
    Mistakes,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub start: u64,
    pub end: u64,
    pub row: usize,
    pub kind: Kind,
    /// Index into `names`.
    pub name: Option<usize>,
    /// Equal calls without a pause in between.
    pub count: u32,
    /// Percent of the row.
    pub height: u32,
}

#[derive(Default)]
pub struct Rows {
    pub rows: Vec<Row>,
    pub names: Vec<String>,
    pub bars: Vec<Bar>,
}

#[derive(Default)]
struct Names {
    list: Vec<String>,
    known: BTreeMap<String, usize>,
}

impl Names {
    fn index(&mut self, name: String) -> usize {
        let list = &mut self.list;
        *self.known.entry(name).or_insert_with_key(|name| {
            list.push(name.clone());
            list.len() - 1
        })
    }
}

impl Rows {
    pub fn new(profile: &Profile, places: &Places) -> Self {
        let mut names = Names::default();
        let mut active: BTreeMap<u32, (u64, bool)> = BTreeMap::new();
        for sample in &profile.samples {
            active.entry(sample.thread).or_default().0 += sample.ticks as u64 * 1000;
        }
        for span in &profile.spans {
            let thread = active.entry(span.thread).or_default();
            *thread = (thread.0 + 1, true);
        }
        let mut threads: Vec<_> = active.into_iter().collect();
        threads.sort_by_key(|t| core::cmp::Reverse(t.1 .0));
        threads.truncate(MOST_THREADS);
        // The first thread of a program has the lowest number.
        threads.sort_by_key(|t| t.0);
        let mut out = Self::default();
        for (thread, (_, calls)) in threads {
            out.rows.push(Row::Thread(thread));
            if calls {
                out.rows.push(Row::Calls(thread));
            }
        }
        let place: BTreeMap<(u32, bool), usize> = (0..)
            .zip(&out.rows)
            .filter_map(|(i, row)| match row {
                Row::Thread(t) => Some(((*t, false), i)),
                Row::Calls(t) => Some(((*t, true), i)),
                _ => None,
            })
            .collect();
        out.running(profile, places, &place, &mut names);
        out.calls(profile, &place, &mut names);
        out.memory(profile, &mut names);
        out.events(profile, &mut names);
        if out.bars.len() > MOST_BARS {
            out.bars.sort_by_key(|b| core::cmp::Reverse(b.end - b.start));
            out.bars.truncate(MOST_BARS);
        }
        out.names = names.list;
        out
    }

    /// One bar as long as the same function runs.
    fn running(&mut self, profile: &Profile, places: &Places, place: &BTreeMap<(u32, bool), usize>, names: &mut Names) {
        let mut last: BTreeMap<usize, usize> = BTreeMap::new();
        for sample in &profile.samples {
            let Some(&row) = place.get(&(sample.thread, false)) else { continue };
            let start = sample.time.saturating_sub(sample.ticks as u64 * 1000);
            let kind = match (sample.of_driver(), sample.in_program()) {
                (true, _) => Kind::Driver,
                (_, true) => Kind::Program,
                _ => Kind::System,
            };
            let name = profile.innermost(sample, places).map(|p| names.index(short_name(&p.function)));
            if let Some(bar) = last.get(&row).and_then(|&i| self.bars.get_mut(i)) {
                if (bar.kind, bar.name) == (kind, name) && start <= bar.end + CLOSE {
                    bar.end = bar.end.max(sample.time);
                    continue;
                }
            }
            last.insert(row, self.bars.len());
            self.bars.push(Bar { start, end: sample.time, row, kind, name, count: 1, height: 100 });
        }
    }

    fn calls(&mut self, profile: &Profile, place: &BTreeMap<(u32, bool), usize>, names: &mut Names) {
        let known: BTreeMap<u32, &Call> = profile.calls.iter().map(|c| (c.number, c)).collect();
        for span in &profile.spans {
            let Some(&row) = place.get(&(span.thread, true)) else { continue };
            let name = known.get(&span.call).map_or_else(|| profile.call_name(span.call), |c| c.name.clone());
            let (kind, name) = match (span.open, span.call) {
                (true, _) => (Kind::Open, Some(name)),
                (_, SEVERAL) => (Kind::Several, None),
                _ => (Kind::Call, Some(name)),
            };
            let name = name.map(|name| names.index(name));
            self.bars.push(Bar { start: span.start, end: span.end, row, kind, name, count: span.count, height: 100 });
        }
    }

    /// As high as its share of the most memory that was used.
    fn memory(&mut self, profile: &Profile, names: &mut Names) {
        let most = profile.memory.iter().map(|m| m.1).max().unwrap_or(0);
        if most == 0 {
            return;
        }
        let row = self.rows.len();
        self.rows.push(Row::Memory);
        let mut looks = profile.memory.iter().peekable();
        while let Some(&(time, size)) = looks.next() {
            while looks.next_if(|m| m.1 == size).is_some() {}
            let end = looks.peek().map_or(profile.length(), |m| m.0 as u64 * 1000);
            let name = Some(names.index(memory(size)));
            let height = (size as u64 * 100).div_ceil(most as u64) as u32;
            self.bars.push(Bar { start: time as u64 * 1000, end, row, kind: Kind::Memory, name, count: 1, height });
        }
    }

    fn events(&mut self, profile: &Profile, names: &mut Names) {
        let row_of = |kind| match kind {
            EventKind::Read | EventKind::Write => Row::Registers,
            EventKind::Interrupt => Row::Interrupts,
            EventKind::Message => Row::Messages,
            EventKind::Mistake => Row::Mistakes,
        };
        for row in [Row::Registers, Row::Interrupts, Row::Messages, Row::Mistakes] {
            let mut events = profile.events.iter().filter(|e| row_of(e.kind) == row).peekable();
            if events.peek().is_none() {
                continue;
            }
            self.rows.push(row);
            for event in events {
                let name = (!event.text.is_empty()).then(|| names.index(event.text.clone()));
                let row = self.rows.len() - 1;
                self.bars.push(Bar { start: event.time, end: event.time, row, kind: Kind::Event(event.kind), name, count: event.count, height: 100 });
            }
        }
    }
}

/// KiB with a fitting unit.
fn memory(size: u32) -> String {
    match size {
        0..=1023 => format!("{size} KB"),
        _ => format!("{} MB", decimal(size as u64 * 10 / 1024)),
    }
}

/// A duration with a fitting unit.
pub fn duration(time: u64) -> String {
    match time {
        0..=999 => format!("{time} µs"),
        1000..=999_999 => format!("{} ms", decimal(time / 100)),
        _ => format!("{} s", fixed(time as f64 / 1e6, 2)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::profile::{tests::*, Place};
    use super::*;

    #[test]
    fn threads_calls_and_events_have_rows() {
        let samples = [
            sample(1000, 7, 1, u32::MAX, &[0x10]),
            sample(2000, 7, 1, u32::MAX, &[0x10]),
            sample(3000, 7, 1, 1, &[0x10]),
            sample(90_000, 7, 1, 1, &[0x10]),
            sample(4000, 8, 1, u32::MAX, &[0x99]),
        ];
        let spans = [span(100, 200, 7, 1, 3, 0), span(500, 9000, 7, 202, 1, 0)];
        let open = [span(500, 700, 7, 202, 1, 1), span(9500, 99_000, 7, 0, 1, 1), span(0, 9, 9, 60, 1, 1)];
        let data = [
            head(),
            block(1, &samples.concat()),
            block(8, &spans.concat()),
            block(9, &span(1, 2, 7, 3, 1, 1)),
            block(9, &open.concat()),
            block(10, b"7 main\n8 a worker\n"),
            block(7, b"50 read 10 0x8\n60 mistake - bad\n"),
        ]
        .concat();
        let profile = Profile::parse(&data).unwrap();
        assert_eq!((profile.names[&8].as_str(), profile.length()), ("a worker", 99_000));
        let places = Places::from([(0x10, alloc::vec![Place { function: "app::work".into(), ..Default::default() }])]);
        let rows = Rows::new(&profile, &places);
        assert_eq!(rows.rows, [Row::Thread(7), Row::Calls(7), Row::Thread(8), Row::Registers, Row::Mistakes]);
        let bars: Vec<_> = rows.bars.iter().map(|b| (b.row, b.start, b.end, b.kind, b.name.map(|n| rows.names[n].as_str()))).collect();
        assert_eq!(bars, [
            (0, 0, 2000, Kind::Program, Some("app::work")),
            (0, 2000, 3000, Kind::System, Some("app::work")),
            (0, 89_000, 90_000, Kind::System, Some("app::work")),
            (2, 3000, 4000, Kind::Program, None),
            (1, 100, 200, Kind::Call, Some("write")),
            (1, 500, 9000, Kind::Call, Some("futex")),
            // The earlier look at futex is no news, and nobody returns from exit.
            (1, 9500, 99_000, Kind::Open, Some("read")),
            (3, 50, 50, Kind::Event(EventKind::Read), Some("0x8")),
            (4, 60, 60, Kind::Event(EventKind::Mistake), Some("bad")),
        ]);
        assert_eq!(rows.bars[4].count, 3);
    }

    #[test]
    fn memory_has_a_row() {
        let look = |time: u32, size: u32| block(4, &[time.to_le_bytes(), size.to_le_bytes()].concat());
        let data = [head(), look(0, 512), look(50, 512), look(100, 2048), look(150, 1536)].concat();
        let rows = Rows::new(&Profile::parse(&data).unwrap(), &Places::new());
        assert_eq!(rows.rows, [Row::Memory]);
        let bars: Vec<_> = rows.bars.iter().map(|b| (b.start, b.end, b.height, rows.names[b.name.unwrap()].as_str())).collect();
        assert_eq!(bars, [(0, 100_000, 25, "512 KB"), (100_000, 150_000, 100, "2.0 MB"), (150_000, 150_000, 75, "1.5 MB")]);
    }

    #[test]
    fn durations_are_short() {
        let seen: Vec<_> = [7, 1500, 20_000, 1_250_000].into_iter().map(duration).collect();
        assert_eq!(seen, ["7 µs", "1.5 ms", "20.0 ms", "1.25 s"]);
    }
}
