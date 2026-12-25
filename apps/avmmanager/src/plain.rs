//! Turns the output of a serial terminal into plain text. Systems send codes
//! for colors and positions in between, which a text field cannot show.
use alloc::string::String;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    Escape,
    /// Parameters of a code with the column so far.
    Code { column: u32, second: bool },
    /// The name of a window or similar, up to a bell or the next escape.
    Name,
}

/// Remembers a code that is split between two pieces of output.
#[derive(Default)]
pub struct Plain(State);

impl Plain {
    pub fn push(&mut self, text: &str, out: &mut String) {
        for c in text.chars() {
            self.0 = match (self.0, c) {
                (_, '\x1b') => State::Escape,
                (State::Text, _) => {
                    if c == '\n' || c == '\t' || !c.is_control() {
                        out.push(c);
                    }
                    State::Text
                }
                (State::Escape, '[') => State::Code { column: 0, second: false },
                (State::Escape, ']' | 'P' | '_' | '^') => State::Name,
                // The character set follows as one more character.
                (State::Escape, '(' | ')' | '#' | '%') => State::Escape,
                (State::Escape, _) => State::Text,
                (State::Code { .. }, ';') => State::Code { column: 0, second: true },
                (State::Code { column, second }, '0'..='9') => {
                    let digit = c as u32 - '0' as u32;
                    State::Code { column: column.saturating_mul(10).saturating_add(digit), second }
                }
                (State::Code { column, second }, '@'..='~') => {
                    let first = !second || column <= 1;
                    if matches!(c, 'H' | 'f') && first && !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    State::Text
                }
                (state @ State::Code { .. }, _) => state,
                (State::Name, '\x07') => State::Text,
                (State::Name, _) => State::Name,
            };
        }
    }
}
