//! Who calls a function, what it calls, and the family of a type.
use alloc::{string::String, vec::Vec};
use anyos_std::json::Value;

use super::{items, object, string, Client, Context, Position, Request};

/// One direction in which to look from a function or a type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Callers,
    Calls,
    Derived,
    Bases,
}

impl Direction {
    pub fn of_types(self) -> bool {
        matches!(self, Self::Derived | Self::Bases)
    }
}

#[derive(Clone, Debug)]
pub struct Relative {
    pub name: String,
    /// SymbolKind of the protocol
    pub kind: u32,
    /// A native path, or the address of a class in a library.
    pub path: String,
    pub at: Position,
    /// Where the calls are, in the file of the caller.
    pub calls: Vec<Position>,
    /// Some servers tell the whole family at once.
    pub family: Option<Vec<Relative>>,
    raw: Value,
}

/// clangd offers both directions but answers only one before version 20.
pub fn tells_callees(server: &Value) -> bool {
    let version = server["version"].as_str().unwrap_or("");
    let major = version.split_once("version ").and_then(|v| v.1.split('.').next()?.parse::<u32>().ok());
    server["name"].as_str() != Some("clangd") || major.is_none_or(|m| m >= 20)
}

impl Client {
    /// Whether the server can answer such questions.
    pub fn knows_relatives(&self, direction: Direction) -> bool {
        match direction {
            Direction::Callers => self.calls,
            Direction::Calls => self.callees,
            Direction::Derived | Direction::Bases => self.families,
        }
    }

    /// Asks what stands at a place. The answer has this name and number.
    pub fn prepare_relatives(&mut self, direction: Direction, path: &str, at: Position, name: &str, number: u32) {
        let method = if direction.of_types() { "textDocument/prepareTypeHierarchy" } else { "textDocument/prepareCallHierarchy" };
        self.ask_place(method, object(&[]), path, at, name, number);
    }

    /// The question that clangd understood before the protocol had one.
    pub fn whole_family(&mut self, path: &str, at: Position, name: &str, number: u32) {
        let depth = object(&[("resolve", 10.into()), ("direction", 2.into())]);
        self.ask_place("textDocument/typeHierarchy", depth, path, at, name, number);
    }

    fn ask_place(&mut self, method: &str, mut params: Value, path: &str, at: Position, name: &str, number: u32) {
        params.set("textDocument", self.identifier(path));
        params.set("position", self.position_value(path, at));
        self.call(method, params, Some(Request::Answer), Context { path: name.into(), version: number, position: Position::default() });
    }

    /// Asks for the next step from `from`. `node` comes back as the line.
    pub fn ask_relatives(&mut self, direction: Direction, from: &Relative, name: &str, number: u32, node: usize) {
        let method = match direction {
            Direction::Callers => "callHierarchy/incomingCalls",
            Direction::Calls => "callHierarchy/outgoingCalls",
            Direction::Derived => "typeHierarchy/subtypes",
            Direction::Bases => "typeHierarchy/supertypes",
        };
        let context = Context { path: name.into(), version: number, position: Position { line: node as u32, column: 0 } };
        self.call(method, object(&[("item", from.raw.clone())]), Some(Request::Answer), context);
    }

    /// Reads an answer to one of the questions above.
    pub fn relatives(&self, direction: Direction, answer: &Value) -> Vec<Relative> {
        if answer["uri"].as_str().is_some() {
            return self.relative(direction, answer, &Value::Null).into_iter().collect();
        }
        items(answer)
            .iter()
            .filter_map(|entry| {
                let end = if direction == Direction::Calls { "to" } else { "from" };
                let item = if entry[end].is_null() { entry } else { &entry[end] };
                self.relative(direction, item, &entry["fromRanges"])
            })
            .collect()
    }

    fn relative(&self, direction: Direction, item: &Value, calls: &Value) -> Option<Relative> {
        let address = item["uri"].as_str()?;
        let path = if address.starts_with("jdt:") { address.into() } else { self.native(address)? };
        let mut places: Vec<Position> = match direction {
            // The places are in the function that calls, which is the known one here.
            Direction::Callers => items(calls).iter().map(|r| self.position(&path, &r["start"])).collect(),
            _ => Vec::new(),
        };
        places.sort();
        places.dedup();
        let near = if direction == Direction::Derived { "children" } else { "parents" };
        // Only the old answer of clangd has these fields.
        let whole = direction.of_types() && !(item["parents"].is_null() && item["children"].is_null());
        let family = whole.then(|| items(&item[near]).iter().filter_map(|i| self.old_relative(direction, near, i)).collect());
        Some(Relative {
            name: string(&item["name"]),
            kind: item["kind"].as_i64().unwrap_or(0) as u32,
            at: self.position(&path, &item["selectionRange"]["start"]),
            path,
            calls: places,
            family,
            raw: item.clone(),
        })
    }

    fn old_relative(&self, direction: Direction, near: &str, item: &Value) -> Option<Relative> {
        let mut found = self.relative(direction, item, &Value::Null)?;
        // Where the family ends, the field is missing.
        let next = items(&item[near]).iter().filter_map(|i| self.old_relative(direction, near, i)).collect();
        found.family = Some(next);
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{parse, Value};
    use super::*;

    const HOME: &str = "/System/var/lxe/rootfs";

    fn client() -> Client {
        Client::new(HOME, "/System/var/lxe/rootfs/p", |_| "c", Value::Null)
    }

    fn item(name: &str, line: u32) -> String {
        alloc::format!(r#""name":"{name}","kind":12,"uri":"file:///p/a.c","range":{{}},"selectionRange":{{"start":{{"line":{line},"character":4}}}}"#)
    }

    #[test]
    fn callers_bring_the_places_of_their_calls() {
        let answer = parse(&alloc::format!(
            r#"[{{"from":{{{}}},"fromRanges":[{{"start":{{"line":9,"character":2}}}},{{"start":{{"line":7,"character":2}}}}]}}]"#,
            item("main", 5)
        ));
        let found = client().relatives(Direction::Callers, &answer);
        assert_eq!((found[0].name.as_str(), found[0].at.line), ("main", 5));
        assert_eq!(found[0].path, "/System/var/lxe/rootfs/p/a.c");
        assert_eq!(found[0].calls.iter().map(|p| p.line).collect::<Vec<_>>(), [7, 9]);
        assert!(found[0].family.is_none());
    }

    #[test]
    fn calls_and_first_answers_are_read_too() {
        let answer = parse(&alloc::format!(r#"[{{"to":{{{}}},"fromRanges":[]}}]"#, item("puts", 1)));
        assert_eq!(client().relatives(Direction::Calls, &answer)[0].name, "puts");
        let first = parse(&alloc::format!("[{{{}}}]", item("main", 5)));
        assert_eq!(client().relatives(Direction::Callers, &first)[0].name, "main");
        assert!(client().relatives(Direction::Callers, &Value::Null).is_empty());
    }

    #[test]
    fn old_versions_of_clangd_know_only_callers() {
        let told = |text| tells_callees(&parse(text));
        assert!(!told(r#"{"name":"clangd","version":"Debian clangd version 14.0.6 linux x86_64"}"#));
        assert!(told(r#"{"name":"clangd","version":"clangd version 20.1.0"}"#));
        assert!(told(r#"{"name":"gopls"}"#) && told("{}"));
    }

    #[test]
    fn the_old_answer_holds_the_whole_family() {
        let text = alloc::format!(
            r#"{{{},"parents":[{{{},"parents":[{{{}}}]}}],"children":[]}}"#,
            item("C", 3), item("B", 2), item("A", 1)
        );
        let c = client();
        let bases = c.relatives(Direction::Bases, &parse(&text));
        let b = &bases[0].family.as_ref().unwrap()[0];
        let a = &b.family.as_ref().unwrap()[0];
        assert_eq!((b.name.as_str(), a.name.as_str()), ("B", "A"));
        assert!(a.family.as_ref().unwrap().is_empty());
        assert!(c.relatives(Direction::Derived, &parse(&text))[0].family.as_ref().unwrap().is_empty());
    }
}
