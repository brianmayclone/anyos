//! The text of a cell: paragraphs with parts of their own look.
use super::styles::Styles;
use alloc::{string::String, vec::Vec};
use libopc::{xml::{Event, Reader}, Error};
use libsheet::style::Font;

#[derive(Default)]
pub struct Text {
    pub all: String,
    /// From which byte on which style of the family `text` counts
    runs: Vec<(u32, Option<String>)>,
    pub link: Option<String>,
    started: bool,
}

impl Text {
    /// Adds a `text:p` that was just started.
    pub fn paragraph(&mut self, reader: &mut Reader) -> Result<(), Error> {
        if core::mem::replace(&mut self.started, true) {
            self.all.push('\n');
        }
        let outside = reader.depth() - 1;
        // Styles of the open spans, with the depth of each
        let mut open: Vec<(usize, Option<String>)> = Vec::new();
        // White space counts once, and not at all at the start.
        let mut space = true;
        while reader.depth() > outside {
            match reader.next()? {
                Event::Start(tag) => match tag.key() {
                    ("text", "s") => {
                        let count = tag.attr("text", "c").and_then(|c| c.parse::<usize>().ok()).unwrap_or(1).min(1000);
                        self.all.extend(core::iter::repeat_n(' ', count));
                    }
                    ("text", "tab") => self.all.push('\t'),
                    ("text", "line-break") => self.all.push('\n'),
                    ("text", "span") => {
                        let style = tag.attr("text", "style-name").map(String::from);
                        self.run(style.clone());
                        open.push((reader.depth(), style));
                    }
                    ("text", "a") => self.link = self.link.take().or_else(|| tag.attr("xlink", "href").map(String::from)),
                    ("office", "annotation") | ("text", "ruby-text" | "note") => reader.skip()?,
                    _ => {}
                },
                Event::Text(text) => {
                    for letter in text.chars() {
                        let is_space = matches!(letter, ' ' | '\t' | '\n' | '\r');
                        if !(is_space && space) {
                            self.all.push(if is_space { ' ' } else { letter });
                        }
                        space = is_space;
                    }
                }
                Event::End(_) => {
                    if open.last().is_some_and(|(depth, _)| *depth > reader.depth()) {
                        open.pop();
                        self.run(open.last().and_then(|(_, style)| style.clone()));
                    }
                }
                Event::Eof => return Err(Error::Damaged),
            }
        }
        Ok(())
    }

    fn run(&mut self, style: Option<String>) {
        let at = self.all.len() as u32;
        if self.runs.is_empty() && at > 0 {
            self.runs.push((0, None));
        }
        match self.runs.last_mut() {
            Some(last) if last.0 == at => last.1 = style,
            _ => self.runs.push((at, style)),
        }
    }

    /// Fonts of the parts, if there is more than the look of the cell.
    pub fn fonts(&self, styles: &Styles, cell: &Font) -> Vec<(u32, Font)> {
        let mut fonts: Vec<(u32, Font)> = Vec::new();
        for (at, style) in self.runs.iter().filter(|(at, _)| (*at as usize) < self.all.len()) {
            let font = style.as_ref().map_or_else(|| cell.clone(), |name| styles.run(name, cell));
            if fonts.last().is_none_or(|(_, last)| *last != font) {
                fonts.push((*at, font));
            }
        }
        if fonts.iter().all(|(_, font)| font == cell) {
            fonts.clear();
        }
        fonts
    }
}
