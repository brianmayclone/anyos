//! How often the functions and types of a file are used. One question after the
//! other, so that the server stays quick for everything else.
use super::*;

/// More than anybody reads in one file.
const MOST: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Use {
    /// The place of the name.
    pub at: Position,
    pub count: u32,
}

/// The file that is being counted.
pub(super) struct Counting {
    path: String,
    version: u32,
    open: Vec<Position>,
    found: Vec<Use>,
}

/// Classes, enumerations, interfaces, structures: their members count too.
fn is_type(kind: i64) -> bool {
    matches!(kind, 5 | 10 | 11 | 23)
}

impl Client {
    /// Counts for this file, unless that was done for its text. The answers
    /// come as `Event::Uses`.
    pub fn count_uses(&mut self, path: &str) {
        let Some(version) = self.document(path).map(|d| d.version) else { return };
        let known = self.counted_files.iter().any(|f| f.0 == path && f.1 == version);
        // One file after the other, or two of them would never get done.
        let counts = self.pending.iter().any(|p| matches!(p.request, Some(Request::Outline | Request::Uses)));
        // While the project is loaded, servers know only some of the places.
        let loads = !self.progress.is_empty() || self.tells_state && !self.settled;
        if known || counts || loads || !self.counts {
            return;
        }
        self.counting = Some(Counting { path: String::from(path), version, open: Vec::new(), found: Vec::new() });
        self.ask("textDocument/documentSymbol", Request::Outline, path, Position::default(), object(&[]));
    }

    /// The server knows more by now.
    pub(super) fn count_again(&mut self) {
        self.counting = None;
        self.counted_files.clear();
    }

    fn is_counted(&self, context: &Context) -> bool {
        let same = |c: &Counting| c.path == context.path && c.version == context.version;
        self.counting.as_ref().is_some_and(same) && self.version(&context.path) == Some(context.version)
    }

    /// The names of functions and types, also those within types.
    fn countable(&self, path: &str, list: &Value, all: &mut Vec<Position>) {
        for item in items(list) {
            let kind = item["kind"].as_i64().unwrap_or(0);
            if is_type(kind) || matches!(kind, 6 | 9 | 12) {
                let nested = !item["selectionRange"].is_null();
                let range = if nested { &item["selectionRange"] } else { &item["location"]["range"] };
                let at = self.position(path, &range["start"]);
                let line = self.line(path, at.line).unwrap_or("");
                // Without the place of its name only the declaration is known.
                // Some servers tell imported names as well.
                let import = !nested && ["import ", "from "].iter().any(|w| line.trim_start().starts_with(w));
                let name = string(&item["name"]);
                let name = name.split('(').next().unwrap_or("");
                let start = at.column as usize;
                let at = match line.get(start..).filter(|_| !nested).and_then(|l| l.find(name)) {
                    Some(more) => Position { column: (start + more) as u32, ..at },
                    None => at,
                };
                if !import && all.iter().all(|p| p.line != at.line) && all.len() < MOST {
                    all.push(at);
                }
            }
            // What stands within a function is not seen from outside.
            if is_type(kind) || matches!(kind, 1..=4 | 19) {
                self.countable(path, &item["children"], all);
            }
        }
    }

    pub(super) fn counted(&mut self, request: Request, context: Context, result: &Value, events: &mut Vec<Event>) {
        if !self.is_counted(&context) {
            return;
        }
        if request == Request::Outline {
            let mut open = Vec::new();
            self.countable(&context.path, result, &mut open);
            open.sort();
            open.reverse();
            if let Some(c) = &mut self.counting {
                c.open = open;
            }
        } else {
            let own = |l: &Location| l.path == context.path && l.range.start == context.position;
            let count = items(result).iter().filter_map(|l| self.location(l)).filter(|l| !own(l)).count() as u32;
            if let Some(c) = &mut self.counting {
                c.found.push(Use { at: context.position, count });
            }
        }
        let Some(next) = self.counting.as_mut().map(|c| c.open.pop()) else { return };
        match next {
            Some(at) => {
                let params = object(&[("context", object(&[("includeDeclaration", Value::Bool(false))]))]);
                self.ask("textDocument/references", Request::Uses, &context.path, at, params);
            }
            None => {
                let found = self.counting.take().map(|c| c.found).unwrap_or_default();
                self.counted_files.push((context.path.clone(), context.version));
                events.push(Event::Uses(context, found));
            }
        }
    }
}
