//! Notebooks: cells of code and text with what the code has put out. The file
//! is the JSON of Jupyter, format 4. What Studio does not know stays in it.
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Code,
    Text,
    /// Is kept, but neither run nor formatted.
    Raw,
}

pub struct Cell {
    /// Number of the cell while the notebook is open.
    pub key: u32,
    pub kind: Kind,
    pub source: String,
    pub outputs: Vec<Value>,
    /// What stands in the brackets.
    pub count: Option<i64>,
    /// The next output replaces those that are there.
    stale: bool,
    raw: Value,
}

pub struct Notebook {
    raw: Value,
    pub cells: Vec<Cell>,
    next: u32,
    /// Outputs that the program may change later: name, cell, place.
    names: Vec<(String, u32, usize)>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Shown {
    Text(String),
    Error(String),
    Table(Table),
    /// A file, for example PNG.
    Picture(Vec<u8>),
    Markdown(String),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Table {
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// Text is one string or a list of its lines.
fn text(value: &Value) -> String {
    match value.as_array() {
        Some(lines) => lines.iter().filter_map(Value::as_str).collect(),
        None => String::from(value.as_str().unwrap_or("")),
    }
}

fn lines(text: &str) -> Value {
    Value::Array(text.split_inclusive('\n').map(Value::from).collect())
}

fn object(entries: &[(&str, Value)]) -> Value {
    let mut out = Value::new_object();
    for (key, value) in entries {
        out.set(key, value.clone());
    }
    out
}

impl Notebook {
    pub fn new() -> Self {
        let python = object(&[("display_name", "Python 3".into()), ("language", "python".into()), ("name", "python3".into())]);
        let metadata = object(&[("kernelspec", python), ("language_info", object(&[("name", "python".into())]))]);
        let raw = object(&[("cells", Value::new_array()), ("metadata", metadata), ("nbformat", 4.into()), ("nbformat_minor", 5.into())]);
        let mut book = Self { raw, cells: Vec::new(), next: 1, names: Vec::new() };
        book.insert(0, Kind::Code);
        book
    }

    /// None if it is no notebook, or one of an older format.
    pub fn read(file: &str) -> Option<Self> {
        if file.trim().is_empty() {
            return Some(Self::new());
        }
        let mut raw = Value::parse(file).ok()?;
        if raw["nbformat"].as_i64()? != 4 {
            return None;
        }
        let mut book = Self { raw: Value::Null, cells: Vec::new(), next: 1, names: Vec::new() };
        for cell in raw["cells"].as_array()? {
            let kind = match cell["cell_type"].as_str()? {
                "code" => Kind::Code,
                "markdown" => Kind::Text,
                _ => Kind::Raw,
            };
            let outputs = cell["outputs"].as_array().cloned().unwrap_or_default();
            let count = cell["execution_count"].as_i64();
            let mut rest = cell.clone();
            rest.as_object_mut()?.remove("outputs");
            book.cells.push(Cell { key: book.next, kind, source: text(&cell["source"]), outputs, count, stale: false, raw: rest });
            book.next += 1;
        }
        raw.set("cells", Value::new_array());
        book.raw = raw;
        if book.cells.is_empty() {
            book.insert(0, Kind::Code);
        }
        Some(book)
    }

    pub fn write(&self) -> String {
        let mut raw = self.raw.clone();
        let cells = self.cells.iter().map(|cell| {
            let mut out = cell.raw.clone();
            let kind = match cell.kind {
                Kind::Code => "code",
                Kind::Text => "markdown",
                Kind::Raw => "raw",
            };
            if cell.kind != Kind::Raw || out["cell_type"].is_null() {
                out.set("cell_type", kind.into());
            }
            if cell.kind == Kind::Code {
                out.set("execution_count", cell.count.map_or(Value::Null, Value::from));
                out.set("outputs", Value::Array(cell.outputs.clone()));
            } else if let Some(out) = out.as_object_mut() {
                out.remove("execution_count");
            }
            if text(&out["source"]) != cell.source || out["source"].is_null() {
                out.set("source", lines(&cell.source));
            }
            out
        });
        raw.set("cells", Value::Array(cells.collect()));
        raw.to_json_string_indent(1) + "\n"
    }

    /// Whether the code is Python. Files without a language count as such.
    pub fn is_python(&self) -> bool {
        let metadata = &self.raw["metadata"];
        let named = metadata["language_info"]["name"].as_str().or(metadata["kernelspec"]["language"].as_str());
        named.is_none_or(|name| name.eq_ignore_ascii_case("python") || name.eq_ignore_ascii_case("ipython"))
    }

    pub fn place(&self, key: u32) -> Option<usize> {
        self.cells.iter().position(|cell| cell.key == key)
    }

    pub fn cell(&mut self, key: u32) -> Option<&mut Cell> {
        self.cells.iter_mut().find(|cell| cell.key == key)
    }

    pub fn insert(&mut self, at: usize, kind: Kind) -> u32 {
        let key = self.next;
        self.next += 1;
        let mut raw = object(&[("metadata", Value::new_object())]);
        // Since 4.5 every cell has a name of its own.
        if self.raw["nbformat_minor"].as_i64().unwrap_or(0) >= 5 {
            let taken = |name: &str| self.cells.iter().any(|cell| cell.raw["id"].as_str() == Some(name));
            let name = (self.cells.len() + 1..).map(|n| format!("cell-{n}")).find(|name| !taken(name));
            raw.set("id", name.unwrap_or_default().as_str().into());
        }
        let at = at.min(self.cells.len());
        self.cells.insert(at, Cell { key, kind, source: String::new(), outputs: Vec::new(), count: None, stale: false, raw });
        key
    }

    pub fn remove(&mut self, key: u32) {
        self.cells.retain(|cell| cell.key != key);
        self.names.retain(|name| name.1 != key);
    }

    pub fn turn(&mut self, key: u32, kind: Kind) {
        self.empty(key);
        if let Some(cell) = self.cell(key) {
            cell.kind = kind;
            cell.count = None;
        }
    }

    /// Takes away what the cell has put out.
    pub fn empty(&mut self, key: u32) {
        self.names.retain(|name| name.1 != key);
        if let Some(cell) = self.cell(key) {
            cell.outputs.clear();
            cell.stale = false;
        }
    }

    pub fn clear(&mut self, key: u32, wait: bool) {
        match self.cell(key) {
            Some(cell) if wait => cell.stale = true,
            _ => self.empty(key),
        }
    }

    pub fn put(&mut self, key: u32, output: Value, name: Option<&str>) {
        if self.cell(key).is_some_and(|cell| cell.stale) {
            self.empty(key);
        }
        let Some(cell) = self.cell(key) else { return };
        let stream = output["output_type"].as_str() == Some("stream");
        if let Some(last) = cell.outputs.last_mut().filter(|last| {
            stream && last["output_type"].as_str() == Some("stream") && last["name"].as_str() == output["name"].as_str()
        }) {
            let whole = text(&last["text"]) + &text(&output["text"]);
            last.set("text", lines(&overwritten(&whole)));
            return;
        }
        cell.outputs.push(stored(output));
        let at = cell.outputs.len() - 1;
        if let Some(name) = name {
            self.names.push((String::from(name), key, at));
        }
    }

    /// The program changes something it has shown before.
    pub fn update(&mut self, name: &str, output: Value) -> Vec<u32> {
        let places: Vec<(u32, usize)> = self.names.iter().filter(|n| n.0 == name).map(|n| (n.1, n.2)).collect();
        for (key, at) in &places {
            if let Some(old) = self.cell(*key).and_then(|cell| cell.outputs.get_mut(*at)) {
                old.set("data", stored(output.clone())["data"].clone());
            }
        }
        places.into_iter().map(|place| place.0).collect()
    }
}

/// Long text is kept line by line, so that versions of a file can be compared.
fn stored(mut output: Value) -> Value {
    if output["output_type"].as_str() == Some("stream") {
        let whole = overwritten(&text(&output["text"]));
        output.set("text", lines(&whole));
    }
    if let Some(data) = output.as_object_mut().and_then(|o| o.get_mut("data")).and_then(Value::as_object_mut) {
        let split: Vec<(String, Value)> = data
            .iter()
            .filter(|(kind, value)| (kind.starts_with("text/") || *kind == "image/svg+xml") && value.is_string())
            .map(|(kind, value)| (String::from(kind), lines(value.as_str().unwrap_or(""))))
            .collect();
        for (kind, value) in split {
            data.insert(kind, value);
        }
    }
    output
}

/// Progress bars go back to the start of their line and write over it.
fn overwritten(text: &str) -> String {
    if !text.contains('\r') {
        return String::from(text);
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (line, end) = match line.strip_suffix('\n') {
            Some(line) => (line.trim_end_matches('\r'), "\n"),
            None => (line, ""),
        };
        // At the very end the next text decides.
        let body = line.trim_end_matches('\r');
        out.push_str(body.rsplit('\r').next().unwrap_or(""));
        out.push_str(&line[body.len()..]);
        out.push_str(end);
    }
    out
}

/// Without the codes that colour a terminal.
fn uncoloured(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        match c {
            '\x1b' => {
                if rest.next() == Some('[') {
                    rest.by_ref().find(|c| ('@'..='~').contains(c));
                }
            }
            '\r' | '\0' => {}
            c => out.push(c),
        }
    }
    out
}

/// The best form of an output that can be drawn. None for one without content.
pub fn shown(output: &Value) -> Option<Shown> {
    let ready = |text: String| {
        let text = uncoloured(&text);
        let text = text.trim_end_matches('\n');
        (!text.is_empty()).then(|| String::from(text))
    };
    match output["output_type"].as_str()? {
        "stream" => ready(text(&output["text"])).map(Shown::Text),
        "error" => {
            let trace: Vec<&str> = output["traceback"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let trace = match trace.is_empty() {
                true => format!("{}: {}", output["ename"].as_str().unwrap_or("Error"), output["evalue"].as_str().unwrap_or("")),
                false => trace.join("\n"),
            };
            if output["ename"].as_str() == Some("KeyboardInterrupt") {
                return Some(Shown::Error("KeyboardInterrupt".into()));
            }
            // The line of dashes and the title below it say nothing the end does not.
            let mut trace = uncoloured(&trace);
            if trace.starts_with("-----") {
                let start = trace.match_indices('\n').nth(1).map_or(0, |found| found.0 + 1);
                trace.replace_range(..start, "");
            }
            ready(trace).map(Shown::Error)
        }
        _ => {
            let data = &output["data"];
            for kind in ["image/png", "image/jpeg", "image/gif"] {
                if data[kind].is_null() {
                    continue;
                }
                let picture = super::page_files::base64_decode(text(&data[kind]).as_bytes());
                if !picture.is_empty() {
                    return Some(Shown::Picture(picture));
                }
            }
            if let Some(table) = table(&text(&data["text/html"])) {
                return Some(Shown::Table(table));
            }
            if !data["text/markdown"].is_null() {
                return ready(text(&data["text/markdown"])).map(Shown::Markdown);
            }
            ready(text(&data["text/plain"])).map(Shown::Text)
        }
    }
}

/// The table of an HTML text that has exactly one, with one line of titles.
/// Joined cells are better read as text.
fn table(html: &str) -> Option<Table> {
    let start = html.find("<table")?;
    let end = html.find("</table>")?;
    let body = html.get(start..end)?;
    if html[end + 8..].contains("<table") || body.contains("colspan") || body.contains("rowspan") {
        return None;
    }
    let mut table = Table::default();
    let mut heads = 0;
    for row in body.split("<tr").skip(1) {
        let row = row.split("</tr>").next()?;
        let mut cells = Vec::new();
        let mut title = true;
        let mut rest = row;
        while let Some(at) = rest.find("<t") {
            rest = &rest[at + 2..];
            let kind = rest.chars().next()?;
            if kind != 'h' && kind != 'd' {
                continue;
            }
            title &= kind == 'h';
            let from = rest.find('>')? + 1;
            let to = rest.find(if kind == 'h' { "</th>" } else { "</td>" })?;
            cells.push(words(rest.get(from..to)?));
            rest = &rest[to..];
        }
        if title && table.rows.is_empty() {
            heads += 1;
            table.head = cells;
        } else {
            table.rows.push(cells);
        }
    }
    let even = table.rows.iter().all(|row| row.len() == table.head.len());
    (heads == 1 && !table.rows.is_empty() && even).then_some(table)
}

/// The text of a piece of HTML.
fn words(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if inside => {}
            '\n' | '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    for (name, sign) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#x27;", "'"), ("&#39;", "'"), ("&nbsp;", " "), ("&amp;", "&")] {
        out = out.replace(name, sign);
    }
    String::from(out.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    const FILE: &str = r##"{
 "cells": [
  {
   "cell_type": "markdown",
   "id": "a1",
   "metadata": {"tags": ["x"]},
   "source": ["# Title\n", "text"]
  },
  {
   "cell_type": "code",
   "execution_count": 7,
   "id": "b2",
   "metadata": {},
   "outputs": [
    {"data": {"application/json": {"v": 0.30000000000000004, "big": 1e300}, "text/plain": ["a\n", "b"]}, "execution_count": 7, "metadata": {}, "output_type": "execute_result"}
   ],
   "source": "print(1)"
  },
  {"cell_type": "raw", "id": "c3", "metadata": {}, "source": []}
 ],
 "metadata": {"kernelspec": {"display_name": "ü", "language": "python", "name": "python3"}, "own": null},
 "nbformat": 4,
 "nbformat_minor": 5
}"##;

    fn stream(name: &str, text: &str) -> Value {
        object(&[("output_type", "stream".into()), ("name", name.into()), ("text", text.into())])
    }

    fn data(kind: &str, value: &str) -> Value {
        object(&[("output_type", "display_data".into()), ("data", object(&[(kind, value.into())])), ("metadata", Value::new_object())])
    }

    #[test]
    fn what_was_read_is_written_again() {
        let book = Notebook::read(FILE).unwrap();
        assert_eq!(book.cells.iter().map(|c| c.kind).collect::<Vec<_>>(), [Kind::Text, Kind::Code, Kind::Raw]);
        assert_eq!((book.cells[0].source.as_str(), book.cells[1].count), ("# Title\ntext", Some(7)));
        let old = Value::parse(FILE).unwrap();
        let new = Value::parse(&book.write()).unwrap();
        assert_eq!(new["metadata"].to_json_string(), old["metadata"].to_json_string());
        for (new, old) in new["cells"].as_array().unwrap().iter().zip(old["cells"].as_array().unwrap()) {
            for (key, value) in old.as_object().unwrap().iter() {
                assert_eq!(new[key].to_json_string(), value.to_json_string(), "{key}");
            }
        }
        let text = book.write();
        assert!(text.contains("0.30000000000000004") && text.contains('ü') && text.ends_with("}\n"));
        // Numbers of every size stay the same.
        let big = Value::parse(&text).unwrap();
        assert_eq!(big["cells"][1]["outputs"][0]["data"]["application/json"]["big"].as_f64(), Some(1e300));
    }

    #[test]
    fn other_files_are_refused() {
        assert!(Notebook::read("{}").is_none() && Notebook::read("x").is_none());
        assert!(Notebook::read(r#"{"nbformat": 3, "worksheets": []}"#).is_none());
        assert_eq!(Notebook::read(" \n").unwrap().cells.len(), 1);
        assert!(Notebook::new().is_python() && Notebook::read(FILE).unwrap().is_python());
        assert!(!Notebook::read(r#"{"nbformat": 4, "cells": [], "metadata": {"language_info": {"name": "R"}}}"#).unwrap().is_python());
    }

    #[test]
    fn cells_are_changed() {
        let mut book = Notebook::read(FILE).unwrap();
        let key = book.insert(1, Kind::Code);
        book.cell(key).unwrap().source = "a\nb\n".into();
        book.turn(2, Kind::Text);
        book.remove(1);
        let new = Value::parse(&book.write()).unwrap();
        assert_eq!(new["cells"][0]["source"].to_json_string(), r#"["a\n","b\n"]"#);
        assert_eq!(new["cells"][0]["id"].as_str(), Some("cell-4"));
        assert!(new["cells"][0]["execution_count"].is_null() && new["cells"][0]["outputs"].is_array());
        let turned = new["cells"][1].as_object().unwrap();
        assert!(!turned.contains_key("outputs") && !turned.contains_key("execution_count"));
        for _ in 0..30 {
            book.insert(0, Kind::Code);
        }
        let ids: Vec<String> = book.cells.iter().map(|c| c.raw["id"].as_str().unwrap().into()).collect();
        assert!(ids.iter().all(|id| ids.iter().filter(|other| *other == id).count() == 1));
    }

    #[test]
    fn output_is_joined_and_replaced() {
        let mut book = Notebook::new();
        book.put(1, stream("stdout", "10%\r"), None);
        book.put(1, stream("stdout", "20%\r90%"), None);
        book.put(1, stream("stdout", "\nok\r\n"), None);
        book.put(1, stream("stderr", "x"), None);
        assert_eq!(book.cells[0].outputs.len(), 2);
        assert_eq!(shown(&book.cells[0].outputs[0]), Some(Shown::Text("90%\nok".into())));
        book.clear(1, true);
        assert_eq!(book.cells[0].outputs.len(), 2);
        book.put(1, data("text/plain", "a"), Some("d"));
        assert_eq!(book.cells[0].outputs.len(), 1);
        assert_eq!(book.update("d", data("text/plain", "b")), [1]);
        assert_eq!(shown(&book.cells[0].outputs[0]), Some(Shown::Text("b".into())));
        book.clear(1, false);
        assert!(book.cells[0].outputs.is_empty() && book.update("d", data("text/plain", "c")).is_empty());
    }

    #[test]
    fn outputs_have_a_form() {
        assert_eq!(shown(&stream("stdout", "\n")), None);
        assert_eq!(shown(&stream("stdout", "\x1b[31mred\x1b[0m")), Some(Shown::Text("red".into())));
        assert_eq!(shown(&data("image/png", "iVBORw==\n")), Some(Shown::Picture(vec![0x89, b'P', b'N', b'G'])));
        let html = "<div><style>.x{}</style><table border=\"1\"><thead><tr style=\"\"><th></th><th>a &amp; b</th></tr></thead><tbody><tr><th>0</th><td>1 &lt; 2</td></tr></tbody></table><p>1 row</p></div>";
        let table = Table { head: vec!["".into(), "a & b".into()], rows: vec![vec!["0".into(), "1 < 2".into()]] };
        assert_eq!(shown(&data("text/html", html)), Some(Shown::Table(table)));
        assert_eq!(shown(&data("text/html", &html.replace("<td>", "<td colspan=2>"))), None);
        assert_eq!(shown(&data("text/markdown", "*a*")), Some(Shown::Markdown("*a*".into())));
        let error = object(&[("output_type", "error".into()), ("ename", "E".into()), ("evalue", "no".into()), ("traceback", Value::new_array())]);
        assert_eq!(shown(&error), Some(Shown::Error("E: no".into())));
        let mut trace = Value::new_array();
        for part in ["\x1b[0;31m----------\x1b[0m", "\x1b[0;31mE\x1b[0m    Traceback (most recent call last)", "Cell In [1], line 1\n----> 1 f()", "E: no"] {
            trace.push(part.into());
        }
        let error = object(&[("output_type", "error".into()), ("ename", "E".into()), ("traceback", trace)]);
        assert_eq!(shown(&error), Some(Shown::Error("Cell In [1], line 1\n----> 1 f()\nE: no".into())));
    }
}
