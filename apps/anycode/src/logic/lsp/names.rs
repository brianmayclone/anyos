//! What the names in a text stand for, so that they get their own colours.
use super::*;

/// The kinds of the text control: 1 text, 2 type, 3 function, 4 constant,
/// 5 keyword, 6 comment. 0 leaves the colour as it is.
fn kind(name: &str) -> u32 {
    match name {
        "variable" | "parameter" | "property" | "label" => 1,
        "namespace" | "type" | "class" | "enum" | "interface" | "struct" | "typeParameter" | "concept" | "record"
        | "typeAlias" | "union" | "builtinType" | "selfTypeKeyword" | "delegate" | "module" => 2,
        "function" | "method" | "macro" | "event" | "decorator" | "annotation" | "derive" | "attribute" => 3,
        "enumMember" | "const" | "static" | "constParameter" => 4,
        "modifier" | "keyword" => 5,
        "comment" => 6,
        _ => 0,
    }
}

impl Client {
    /// Notes how the server numbers the kinds of names.
    pub(super) fn learn_names(&mut self, offer: &Value) {
        let whole = !matches!(offer["full"], Value::Null | Value::Bool(false));
        self.names = if whole { items(&offer["legend"]["tokenTypes"]).iter().map(|t| kind(&string(t))).collect() } else { Vec::new() };
    }

    /// Asks for the names of one file after the other.
    pub(super) fn ask_names(&mut self) {
        if self.names.is_empty() || self.pending.iter().any(|p| p.request == Some(Request::Names)) {
            return;
        }
        if let Some(d) = self.documents.iter_mut().find(|d| !d.named) {
            d.named = true;
            let path = d.path.clone();
            self.ask("textDocument/semanticTokens/full", Request::Names, &path, Position::default(), object(&[]));
        }
    }

    /// For each line the count of its names, then start, end and kind of each.
    /// None if the text is another one by now.
    pub(super) fn names(&self, context: &Context, result: &Value) -> Option<Vec<u32>> {
        let document = self.document(&context.path).filter(|d| d.version == context.version)?;
        let lines: Vec<&str> = document.text.split('\n').collect();
        let mut found: Vec<Vec<u32>> = lines.iter().map(|_| Vec::new()).collect();
        let numbers: Vec<u32> = items(&result["data"]).iter().map(|n| n.as_i64().unwrap_or(0) as u32).collect();
        let (mut row, mut column) = (0u32, 0u32);
        for token in numbers.chunks_exact(5) {
            // Each place counts from the one before.
            column = if token[0] == 0 { column.saturating_add(token[1]) } else { token[1] };
            row = row.saturating_add(token[0]);
            let Some(line) = lines.get(row as usize) else { break };
            let kind = self.names.get(token[3] as usize).copied().unwrap_or(0);
            let place = |column: u32| if self.utf8 { column.min(line.len() as u32) } else { from_utf16(line, column) };
            let (start, end) = (place(column), place(column.saturating_add(token[2])));
            if kind != 0 && start < end {
                found[row as usize].extend([start, end, kind]);
            }
        }
        Some(found.into_iter().flat_map(|names| [names.len() as u32 / 3].into_iter().chain(names)).collect())
    }
}
