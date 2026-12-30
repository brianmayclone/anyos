//! Windows of one connection inside those of another one, such as the picture
//! of mpv inside Celluloid. See mirror.rs for the pictures.
use super::protocol::{error, map_state, RESOURCE_MASK};
use super::*;

/// More are refused.
const MOST: usize = 64;
const EXPOSURE: u32 = 1 << 15;
const STRUCTURE: u32 = 1 << 17;

struct Guest {
    parent: u32,
    size: (u16, u16),
    viewable: bool,
    /// The mirror has an older picture.
    stale: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    w: u16,
    h: u16,
    mapped: bool,
}

#[derive(Default)]
pub(super) struct Embed {
    /// Own windows whose parent belongs to another connection
    guests: BTreeMap<u32, Guest>,
    /// Mirrors of windows of others in the own tree
    mirrors: Vec<u32>,
    /// Windows of others, the events that the program wants to have of them
    /// and what it knows
    watched: BTreeMap<u32, (u32, Place)>,
}

impl Embed {
    pub fn parent(&self, xid: u32) -> Option<u32> {
        self.guests.get(&xid).map(|guest| guest.parent)
    }

    fn is_empty(&self) -> bool {
        self.guests.is_empty() && self.mirrors.is_empty() && self.watched.is_empty()
    }
}

fn place(tree: &Drawables, xid: u32) -> Option<Place> {
    let s = tree.get(xid).ok().filter(|s| s.parent != 0)?;
    Some(Place { x: s.x, y: s.y, w: s.w, h: s.h, mapped: s.mapped })
}

fn display_of<'a>(before: &'a mut [Connection], after: &'a mut [Connection], xid: u32) -> Option<&'a mut Display> {
    let base = xid & !RESOURCE_MASK;
    before.iter_mut().chain(after).find(|c| c.ready && c.base == base).map(|c| &mut c.display)
}

/// CreateWindow inside a window of another connection, and the choice of
/// events of such a window. False if the request is about something else.
pub(super) fn request(
    fd: u32, seq: u16, b: &[u8], own: &mut Display, before: &mut [Connection], after: &mut [Connection],
) -> Result<bool> {
    let window = match b[0] {
        1 if b.len() >= 32 => id(b, 8),
        2 if b.len() == 16 && id(b, 8) == 1 << 11 => id(b, 4),
        _ => return Ok(false),
    };
    if window == ROOT || window & !RESOURCE_MASK == own.base || own.tree.get(window).is_ok() {
        return Ok(false);
    }
    let refuse = |code, value| send(fd, &error(seq, code, b[0], value)).map(|()| true);
    let found = display_of(before, after, window).and_then(|d| Some((place(&d.tree, window)?, d)));
    let Some((place, host)) = found else { return refuse(3, window) };
    if b[0] == 2 {
        let events = id(b, 12);
        if events == 0 {
            own.embed.watched.remove(&window);
        } else if own.embed.watched.len() < MOST || own.embed.watched.contains_key(&window) {
            own.embed.watched.insert(window, (events, place));
        } else {
            return refuse(11, 0);
        }
        return Ok(true);
    }
    let xid = id(b, 4);
    if own.embed.guests.len() >= MOST {
        return refuse(11, 0);
    }
    if own.tree.get(xid).is_ok() {
        return refuse(14, xid);
    }
    let Some((mine, mirror)) = host.tree.guest(b) else { return refuse(8, xid) };
    if host.tree.create(&mirror).is_err() {
        return refuse(11, 0);
    }
    host.embed.mirrors.push(xid);
    // Without the window, the mirror goes with the next look.
    own.request(fd, &mine, None, (fd, seq), (before, after))?;
    if let Ok(s) = own.tree.get(xid) {
        let size = (s.w, s.h);
        own.embed.guests.insert(xid, Guest { parent: window, size, viewable: false, stale: true });
    }
    Ok(true)
}

/// Let windows and mirrors follow each other, and tell the programs.
pub(super) fn tend(clients: &mut [Connection]) {
    if clients.iter().all(|c| c.display.embed.is_empty()) {
        return;
    }
    for i in 0..clients.len() {
        let there = |xid: u32| clients.iter().any(|c| c.base == xid & !RESOURCE_MASK
            && c.display.embed.guests.contains_key(&xid) && c.display.tree.get(xid).is_ok());
        let (kept, gone): (Vec<u32>, Vec<u32>) = clients[i].display.embed.mirrors.iter().partition(|&&xid| there(xid));
        let host = &mut clients[i].display;
        host.dirty |= !gone.is_empty();
        for xid in gone {
            host.tree.remove(xid);
        }
        host.embed.mirrors = kept;
    }
    for i in 0..clients.len() {
        let (before, rest) = clients.split_at_mut(i);
        let Some((client, after)) = rest.split_first_mut() else { return };
        let Some(fd) = client.socket.as_ref().map(|s| s.0) else { continue };
        SEQUENCE.store(client.sequence, Ordering::Relaxed);
        // The server poll retires a client that has gone.
        let _ = client.display.follow_parents(fd, client.sequence, before, after);
        let _ = client.display.report_watched(fd, before, after);
    }
}

/// Bring new pictures into the windows of the others.
pub(super) fn show(clients: &mut [Connection]) {
    for i in 0..clients.len() {
        let (before, rest) = clients.split_at_mut(i);
        let Some((client, after)) = rest.split_first_mut() else { return };
        let own = &mut client.display;
        // Wait for the rest of a picture that comes in strips.
        let partial = own.image_start.is_some_and(|start| sys::uptime_ms().wrapping_sub(start) < 12);
        for (&xid, guest) in &mut own.embed.guests {
            guest.stale |= own.dirty;
            if !guest.stale || partial {
                continue;
            }
            let Some(host) = display_of(before, after, guest.parent) else { continue };
            if map_state(&host.tree, xid) == 2 {
                host.tree.reflect(xid, &mut own.tree, &mut own.pixels);
                host.dirty = true;
                guest.stale = false;
            }
        }
    }
}

impl Display {
    fn follow_parents(&mut self, fd: u32, seq: u16, before: &mut [Connection], after: &mut [Connection]) -> Result<()> {
        for (xid, mut guest) in core::mem::take(&mut self.embed.guests) {
            let Some(own) = place(&self.tree, xid) else { continue };
            let host = display_of(before, after, guest.parent).filter(|d| d.tree.get(xid).is_ok());
            let Some(host) = host else {
                // The parent took it along.
                let mut destroy = [4, 0, 2, 0, 0, 0, 0, 0];
                put32(&mut destroy, 4, xid);
                self.request(fd, &destroy, None, (fd, seq), (&mut [], &mut []))?;
                continue;
            };
            host.dirty |= host.tree.follow(xid, (own.x, own.y, own.mapped));
            let viewable = map_state(&host.tree, xid) == 2;
            let size = (own.w, own.h);
            let appeared = viewable && (!guest.viewable || size != guest.size);
            (guest.viewable, guest.size) = (viewable, size);
            guest.stale |= appeared;
            self.embed.guests.insert(xid, guest);
            if appeared {
                self.expose_guest(fd, xid)?;
            }
        }
        Ok(())
    }

    fn expose_guest(&self, fd: u32, xid: u32) -> Result<()> {
        for window in core::iter::once(xid).chain(self.tree.descendants(xid)) {
            let s = self.tree.get(window)?;
            if s.events & EXPOSURE != 0 && map_state(&self.tree, window) == 2 {
                let mut event = packet(12);
                put32(&mut event, 4, window);
                put16(&mut event, 12, s.w);
                put16(&mut event, 14, s.h);
                send(fd, &event)?;
            }
        }
        Ok(())
    }

    fn report_watched(&mut self, fd: u32, before: &mut [Connection], after: &mut [Connection]) -> Result<()> {
        for (xid, (events, old)) in core::mem::take(&mut self.embed.watched) {
            let new = display_of(before, after, xid).and_then(|d| place(&d.tree, xid));
            if let Some(new) = new {
                self.embed.watched.insert(xid, (events, new));
            }
            if events & STRUCTURE == 0 || new == Some(old) {
                continue;
            }
            let notify = |kind| {
                let mut event = packet(kind);
                put32(&mut event, 4, xid);
                put32(&mut event, 8, xid);
                event
            };
            let Some(new) = new else {
                send(fd, &notify(17))?;
                continue;
            };
            if (Place { mapped: old.mapped, ..new }) != old {
                let mut event = notify(22);
                for (at, value) in [(16, new.x as u16), (18, new.y as u16), (20, new.w), (22, new.h)] {
                    put16(&mut event, at, value);
                }
                send(fd, &event)?;
            }
            if new.mapped != old.mapped {
                send(fd, &notify(if new.mapped { 19 } else { 18 }))?;
            }
        }
        Ok(())
    }
}
