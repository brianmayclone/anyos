//! What one connected process asks for.
use crate::{page::Page, picture::{self, Canvas}};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use libwebwire::{Broken, Frame, Report, Request, Unsupported, Welcome, ANSWER, VERSION};

/// More views than any program shows, few enough for the memory.
const MOST_VIEWS: usize = 64;
const LARGEST: u32 = 16384;
/// The kernel shares no more at once. Enough for a screen with 3840 x 2160.
const MOST_MEMORY: usize = 64 << 20;

#[derive(Default)]
pub struct Connection {
    greeted: bool,
    pages: BTreeMap<u32, Page>,
}

fn sizes(width: u32, height: u32) -> bool {
    (1..=LARGEST).contains(&width) && (1..=LARGEST).contains(&height) && picture::bytes(&picture::layout(0, width, height)) <= MOST_MEMORY
}

impl Connection {
    /// An error ends the connection.
    pub fn receive(&mut self, frame: &Frame, out: &mut Vec<Frame>) -> Result<(), Broken> {
        let request = Request::read(frame)?;
        let answer = |report: Report| report.frame(frame.view, frame.task, ANSWER);
        if !self.greeted {
            let Some(Request::Hello(hello)) = request else { return Err(Broken) };
            if hello.version != VERSION {
                return Err(Broken);
            }
            self.greeted = true;
            out.push(answer(Welcome { version: VERSION }.into()));
            return Ok(());
        }
        let Some(request) = request else {
            out.push(answer(Unsupported {}.into()));
            return Ok(());
        };
        if let Request::Open(open) = &request {
            if self.pages.contains_key(&frame.view) || self.pages.len() >= MOST_VIEWS || !sizes(open.width, open.height) {
                return Err(Broken);
            }
            if open.scale != 1000 {
                out.push(answer(Unsupported {}.into()));
                return Ok(());
            }
            self.pages.insert(frame.view, Page::new(open));
            return Ok(());
        }
        // The view may have been closed, or never opened for its scale.
        let Some(page) = self.pages.get_mut(&frame.view) else {
            out.push(answer(Unsupported {}.into()));
            return Ok(());
        };
        match request {
            Request::Hello(_) => return Err(Broken),
            Request::Open(_) => {}
            Request::Close(_) => {
                self.pages.remove(&frame.view);
            }
            Request::LoadText(text) => page.load(&text),
            Request::Resize(new) => {
                if !sizes(new.width, new.height) {
                    return Err(Broken);
                }
                if new.scale == 1000 {
                    page.resize(new.width, new.height);
                } else {
                    out.push(answer(Unsupported {}.into()));
                }
            }
            Request::Pointer(event) => page.pointer(&event),
            Request::Scroll(scroll) => page.scroll(&scroll),
            Request::RunScript(script) => out.push(answer(page.script(&script.source).into())),
            Request::PictureRead(read) => page.picture_read(&read),
        }
        Ok(())
    }

    /// Whoever sends `Report::Memory` makes the memory and gives it here.
    pub fn share(&mut self, view: u32, number: u32, canvas: Box<dyn Canvas>) {
        if let Some(page) = self.pages.get_mut(&view) {
            page.share(number, canvas);
        }
    }

    /// Let time pass in all views.
    pub fn step(&mut self, passed_ms: u32, out: &mut Vec<Frame>) {
        for (&view, page) in &mut self.pages {
            let mut reports = Vec::new();
            page.step(passed_ms, &mut reports);
            out.extend(reports.iter().map(|report| report.frame(view, 0, 0)));
        }
    }

    pub fn is_busy(&self) -> bool {
        self.pages.values().any(Page::is_busy)
    }
}
