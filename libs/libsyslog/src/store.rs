//! All messages in memory: the text once, and 24 bytes for each message.
//! Memory has a limit. Beyond it the oldest messages are left out.
use crate::{crash, explain, line, origin, Level, Note, Origin, Stamp};
use alloc::{string::String, vec::Vec};

/// Four files of the usual size take a quarter of it.
const MOST_TEXT: usize = 16 * 1024 * 1024;
/// One endless line must not fill the memory.
const LONGEST_LINE: usize = 8 * 1024;
const MOST_PROGRAMS: usize = 4096;

/// What stays the same when messages get new numbers, as the oldest are left
/// out, a report comes between them or the files are read again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    time: Stamp,
    hash: u32,
    len: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Record {
    pub time: Stamp,
    start: u32,
    len: u32,
    /// Of what makes two messages equal.
    hash: u32,
    program: u16,
    level: Level,
    origin: u8,
    note: u8,
}

impl Record {
    pub fn level(&self) -> Level {
        self.level
    }
    pub fn origin(&self) -> Origin {
        Origin::from_u8(self.origin)
    }
    pub fn note(&self) -> Note {
        Note::from_u8(self.note)
    }
    pub fn program_id(&self) -> u16 {
        self.program
    }
    /// Finds the message again after its number changed.
    pub fn key(&self) -> Key {
        Key { time: self.time, hash: self.hash, len: self.len }
    }
    pub fn is_crash(&self) -> bool {
        self.note() == Note::Crash
    }
}

struct OpenReport {
    time: Stamp,
    text: String,
}

pub struct Store {
    text: String,
    records: Vec<Record>,
    /// Names of the programs. The first is empty.
    programs: Vec<String>,
    /// A report whose end did not arrive yet.
    report: Option<OpenReport>,
    /// The end of the last piece, until the rest of its line arrives.
    rest: Vec<u8>,
    most_text: usize,
    /// How often old messages were left out, which moves all others.
    generation: u32,
}

impl Default for Store {
    fn default() -> Self {
        Self::with_limit(MOST_TEXT)
    }
}

impl Store {
    pub fn with_limit(most_text: usize) -> Self {
        Store {
            text: String::new(), records: Vec::new(), programs: alloc::vec![String::new()], report: None,
            rest: Vec::new(), most_text, generation: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn records(&self) -> &[Record] {
        &self.records
    }
    pub fn generation(&self) -> u32 {
        self.generation
    }
    pub fn text(&self, record: &Record) -> &str {
        self.text.get(record.start as usize..(record.start + record.len) as usize).unwrap_or("")
    }
    pub fn program(&self, record: &Record) -> &str {
        self.programs.get(record.program as usize).map_or("", |name| name)
    }
    /// Names with their number, in the order of the alphabet.
    pub fn programs(&self) -> Vec<(u16, &str)> {
        let mut all: Vec<_> = self.programs.iter().enumerate().skip(1).map(|(i, name)| (i as u16, name.as_str())).collect();
        all.sort_by_key(|(_, name)| name.to_lowercase());
        all
    }

    /// Takes a piece of the file. It may end in the middle of a line.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut bytes = bytes;
        while let Some(end) = bytes.iter().position(|&b| b == b'\n') {
            let (line, next) = (&bytes[..end], &bytes[end + 1..]);
            if self.rest.is_empty() {
                self.line(line);
            } else {
                let mut whole = core::mem::take(&mut self.rest);
                whole.extend_from_slice(&line[..line.len().min(LONGEST_LINE)]);
                self.line(&whole);
            }
            bytes = next;
        }
        let room = LONGEST_LINE.saturating_sub(self.rest.len());
        self.rest.extend_from_slice(&bytes[..bytes.len().min(room)]);
        self.shrink();
    }

    /// The file ended here and another one begins.
    pub fn end_of_file(&mut self) {
        let rest = core::mem::take(&mut self.rest);
        self.line(&rest);
    }

    fn line(&mut self, bytes: &[u8]) {
        let bytes = &bytes[..bytes.len().min(LONGEST_LINE)];
        // The separators of lists and other control characters have no place in a text.
        let clean = String::from_utf8_lossy(bytes);
        let clean: alloc::borrow::Cow<str> = if clean.bytes().any(|b| b < 0x20 && b != b'\t') {
            clean.chars().map(|c| if c < ' ' && c != '\t' { ' ' } else { c }).collect::<String>().into()
        } else {
            clean
        };
        let Some(line) = line::parse(&clean) else { return };
        if line.console && line.program.is_empty() {
            // Lines of the console end with a carriage return, which is a space by now.
            let text = line.text.trim_end();
            if text == crash::BEGIN {
                self.close_report();
                self.report = Some(OpenReport { time: line.time, text: String::new() });
                return;
            }
            if let Some(report) = &mut self.report {
                if text == crash::END {
                    return self.close_report();
                }
                if crash::belongs(text) && report.text.len() + text.len() < crash::MOST_BYTES {
                    report.text.extend([text, "\n"]);
                    return;
                }
            }
        }
        // The end of a report was lost, for example at a restart.
        if self.report.as_ref().is_some_and(|r| line.time.0.abs_diff(r.time.0) > 5) {
            self.close_report();
        }
        let origin = origin::of(line.console, line.program, line.text);
        let note = explain::note(line.console, line.program, line.text);
        self.push(line.time, line.level, origin, note, line.program, line.text, None);
    }

    fn close_report(&mut self) {
        let Some(report) = self.report.take().filter(|r| !r.text.is_empty()) else { return };
        let origin = crash::origin(&report.text);
        let name: String = crash::name(&report.text).into();
        self.push(report.time, Level::Error, origin, Note::Crash, &name, report.text.trim_end(), None);
    }

    /// A report that lies in a file of its own. It takes its place by its time.
    pub fn add_report(&mut self, time: Stamp, program: &str, origin: Origin, text: &str) {
        let mut end = text.len().min(crash::MOST_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let at = self.records.iter().rposition(|r| r.time <= time).map_or(0, |i| i + 1);
        self.push(time, Level::Error, origin, Note::Crash, program, &text[..end], Some(at));
    }

    #[allow(clippy::too_many_arguments)]
    fn push(&mut self, time: Stamp, level: Level, origin: Origin, note: Note, program: &str, text: &str, at: Option<usize>) {
        let program = self.program_number(program);
        // An explained message is the same one if the sentence is.
        let hash = if note == Note::None { hash(&[text]) } else { hash(&note.args(&self.programs[program as usize], text)) };
        let record = Record {
            time, start: self.text.len() as u32, len: text.len() as u32, hash, program, level, origin: origin as u8, note: note as u8,
        };
        self.text.push_str(text);
        match at {
            Some(at) if at < self.records.len() => {
                self.records.insert(at, record);
                self.generation += 1;
            }
            _ => self.records.push(record),
        }
    }

    fn program_number(&mut self, name: &str) -> u16 {
        // The last names are the likely ones, and there are few.
        if let Some(i) = self.programs.iter().position(|p| p == name) {
            return i as u16;
        }
        if self.programs.len() >= MOST_PROGRAMS {
            return 0;
        }
        self.programs.push(name.into());
        self.programs.len() as u16 - 1
    }

    /// Leaves out the older half as soon as there is too much.
    fn shrink(&mut self) {
        if self.text.len() <= self.most_text {
            return;
        }
        let mut kept = 0;
        let first = self.records.iter().rposition(|r| {
            kept += r.len as usize;
            kept > self.most_text / 2
        });
        self.records.drain(..first.map_or(0, |i| i + 1));
        let mut text = String::with_capacity(self.most_text / 2);
        for record in &mut self.records {
            let old = record.start as usize..(record.start + record.len) as usize;
            record.start = text.len() as u32;
            text.push_str(&self.text[old]);
        }
        self.text = text;
        self.generation += 1;
    }

    /// Whether two messages say the same.
    pub fn same(&self, a: &Record, b: &Record) -> bool {
        a.hash == b.hash && a.program == b.program && a.level == b.level && a.note == b.note && !a.is_crash()
            && if a.note() == Note::None {
                self.text(a) == self.text(b)
            } else {
                a.note().args(self.program(a), self.text(a)) == b.note().args(self.program(b), self.text(b))
            }
    }
}

/// FNV-1a.
fn hash(parts: &[&str]) -> u32 {
    parts.iter().flat_map(|p| p.bytes().chain([0xFF])).fold(0x811C_9DC5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn kernel(second: u32, text: &str) -> String {
        format!("[2026-12-31 10:00:{second:02}] KERN  [{}] {text}\n", second * 1000)
    }

    fn report(second: u32) -> String {
        let mut out = kernel(second, crash::BEGIN);
        for line in crash::tests::REPORT.lines() {
            out += &kernel(second, line);
        }
        out + &kernel(second, crash::END)
    }

    #[test]
    fn a_record_is_small() {
        assert!(core::mem::size_of::<Record>() <= 24);
    }

    #[test]
    fn pieces_of_any_size_give_the_same_messages() {
        let log = format!("[2026-12-31 10:00:00] INFO  logd: logging daemon started\n{}[2026-12-31 10:00:02] WARN  Mail: Grüße\n", report(1));
        let mut whole = Store::default();
        whole.feed(log.as_bytes());
        assert_eq!(whole.len(), 3);
        for size in [1, 2, 3, 7, 100] {
            let mut store = Store::default();
            log.as_bytes().chunks(size).for_each(|piece| store.feed(piece));
            let texts = |s: &Store| s.records().iter().map(|r| (s.program(r).to_string(), s.text(r).to_string())).collect::<Vec<_>>();
            assert_eq!(texts(&store), texts(&whole), "{size}");
        }
    }

    #[test]
    fn a_crash_is_one_entry_also_with_other_lines_in_between() {
        let mut store = Store::default();
        let log = report(1).replacen(&kernel(1, "  Stack trace:"), &(kernel(1, "AHCI: something") + &kernel(1, "  Stack trace:")), 1);
        store.feed(log.as_bytes());
        assert_eq!(store.len(), 2);
        let crash = &store.records()[1];
        assert!(crash.is_crash());
        assert_eq!((store.program(crash), crash.level(), crash.origin()), ("Notepad", Level::Error, Origin::Programs));
        assert!(store.text(crash).contains("#0:"));
    }

    #[test]
    fn a_report_without_end_does_not_swallow_the_rest() {
        let mut store = Store::default();
        store.feed((kernel(1, crash::BEGIN) + &kernel(1, "  Name:   \"A\"") + &kernel(20, "later")).as_bytes());
        assert_eq!(store.len(), 2);
        assert!(store.records()[0].is_crash());
        store.feed((kernel(21, crash::BEGIN) + &report(22)).as_bytes());
        assert_eq!(store.len(), 3, "an empty report is none");
    }

    #[test]
    fn reports_from_files_take_their_place() {
        let mut store = Store::default();
        store.feed((kernel(1, "a") + &kernel(9, "b")).as_bytes());
        store.add_report(Stamp::parse("2026-12-31 10:00:05").unwrap(), "DBeaver", Origin::Mac, "x");
        assert_eq!(store.program(&store.records()[1]), "DBeaver");
        store.add_report(Stamp(0), "Old", Origin::Mac, "x");
        assert_eq!(store.program(&store.records()[0]), "Old");
    }

    #[test]
    fn memory_stays_below_its_limit() {
        let mut store = Store::with_limit(10_000);
        for n in 0..5000 {
            store.feed(kernel(n % 60, &format!("message number {n}")).as_bytes());
            assert!(store.text.len() <= 10_100);
        }
        assert!(store.generation() > 0 && store.len() > 100);
        assert_eq!(store.text(store.records().last().unwrap()), "message number 4999");
        assert!(store.records().iter().all(|r| store.text(r).starts_with("message number ")));
    }

    #[test]
    fn garbage_does_no_harm() {
        let mut store = Store::default();
        let mut seed = 1u32;
        let noise: Vec<u8> = (0..200_000).map(|_| { seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345); (seed >> 16) as u8 }).collect();
        store.feed(&noise);
        store.feed(&alloc::vec![b'x'; 100_000]);
        assert!(store.rest.len() <= LONGEST_LINE);
        store.feed(b"\n[2026-12-31 10:00:00] INFO  a: \x1e\x1f\x00b\n");
        assert_eq!(store.text(store.records().last().unwrap()), "   b");
    }

    #[test]
    fn a_message_is_found_again_after_its_number_changed() {
        let mut store = Store::default();
        for second in 10..13 {
            store.feed(kernel(second, &alloc::format!("message {second}")).as_bytes());
        }
        let key = store.records()[1].key();
        let time = store.records()[0].time;
        store.add_report(time, "DBeaver", Origin::Mac, "report");
        assert!(store.records()[1].is_crash());
        let found: Vec<usize> = (0..store.len()).filter(|&i| store.records()[i].key() == key).collect();
        assert_eq!(found, [2]);
        assert_eq!(store.text(&store.records()[2]), "message 11");
    }

    #[test]
    fn a_crash_is_known_also_with_the_line_end_of_the_console() {
        let mut plain = Store::default();
        plain.feed(report(1).as_bytes());
        for end in ["\r\n", " \n", "\r \n"] {
            let mut store = Store::default();
            store.feed(report(1).replace('\n', end).as_bytes());
            assert_eq!(store.len(), 1, "{end:?}");
            let crash = &store.records()[0];
            assert!(crash.is_crash(), "{end:?}");
            assert_eq!(store.program(crash), "Notepad");
            assert_eq!(store.text(crash), plain.text(&plain.records()[0]), "{end:?}");
        }
    }

    #[test]
    fn a_false_alarm_is_known_also_with_the_line_end_of_the_console() {
        for end in ["\n", "\r\n", " \n", "\r \n"] {
            let mut store = Store::default();
            let text = "PERM: ensure_perm_dir: mkdir('/System/users') failed: PermissionDenied";
            store.feed(alloc::format!("[2026-12-31 20:21:30] KERN  [539316] {text}{end}").as_bytes());
            assert_eq!(store.records()[0].level(), Level::Technical, "{end:?}");
        }
    }
}
