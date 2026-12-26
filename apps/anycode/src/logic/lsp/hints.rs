//! Names of parameters and types of variables that a server shows within the
//! text.
use super::*;

/// Longer ones would push the text away.
const LONGEST: usize = 32;

/// Row, byte of the character behind it, and the text.
pub type Hint = (u32, u32, String);

fn label(value: &Value) -> String {
    let whole = match value.as_str() {
        Some(text) => String::from(text),
        None => items(value).iter().map(|part| string(&part["value"])).collect(),
    };
    let text = whole.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= LONGEST {
        return text;
    }
    text.chars().take(LONGEST - 1).chain(['\u{2026}']).collect()
}

impl Client {
    /// Whether hints are wanted at all.
    pub fn show_hints(&mut self, wanted: bool) {
        self.wants_hints = wanted;
        self.hint_again();
    }

    pub(super) fn hint_again(&mut self) {
        self.documents.iter_mut().for_each(|d| d.hinted = false);
        self.ask_hints();
    }

    /// Asks for the hints of one file after the other.
    pub(super) fn ask_hints(&mut self) {
        let waits = self.pending.iter().any(|p| p.request == Some(Request::Hints));
        let Some(method) = self.hints.filter(|_| self.wants_hints && !waits) else { return };
        if let Some(d) = self.documents.iter_mut().find(|d| !d.hinted) {
            d.hinted = true;
            let path = d.path.clone();
            // Some servers refuse a range beyond the end.
            let (row, last) = d.text.split('\n').enumerate().last().unwrap_or_default();
            let end = if self.utf8 { last.len() } else { last.encode_utf16().count() };
            let place = |line: usize, at: usize| object(&[("line", (line as u32).into()), ("character", (at as u32).into())]);
            let range = object(&[("start", place(0, 0)), ("end", place(row, end))]);
            self.ask(method, Request::Hints, &path, Position::default(), object(&[("range", range)]));
        }
    }

    /// None if the text is another one by now.
    pub(super) fn hints(&self, context: &Context, result: &Value) -> Option<Vec<Hint>> {
        let document = self.document(&context.path).filter(|d| d.version == context.version && self.wants_hints)?;
        let lines: Vec<&str> = document.text.split('\n').collect();
        let hint = |item: &Value| {
            let number = |name: &str| item["position"][name].as_i64().and_then(|n| u32::try_from(n).ok());
            let (row, column) = (number("line")?, number("character")?);
            let line = lines.get(row as usize)?;
            let at = if self.utf8 { column.min(line.len() as u32) } else { from_utf16(line, column) };
            let text = label(&item["label"]);
            (!text.is_empty()).then_some((row, at, text))
        };
        Some(items(result).iter().filter_map(hint).collect())
    }
}
