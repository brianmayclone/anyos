//! One clipboard for Linux programs and anyOS.
//! The bridge takes part in the X11 selections like a program of its own,
//! with a window that nobody sees. What the user copies in the Linux program
//! goes to anyOS. For what was copied elsewhere, the bridge is the owner.
use super::*;

#[path = "clipboard/transfer.rs"]
mod transfer;
use transfer::{Attention, Content, Format, Next, Offer, Transfer, HTML_BYTES, TEXT_BYTES};

/// Real connections get smaller numbers.
pub(super) const BASE: u32 = 255 << 21;
const WINDOW: u32 = BASE | 1;
/// Asking the desktop for its clipboard at each key press would be too much.
const LOOK_MS: u32 = 500;
/// Password managers offer this format along with a password.
const SECRET: &[u8] = b"x-kde-passwordManagerHint";
const STRING: u32 = 31;
const SELECTION_REQUEST: u8 = 30;
const SELECTION_NOTIFY: u8 = 31;

#[derive(Default)]
pub(super) struct Bridge {
    /// The atom of the selection, once there is a connection.
    selection: u32,
    /// Its owner and since when, as seen last.
    owner: Option<(u32, u32, u32)>,
    fetch: Option<(u32, Transfer)>,
    /// What programs get from the bridge. It is taken when the user turns to
    /// the program, never when a program asks: one in the background must not
    /// read what the user copies elsewhere, such as a password.
    held: Held,
    /// Takes turns, so that a late part of an old copy is not mistaken for new.
    second: bool,
    attention: Attention,
    look: bool,
    looked: Option<u32>,
}

#[derive(Default)]
struct Held {
    text: Vec<u8>,
    html: Vec<u8>,
    secret: bool,
}

/// Requests of a program for the window of the bridge. False: like others.
pub(super) fn request(bridge: &mut Display, b: &[u8]) -> bool {
    match b[0] {
        // The program wants to know when its last part was taken. It always
        // gets to know that. Nobody else moves, shows or closes this window.
        2 | 4..=13 => true,
        18 if b.len() >= 24 => {
            // An error message would end many programs. An empty content says
            // the same to the bridge.
            if bridge.state.change(b).is_err() {
                bridge.state.put(WINDOW, id(b, 8), id(b, 12), 8, Vec::new());
            }
            true
        }
        25 if b.len() == 44 => {
            bridge.notice(b[12..44].try_into().unwrap());
            true
        }
        _ => false,
    }
}

pub(super) fn is_for_bridge(b: &[u8]) -> bool {
    b.len() >= 8 && matches!(b[0], 2 | 4..=13 | 18 | 25) && id(b, 4) == WINDOW
}

impl Bridge {
    /// Notice clicks, keys and the focus. Call it before they go to the
    /// program: what it pastes must be there already.
    pub(super) fn observe(&mut self, now: u32, clients: &mut [Connection], selections: &mut protocol::Selections) {
        const FOCUS: u8 = 1;
        const KEY: u8 = 2;
        const BUTTON: u8 = 4;
        for view in clients.iter().flat_map(|c| c.display.views.values()) {
            for event in view.inputs.borrow().iter() {
                match event.0 {
                    FOCUS => {
                        self.attention.focus(event.1 == 0, now);
                        self.look = event.1 == 0;
                    }
                    KEY | BUTTON => {
                        self.attention.input(now);
                        self.look |= self.looked.is_none_or(|at| now.wrapping_sub(at) >= LOOK_MS);
                    }
                    _ => {}
                }
            }
        }
        if self.look && self.fetch.is_none() && self.selection != 0 {
            self.look = false;
            self.looked = Some(now);
            let (text, secret) = marked_text();
            if !text.is_empty() && (text != self.held.text || self.owner.is_none()) {
                let html = ui::clipboard_get_html().filter(|h| h.len() <= HTML_BYTES).unwrap_or_default();
                self.held = Held { text, html: html.into_bytes(), secret };
                self.claim(now, clients, selections);
            }
        }
    }

    /// Call it after the requests of the programs.
    pub(super) fn step(&mut self, now: u32, clients: &mut Vec<Connection>, selections: &mut protocol::Selections) {
        if !clients.iter().any(|c| c.base == BASE) {
            let Some(first) = clients.iter().find(|c| c.ready) else { return };
            let mut connection = Connection::unseen(BASE, WINDOW);
            connection.display.state.share_atoms(&first.display.state);
            self.selection = connection.display.state.intern(b"CLIPBOARD");
            clients.push(connection);
        }
        let owner = selections.owner(self.selection);
        if owner != self.owner {
            let lost = self.owner.is_some() && owner.is_none();
            self.owner = owner;
            match owner {
                Some((BASE, ..)) => {}
                Some((client, ..)) => {
                    // An older copy no longer matters.
                    self.fetch = None;
                    if self.attention.trusted(now) {
                        self.fetch = Some((client, Transfer::new(now)));
                        self.ask(Format::List, clients);
                    }
                }
                // The program ended. The others can still paste its text.
                None if lost => {
                    let next = self.fetch.as_mut().map(|f| f.1.failed(now));
                    self.go_on(next, clients);
                    if !self.held.text.is_empty() {
                        self.claim(now, clients, selections);
                    }
                }
                None => {}
            }
        }
        let notices = bridge(clients).map(|b| b.notices.take()).unwrap_or_default();
        for event in notices {
            match event[0] & 0x7f {
                SELECTION_REQUEST => self.serve(&event, clients),
                SELECTION_NOTIFY => self.answered(&event, now, clients),
                _ => {}
            }
        }
        if self.fetch.as_ref().is_some_and(|f| f.1.in_parts()) {
            self.take(now, clients);
        }
        let next = self.fetch.as_mut().map(|f| f.1.tick(now));
        self.go_on(next, clients);
    }

    /// Become the owner of the selection, with what is held.
    fn claim(&mut self, now: u32, clients: &mut [Connection], selections: &mut protocol::Selections) {
        let mut claim = [0; 16];
        claim[0] = 22; // SetSelectionOwner
        put32(&mut claim, 4, WINDOW);
        put32(&mut claim, 8, self.selection);
        let Some(state) = bridge(clients).map(|b| &b.state) else { return };
        let events = selections.request(BASE, state, now, &claim, |_| true);
        self.owner = selections.owner(self.selection);
        for event in events {
            for client in clients.iter() {
                client.deliver_selection(&event);
            }
        }
    }

    /// Ask the owner for its content in this format.
    fn ask(&mut self, format: Format, clients: &mut [Connection]) {
        let (Some((owner, window, since)), Some(own)) = (self.owner, bridge(clients)) else { return };
        let target = target(own, format);
        self.second = !self.second;
        let property = own.state.intern(place(self.second));
        own.state.take(WINDOW, property);
        let mut event = [0; 32];
        event[0] = SELECTION_REQUEST;
        for (at, value) in [(4, since), (8, window), (12, WINDOW), (16, self.selection), (20, target), (24, property)] {
            put32(&mut event, at, value);
        }
        post(clients, owner, event);
    }

    /// The owner says that its content is there, or that it has none.
    fn answered(&mut self, event: &[u8; 32], now: u32, clients: &mut [Connection]) {
        let (Some((_, transfer)), Some(own)) = (self.fetch.as_mut(), bridge(clients)) else { return };
        if id(event, 12) != self.selection || id(event, 16) != target(own, transfer.format()) {
            return; // An answer to an older question.
        }
        if id(event, 20) == 0 {
            let next = transfer.failed(now);
            return self.go_on(Some(next), clients);
        }
        self.take(now, clients);
    }

    /// Take what the owner has put down.
    fn take(&mut self, now: u32, clients: &mut [Connection]) {
        let (Some((owner, transfer)), Some(own)) = (self.fetch.as_mut(), bridge(clients)) else { return };
        let owner = *owner;
        let property = own.state.intern(place(self.second));
        let Some((kind, bytes)) = own.state.take(WINDOW, property) else { return };
        let next = if transfer.format() == Format::List {
            transfer.offered(offered(&own.state, &bytes), now)
        } else if kind == own.state.intern(b"INCR") {
            transfer.parts_follow(now);
            Next::Wait
        } else {
            transfer.received(&bytes, now)
        };
        // The owner waits for this before it puts down the next part.
        let mut event = packet(28);
        put32(&mut event, 4, WINDOW);
        put32(&mut event, 8, property);
        put32(&mut event, 12, now);
        event[16] = 1; // Deleted
        post(clients, owner, event);
        self.go_on(Some(next), clients);
    }

    fn go_on(&mut self, next: Option<Next>, clients: &mut [Connection]) {
        match next {
            Some(Next::Ask(format)) => self.ask(format, clients),
            Some(Next::Done(content)) => {
                self.fetch = None;
                if let Some(content) = content {
                    self.hand_over(content);
                }
            }
            _ => {}
        }
    }

    fn hand_over(&mut self, content: Content) {
        let text = utf8(content.text);
        if text.is_empty() || text.len() > TEXT_BYTES {
            return;
        }
        if content.secret {
            ui::clipboard_set_secret(&text);
        } else {
            ui::clipboard_set_bytes(&text);
        }
        if let Ok(html) = core::str::from_utf8(&content.html) {
            if !html.is_empty() {
                ui::clipboard_set_html(html);
            }
        }
        // Remember it as anyOS has it. Otherwise a small difference would look
        // like a new copy and take the selection away from the program.
        let (kept, secret) = marked_text();
        let text = if kept.is_empty() { text } else { kept };
        self.held = Held { text, html: content.html, secret: secret || content.secret };
    }

    /// A program pastes what was copied in anyOS.
    fn serve(&self, event: &[u8; 32], clients: &mut [Connection]) {
        let (requestor, wanted) = (id(event, 12), id(event, 20));
        // Very old programs leave the property to the owner.
        let property = if id(event, 24) == 0 { wanted } else { id(event, 24) };
        let Some(own) = bridge(clients) else { return };
        let content = self.content(&mut own.state, wanted);
        let base = requestor & !protocol::RESOURCE_MASK;
        let Some(client) = clients.iter_mut().find(|c| c.base == base && c.ready) else { return };
        let given = content.is_some_and(|(kind, format, bytes)| {
            client.display.state.put(requestor, property, kind, format, bytes)
        });
        if given && client.display.tree.get(requestor).is_ok_and(|w| w.events & (1 << 22) != 0) {
            let mut notify = packet(28);
            put32(&mut notify, 4, requestor);
            put32(&mut notify, 8, property);
            put32(&mut notify, 12, sys::uptime_ms());
            post(clients, base, notify);
        }
        let mut notify = [0; 32];
        notify[0] = SELECTION_NOTIFY | 0x80;
        notify[4..8].copy_from_slice(&event[4..8]);
        notify[8..20].copy_from_slice(&event[12..24]);
        put32(&mut notify, 20, if given { property } else { 0 });
        post(clients, base, notify);
    }

    fn content(&self, state: &mut State, wanted: u32) -> Option<(u32, u8, Vec<u8>)> {
        let utf8 = state.intern(b"UTF8_STRING");
        let name = state.name(wanted)?;
        match name.as_slice() {
            b"TARGETS" => {
                let mut names: Vec<&[u8]> = alloc::vec![
                    b"TARGETS", b"TIMESTAMP", b"UTF8_STRING", b"text/plain;charset=utf-8", b"text/plain", b"TEXT",
                    b"STRING",
                ];
                if !self.held.html.is_empty() {
                    names.push(b"text/html");
                }
                if self.held.secret {
                    names.push(SECRET);
                }
                let list = names.into_iter().flat_map(|name| state.intern(name).to_le_bytes()).collect();
                Some((4, 32, list))
            }
            b"TIMESTAMP" => Some((19, 32, self.owner?.2.to_le_bytes().to_vec())),
            b"UTF8_STRING" | b"TEXT" => Some((utf8, 8, self.held.text.clone())),
            b"text/plain;charset=utf-8" | b"text/plain" => Some((wanted, 8, self.held.text.clone())),
            // Latin-1 by definition. Refuse what does not fit.
            b"STRING" => {
                let text = core::str::from_utf8(&self.held.text).ok()?;
                let bytes = text.chars().map(|c| u8::try_from(c as u32).ok()).collect::<Option<Vec<u8>>>()?;
                Some((STRING, 8, bytes))
            }
            SECRET => self.held.secret.then(|| (wanted, 8, b"secret".to_vec())),
            b"text/html" if !self.held.html.is_empty() => Some((wanted, 8, self.held.html.clone())),
            _ => None,
        }
    }
}

fn bridge(clients: &mut [Connection]) -> Option<&mut Display> {
    clients.iter_mut().find(|c| c.base == BASE).map(|c| &mut c.display)
}

fn post(clients: &[Connection], base: u32, event: [u8; 32]) {
    if let Some(client) = clients.iter().find(|c| c.base == base) {
        client.deliver_selection(&protocol::SelectionEvent::Core(base, event));
    }
}

fn target(own: &mut Display, format: Format) -> u32 {
    own.state.intern(match format {
        Format::List => b"TARGETS",
        Format::Text => b"UTF8_STRING",
        Format::Html => b"text/html",
    })
}

fn offered(state: &State, list: &[u8]) -> Offer {
    let mut offer = Offer::default();
    for atom in list.chunks_exact(4) {
        match state.name(id(atom, 0)).as_deref() {
            Some(b"UTF8_STRING") => offer.text = true,
            Some(b"text/html") => offer.html = true,
            Some(SECRET) => offer.secret = true,
            _ => {}
        }
    }
    offer
}

/// Property for the answer of a program.
fn place(second: bool) -> &'static [u8] {
    if second { b"ANYOS_CLIPBOARD_2" } else { b"ANYOS_CLIPBOARD" }
}

/// The text of anyOS, and whether it must not be kept.
fn marked_text() -> (Vec<u8>, bool) {
    let mut text = alloc::vec![0; TEXT_BYTES];
    let (n, secret) = ui::clipboard_get_marked(&mut text);
    text.truncate(n as usize);
    (text, secret)
}

/// Some programs send the final zero of a C string too.
fn utf8(mut text: Vec<u8>) -> Vec<u8> {
    while text.last() == Some(&0) {
        text.pop();
    }
    match core::str::from_utf8(&text) {
        Ok(_) => text,
        Err(_) => text.iter().map(|&b| b as char).collect::<String>().into_bytes(),
    }
}
