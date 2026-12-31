//! Rows as text.
use crate::dialect::Dialect;
use alloc::string::String;

/// Writes rows with CR LF between them, as RFC 4180 says.
pub struct Writer {
    out: String,
    dialect: Dialect,
    row_started: bool,
}

impl Writer {
    pub fn new(dialect: Dialect) -> Self {
        Writer { out: String::new(), dialect, row_started: false }
    }

    /// Adds a field to the current row, in quotes only if it needs them.
    pub fn field(&mut self, text: &str) {
        if self.row_started {
            self.out.push(self.dialect.separator);
        }
        let quote = self.dialect.quote;
        // `sep=` at the start of the file would be read as a setting.
        let setting = self.out.is_empty() && text.get(..4).is_some_and(|t| t.eq_ignore_ascii_case("sep="));
        self.row_started = true;
        let special = |c| c == self.dialect.separator || c == quote || c == '\n' || c == '\r';
        if !setting && !text.contains(special) && !text.starts_with(' ') && !text.ends_with(' ') {
            self.out.push_str(text);
            return;
        }
        self.out.push(quote);
        for letter in text.chars() {
            if letter == quote {
                self.out.push(quote);
            }
            self.out.push(letter);
        }
        self.out.push(quote);
    }

    /// Ends the row. Without a field before it, the row is an empty line.
    pub fn end_row(&mut self) {
        self.out.push_str("\r\n");
        self.row_started = false;
    }

    pub fn finish(self) -> String {
        self.out
    }
}
