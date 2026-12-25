//! Talks to `anycode_database.py`, which reads and changes SQLite files.
use alloc::{string::String, vec::Vec};
use anyos_std::json::Value;

#[derive(Clone, PartialEq, Debug)]
pub enum Cell {
    Null,
    Text(String),
    /// Only the beginning of a text.
    Part(String),
    Bytes(i64),
}

impl Cell {
    fn read(value: &Value) -> Self {
        if let Some(text) = value.as_str() {
            Self::Text(text.into())
        } else if let Some(count) = value["bytes"].as_i64() {
            Self::Bytes(count)
        } else {
            value["part"].as_str().map_or(Self::Null, |text| Self::Part(text.into()))
        }
    }

    /// The text to change in the table. What a line cannot show stays as it is.
    pub fn editable(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Text(text) => !text.chars().any(char::is_control),
            _ => false,
        }
    }
}

/// Rows of a table or of a query.
#[derive(Default, Debug)]
pub struct Page {
    pub columns: Vec<String>,
    pub numbers: Vec<bool>,
    pub rows: Vec<Vec<Cell>>,
    keys: Vec<Value>,
    pub from: i64,
    pub more: bool,
    /// None if counting takes too long.
    pub count: Option<i64>,
    pub change: bool,
    /// Columns that are computed.
    pub fixed: Vec<bool>,
}

fn flags(value: &Value) -> Vec<bool> {
    value.as_array().map_or(Vec::new(), |all| all.iter().map(|one| one.as_bool() == Some(true)).collect())
}

fn list<T>(value: &Value, read: impl Fn(&Value) -> T) -> Vec<T> {
    value.as_array().map_or(Vec::new(), |all| all.iter().map(read).collect())
}

impl Page {
    fn read(value: &Value) -> Self {
        let columns = list(&value["columns"], |name| String::from(name.as_str().unwrap_or("")));
        let mut rows = list(&value["rows"], |row| list(row, Cell::read));
        rows.iter_mut().for_each(|row| row.resize(columns.len(), Cell::Null));
        Self {
            numbers: flags(&value["numbers"]),
            rows,
            keys: list(&value["keys"], Value::clone),
            from: value["from"].as_i64().unwrap_or(0),
            more: value["more"].as_bool() == Some(true),
            count: value["count"].as_i64(),
            change: value["change"].as_bool() == Some(true),
            fixed: flags(&value["fixed"]),
            columns,
        }
    }

    pub fn may_change(&self, row: usize, column: usize) -> bool {
        self.change && self.fixed.get(column) != Some(&true) && self.rows.get(row).and_then(|r| r.get(column)).is_some_and(Cell::editable)
    }

    /// Puts the first row of `new` in place of `row`, or at the end.
    pub fn put(&mut self, row: Option<usize>, new: Page) -> bool {
        let (Some(cells), Some(key)) = (new.rows.into_iter().next(), new.keys.into_iter().next()) else { return false };
        if cells.len() != self.columns.len() {
            return false;
        }
        match row {
            Some(row) if row < self.rows.len() && row < self.keys.len() => {
                self.rows[row] = cells;
                self.keys[row] = key;
            }
            Some(_) => return false,
            None => {
                self.rows.push(cells);
                self.keys.push(key);
                self.count = self.count.map(|count| count + 1);
            }
        }
        true
    }
}

#[derive(Debug)]
pub struct Table {
    pub name: String,
    pub view: bool,
    pub columns: Vec<Column>,
}

#[derive(Debug)]
pub struct Column {
    pub name: String,
    pub kind: String,
    pub key: bool,
}

/// What was asked for. The answer comes with it.
#[derive(Clone, PartialEq, Debug)]
pub enum Order {
    Tables,
    Show,
    Run,
    Set(usize),
    Add,
    Delete,
    Export,
}

#[derive(Debug)]
pub enum Event {
    Ready { writable: bool },
    Failed(String),
    Tables(Vec<Table>),
    Page(Page),
    Ran { page: Option<Page>, changed: i64, done: i64, ms: i64 },
    Changed(usize, Page),
    Added(Page),
    Deleted(i64),
    /// A piece of the exported text.
    Part(String),
    Exported(i64),
    Error { order: Order, text: String, line: Option<u32> },
}

/// Where the rows come from.
pub enum Source<'a> {
    Table(&'a str),
    Query(&'a str),
}

#[derive(Default)]
pub struct Session {
    pub outgoing: Vec<u8>,
    pub ready: bool,
    /// Changes wait for COMMIT or ROLLBACK.
    pub open: bool,
    rest: Vec<u8>,
    number: i64,
    pending: Vec<(i64, Order)>,
}

impl Session {
    pub fn new(file: &str) -> Self {
        let mut new = Self::default();
        new.send(&[("open", file.into())]);
        new
    }

    fn send(&mut self, entries: &[(&str, Value)]) {
        let mut message = Value::new_object();
        for (key, value) in entries {
            message.set(key, value.clone());
        }
        self.outgoing.extend_from_slice(message.to_json_string().as_bytes());
        self.outgoing.push(b'\n');
    }

    fn order(&mut self, order: Order, name: &str, more: &[(&str, Value)]) {
        self.number += 1;
        let mut entries = alloc::vec![("id", Value::from(self.number)), ("do", name.into())];
        entries.extend_from_slice(more);
        self.send(&entries);
        self.pending.push((self.number, order));
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn interrupt(&mut self) {
        if self.busy() {
            self.send(&[("interrupt", true.into())]);
        }
    }

    pub fn tables(&mut self) {
        self.order(Order::Tables, "tables", &[]);
    }

    pub fn show(&mut self, table: &str, from: i64, by: Option<(&str, bool)>) {
        let mut more = alloc::vec![("table", Value::from(table)), ("from", from.into())];
        if let Some((column, down)) = by {
            more.extend([("order", column.into()), ("down", down.into())]);
        }
        self.order(Order::Show, "show", &more);
    }

    pub fn run(&mut self, sql: &str) {
        self.order(Order::Run, "run", &[("sql", sql.into())]);
    }

    pub fn set(&mut self, table: &str, page: &Page, row: usize, column: usize, value: Option<&str>) {
        let (Some(key), Some(name)) = (page.keys.get(row), page.columns.get(column)) else { return };
        let value = value.map_or(Value::Null, Value::from);
        self.order(Order::Set(row), "set", &[("table", table.into()), ("key", key.clone()), ("column", name.as_str().into()), ("value", value)]);
    }

    pub fn add(&mut self, table: &str) {
        self.order(Order::Add, "add", &[("table", table.into())]);
    }

    pub fn delete(&mut self, table: &str, page: &Page, rows: &[usize]) {
        let mut keys = Value::new_array();
        rows.iter().filter_map(|row| page.keys.get(*row)).for_each(|key| keys.push(key.clone()));
        self.order(Order::Delete, "delete", &[("table", table.into()), ("keys", keys)]);
    }

    pub fn export(&mut self, source: Source) {
        let what = match source {
            Source::Table(name) => ("table", name.into()),
            Source::Query(sql) => ("sql", sql.into()),
        };
        self.order(Order::Export, "csv", &[what]);
    }

    pub fn receive(&mut self, data: &[u8]) -> Vec<Event> {
        self.rest.extend_from_slice(data);
        let mut events = Vec::new();
        let mut from = 0;
        while let Some(length) = self.rest[from..].iter().position(|b| *b == b'\n') {
            let message = core::str::from_utf8(&self.rest[from..from + length]).ok().and_then(|line| Value::parse(line).ok());
            from += length + 1;
            events.extend(message.and_then(|message| self.take(&message)));
        }
        self.rest.drain(..from);
        events
    }

    fn take(&mut self, message: &Value) -> Option<Event> {
        if message["ready"].as_str().is_some() {
            self.ready = true;
            return Some(Event::Ready { writable: message["writable"].as_bool() == Some(true) });
        }
        if let Some(reason) = message["failed"].as_str() {
            return Some(Event::Failed(reason.into()));
        }
        let id = message["id"].as_i64()?;
        if let Some(part) = message["part"].as_str() {
            return Some(Event::Part(part.into()));
        }
        let at = self.pending.iter().position(|one| one.0 == id)?;
        let order = self.pending.remove(at).1;
        if let Some(open) = message["open"].as_bool() {
            self.open = open;
        }
        if let Some(text) = message["error"].as_str() {
            return Some(Event::Error { order, text: text.into(), line: message["line"].as_i64().map(|line| line as u32) });
        }
        let number = |name: &str| message[name].as_i64().unwrap_or(0);
        Some(match order {
            Order::Tables => Event::Tables(list(&message["tables"], |table| Table {
                name: table["name"].as_str().unwrap_or("").into(),
                view: table["view"].as_bool() == Some(true),
                columns: list(&table["columns"], |column| Column {
                    name: column["name"].as_str().unwrap_or("").into(),
                    kind: column["type"].as_str().unwrap_or("").into(),
                    key: column["key"].as_bool() == Some(true),
                }),
            })),
            Order::Show => Event::Page(Page::read(message)),
            Order::Run => Event::Ran {
                page: message["columns"].is_array().then(|| Page::read(message)),
                changed: number("changed"),
                done: number("done"),
                ms: number("ms"),
            },
            Order::Set(row) => Event::Changed(row, Page::read(message)),
            Order::Add => Event::Added(Page::read(message)),
            Order::Delete => Event::Deleted(number("changed")),
            Order::Export => Event::Exported(number("count")),
        })
    }
}

/// Whether the file is a database, by its name and how it begins.
pub fn is_database(name: &str, begin: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    if begin.is_empty() {
        // A new one has no content yet.
        return [".db", ".sqlite", ".sqlite3", ".db3"].iter().any(|end| name.ends_with(end));
    }
    begin.starts_with(b"SQLite format 3\0")
}

/// A name as SQL writes it.
pub fn quoted(name: &str) -> String {
    let simple = !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    // Names like "order" have a meaning of their own.
    if simple && !crate::logic::language::is_sql_word(name) {
        return name.into();
    }
    alloc::format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(session: &mut Session) -> String {
        String::from_utf8(core::mem::take(&mut session.outgoing)).unwrap()
    }

    const SHOWN: &[u8] = b"{\"id\":1,\"columns\":[\"id\",\"name\"],\"numbers\":[true,false],\"rows\":[[\"1\",null],[\"2\",{\"bytes\":3}]],\"keys\":[[1],[2]],\"count\":2,\"more\":false,\"change\":true,\"fixed\":[true,false]}\n";

    fn page() -> (Session, Page) {
        let mut session = Session::new("/a b.db");
        assert_eq!(sent(&mut session), "{\"open\":\"/a b.db\"}\n");
        assert!(matches!(session.receive(b"{\"ready\":\"3.40.1\",\"writable\":true}\n")[..], [Event::Ready { writable: true }]));
        session.show("t", 0, Some(("name", true)));
        assert_eq!(sent(&mut session), "{\"id\":1,\"do\":\"show\",\"table\":\"t\",\"from\":0,\"order\":\"name\",\"down\":true}\n");
        // Answers arrive in pieces.
        assert!(session.receive(&SHOWN[..40]).is_empty() && session.busy());
        let Some(Event::Page(page)) = session.receive(&SHOWN[40..]).pop() else { panic!() };
        assert!(!session.busy());
        (session, page)
    }

    #[test]
    fn rows_are_shown_and_changed() {
        let (mut session, mut page) = page();
        assert_eq!(page.rows[1], [Cell::Text("2".into()), Cell::Bytes(3)]);
        assert_eq!([page.may_change(0, 0), page.may_change(0, 1), page.may_change(1, 1), page.may_change(9, 1)], [false, true, false, false]);
        session.set("t", &page, 1, 1, Some("ü"));
        session.set("t", &page, 0, 1, None);
        session.delete("t", &page, &[1, 0]);
        assert_eq!(sent(&mut session), "{\"id\":2,\"do\":\"set\",\"table\":\"t\",\"key\":[2],\"column\":\"name\",\"value\":\"ü\"}\n{\"id\":3,\"do\":\"set\",\"table\":\"t\",\"key\":[1],\"column\":\"name\",\"value\":null}\n{\"id\":4,\"do\":\"delete\",\"table\":\"t\",\"keys\":[[2],[1]]}\n");
        let mut events = session.receive("{\"id\":2,\"columns\":[\"id\",\"name\"],\"rows\":[[\"2\",\"ü\"]],\"keys\":[[2]]}\n{\"id\":3,\"error\":\"NOT NULL\"}\n{\"id\":4,\"changed\":2}\n".as_bytes());
        assert!(matches!(&events[1..], [Event::Error { order: Order::Set(0), line: None, .. }, Event::Deleted(2)]));
        let Event::Changed(1, row) = events.remove(0) else { panic!() };
        assert!(page.put(Some(1), row) && page.may_change(1, 1));
        assert!(!page.put(None, Page::default()));
    }

    #[test]
    fn queries_run_and_stop() {
        let (mut session, _) = page();
        session.interrupt();
        assert!(sent(&mut session).is_empty());
        session.run("SELECT 1");
        session.interrupt();
        assert_eq!(sent(&mut session), "{\"id\":2,\"do\":\"run\",\"sql\":\"SELECT 1\"}\n{\"interrupt\":true}\n");
        assert!(matches!(&session.receive(b"{\"id\":2,\"error\":\"interrupted\",\"line\":3,\"open\":true}\n")[..], [Event::Error { order: Order::Run, line: Some(3), .. }]));
        assert!(session.open);
        session.run("DELETE FROM t; COMMIT");
        assert!(matches!(&session.receive(b"{\"id\":3,\"changed\":4,\"done\":2,\"ms\":1,\"open\":false}\n")[..], [Event::Ran { page: None, changed: 4, done: 2, ms: 1 }]));
        assert!(!session.open);
        session.export(Source::Table("t"));
        assert!(matches!(&session.receive(b"{\"id\":4,\"part\":\"a\"}\n{\"id\":4,\"count\":1}\n")[..], [Event::Part(_), Event::Exported(1)]));
    }

    #[test]
    fn databases_and_names() {
        assert!(is_database("a.DB", b"") && is_database("cookies", b"SQLite format 3\0.."));
        assert!(!is_database("a.db", b"text") && !is_database("a.txt", b""));
        assert_eq!([quoted("person"), quoted("order"), quoted("a \"b"), quoted("1a")], ["person", "\"order\"", "\"a \"\"b\"", "\"1a\""]);
    }
}
