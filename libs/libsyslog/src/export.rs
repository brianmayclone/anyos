//! Writes a selection as text or JSON, piece by piece.
use crate::{Filter, Record, Store};
use alloc::{format, string::String};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Text,
    Json,
}

const PIECE: usize = 32 * 1024;

/// `notice` says in the file that it can hold personal details. `write`
/// returns false if the disk is full. Then the export ends with false.
pub fn export(store: &Store, filter: &Filter, form: Form, notice: &str, write: &mut dyn FnMut(&[u8]) -> bool) -> bool {
    let mut out = String::with_capacity(PIECE + 1024);
    match form {
        Form::Text => notice.lines().for_each(|line| out.extend(["# ", line, "\n"])),
        Form::Json => {
            out.push_str("{\n  \"notice\": ");
            quote(notice, &mut out);
            out.push_str(",\n  \"entries\": [");
        }
    }
    let mut first = true;
    for record in store.records().iter().filter(|r| filter.accepts(store, r)) {
        match form {
            Form::Text => text_entry(store, record, &mut out),
            Form::Json => {
                out.push_str(if first { "\n    " } else { ",\n    " });
                json_entry(store, record, &mut out);
            }
        }
        first = false;
        if out.len() >= PIECE {
            if !write(out.as_bytes()) {
                return false;
            }
            out.clear();
        }
    }
    if form == Form::Json {
        out.push_str(if first { "]\n}\n" } else { "\n  ]\n}\n" });
    }
    out.is_empty() || write(out.as_bytes())
}

/// Also what "Copy" puts into the clipboard.
pub fn text_entry(store: &Store, record: &Record, out: &mut String) {
    out.push_str(&format!("{}  {:<9}  {:<8}  ", record.time.text(), record.level().name(), record.origin().name()));
    if !store.program(record).is_empty() {
        out.extend([store.program(record), ": "]);
    }
    if record.is_crash() {
        out.push_str("quit unexpectedly");
        store.text(record).lines().for_each(|line| out.extend(["\n    ", line.trim_end()]));
    } else {
        out.push_str(store.text(record).trim());
    }
    out.push('\n');
}

fn json_entry(store: &Store, record: &Record, out: &mut String) {
    let entry = [
        ("time", record.time.text().replace(' ', "T")),
        ("level", record.level().name().into()),
        ("source", record.origin().name().into()),
        ("program", store.program(record).into()),
        ("message", store.text(record).into()),
    ];
    out.push('{');
    for (i, (key, value)) in entry.iter().enumerate() {
        out.extend([if i > 0 { ", \"" } else { "\"" }, key, "\": "]);
        quote(value, out);
    }
    if record.is_crash() {
        out.push_str(", \"crash\": true");
    }
    out.push('}');
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exported(log: &str, form: Form) -> String {
        let mut store = Store::default();
        store.feed(log.as_bytes());
        let mut out = Vec::new();
        assert!(export(&store, &Filter::default(), form, "Personal details.\nTake care.", &mut |b| { out.extend_from_slice(b); true }));
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn text_begins_with_the_notice() {
        let text = exported("[2026-12-31 10:00:00] WARN  Mail: a \"b\"\n", Form::Text);
        assert_eq!(text, "# Personal details.\n# Take care.\n2026-12-31 10:00:00  warning    programs  Mail: a \"b\"\n");
    }

    #[test]
    fn json_is_complete_and_escaped() {
        assert_eq!(exported("", Form::Json), "{\n  \"notice\": \"Personal details.\\nTake care.\",\n  \"entries\": []\n}\n");
        let json = exported("[2026-12-31 10:00:00] WARN  Mail: C:\\a \"b\"\tä\n[2026-12-31 10:00:01] INFO  b: c\n", Form::Json);
        assert!(json.contains(r#"{"time": "2026-12-31T10:00:00", "level": "warning", "source": "programs", "program": "Mail", "message": "C:\\a \"b\"\tä"},"#), "{json}");
        assert!(json.ends_with("\"message\": \"c\"}\n  ]\n}\n"));
    }

    #[test]
    fn a_full_disk_ends_the_export() {
        let mut store = Store::default();
        for n in 0..5000 {
            store.feed(format!("[2026-12-31 10:00:00] INFO  a: {n}\n").as_bytes());
        }
        let mut calls = 0;
        assert!(!export(&store, &Filter::default(), Form::Text, "", &mut |_| { calls += 1; false }));
        assert_eq!(calls, 1);
    }
}
