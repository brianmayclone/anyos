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
    broker: Option<crate::Broker>,
    text_only: bool,
    decoder: Option<crate::Decoder>,
    pages: BTreeMap<u32, Page>,
}

fn sizes(width: u32, height: u32) -> bool {
    (1..=LARGEST).contains(&width) && (1..=LARGEST).contains(&height) && picture::bytes(&picture::layout(0, width, height)) <= MOST_MEMORY
}

// An omitted type defaults to HTML. The protocol already supplies UTF-8 text.
fn html(mime: &str) -> bool {
    mime.is_empty() || mime.split(';').next().unwrap_or_default().trim().eq_ignore_ascii_case("text/html")
}

impl Connection {
    /// Only the embedding process can supply this callback, never a client frame.
    pub fn with_broker(broker: crate::Broker) -> Self {
        Self { broker: Some(broker), ..Self::default() }
    }

    /// Nothing that the other side sends can run a script, whatever it asks for.
    pub fn text_only() -> Self {
        Self { text_only: true, ..Self::default() }
    }

    /// Show the pictures that a text without scripts contains.
    pub fn decoding(self, decoder: crate::Decoder) -> Self {
        Self { decoder: Some(decoder), ..self }
    }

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
        if self.text_only && matches!(request, Request::LoadText(_) | Request::RunScript(_)) {
            out.push(answer(Unsupported {}.into()));
            return Ok(());
        }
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
            Request::LoadText(text) if html(&text.mime) => page.load(&text.text, &text.base, true, self.broker, None),
            Request::LoadStatic(text) if html(&text.mime) => page.load(&text.text, &text.base, false, None, self.decoder),
            Request::LoadText(_) | Request::LoadStatic(_) => out.push(answer(Unsupported {}.into())),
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
            Request::WatchNavigation(watch) => page.watch_navigation(watch.enabled),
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
