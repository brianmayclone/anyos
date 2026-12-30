//! Windows of one connection inside those of another one, such as the picture
//! of mpv inside Celluloid. See mirror.rs for the pictures.
use super::protocol::{error, map_state, RESOURCE_MASK};
use super::*;

/// Windows of a connection inside others, and mirrors of others inside it.
const MOST: usize = 64;
/// Windows inside each other over so many connections
const DEEPEST: usize = 8;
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

    /// Whether an own window can be seen inside that of another connection
    pub fn shown(&self, xid: u32) -> bool {
        self.guests.get(&xid).is_some_and(|guest| guest.viewable)
    }

    fn is_empty(&self) -> bool {
        self.guests.is_empty() && self.mirrors.is_empty() && self.watched.is_empty()
    }
}

/// A connection, also the one that is being served
struct Peer<'a> {
    display: &'a mut Display,
    fd: Option<u32>,
    sequence: u16,
}

impl<'a> Peer<'a> {
    fn of(connection: &'a mut Connection) -> Self {
        let fd = connection.socket.as_ref().map(|s| s.0);
        Self { display: &mut connection.display, fd, sequence: connection.sequence }
    }
}

fn place(tree: &Drawables, xid: u32) -> Option<Place> {
    let s = tree.get(xid).ok().filter(|s| s.parent != 0)?;
    Some(Place { x: s.x, y: s.y, w: s.w, h: s.h, mapped: s.mapped })
}

fn owner(peers: &[Peer], xid: u32) -> Option<usize> {
    peers.iter().position(|p| p.display.base == xid & !RESOURCE_MASK)
}

/// Go from a window to the outermost one over all connections, or until one is
/// inside `xid`. Tells whether it was, and through how many connections it went.
fn climb(peers: &[Peer], mut window: u32, xid: u32) -> (bool, usize) {
    let mut levels = 0;
    while let Some(display) = owner(peers, window).map(|i| &peers[i].display) {
        if display.tree.belongs(window, xid) {
            return (true, levels);
        }
        let Some(parent) = display.embed.parent(display.tree.outermost(window)) else { break };
        window = parent;
        levels += 1;
    }
    (false, levels)
}

/// Whether windows are inside each other over too many connections if `xid`
/// goes into `window`, `more` levels below it.
fn too_deep(peers: &[Peer], xid: u32, window: u32, more: usize) -> bool {
    let guests = peers.iter().flat_map(|p| p.display.embed.guests.values());
    let inside = guests.map(|guest| climb(peers, guest.parent, xid)).filter(|(inside, _)| *inside);
    let below = inside.map(|(_, levels)| levels + 1).max().unwrap_or(0);
    climb(peers, window, 0).1 + more + below > DEEPEST
}

/// Requests about windows of another connection: create or move a window into
/// one, and choose its events. False if the request is about something else.
pub(super) fn request(
    fd: u32, sequence: u16, b: &[u8], own: &mut Display, before: &mut [Connection], after: &mut [Connection],
) -> Result<bool> {
    let window = match b[0] {
        1 if b.len() >= 32 => id(b, 8),
        2 if b.len() == 16 && id(b, 8) == 1 << 11 => id(b, 4),
        7 if b.len() == 16 && own.tree.get(id(b, 4)).is_ok_and(|s| s.parent != 0) => id(b, 8),
        _ => return Ok(false),
    };
    let xid = id(b, 4);
    // A mirror in the own tree is a window of another connection too.
    let foreign = window != ROOT && window & !RESOURCE_MASK != own.base;
    if !foreign && (b[0] != 7 || own.embed.is_empty()) {
        return Ok(false);
    }
    let refuse = |code, value| send(fd, &error(sequence, code, b[0], value)).map(|()| true);
    if b[0] == 7 && xid & !RESOURCE_MASK != own.base {
        return refuse(3, xid);
    }
    let mut peers = with_peers(fd, sequence, own, before, after);
    // Check everything first: after an error all is as before.
    if b[0] == 7 && climb(&peers, window, xid).0 {
        return refuse(8, window);
    }
    if b[0] != 2 && too_deep(&peers, xid, window, foreign as usize) {
        return refuse(11, 0);
    }
    if !foreign {
        // Into an own window or back to the desktop, as an ordinary one.
        if window != ROOT && place(&peers[0].display.tree, window).is_none() {
            return refuse(3, window);
        }
        release(&mut peers, xid);
        return Ok(false);
    }
    let host = owner(&peers, window);
    let Some((host, place)) = host.and_then(|i| Some((i, place(&peers[i].display.tree, window)?))) else {
        return refuse(3, window);
    };
    if b[0] == 2 {
        let (events, watched) = (id(b, 12), &mut peers[0].display.embed.watched);
        if events == 0 {
            watched.remove(&window);
        } else if watched.len() < MOST || watched.contains_key(&window) {
            watched.insert(window, (events, place));
        } else {
            return refuse(11, 0);
        }
        return Ok(true);
    }
    let (guest, there) = (peers[0].display.embed.parent(xid).is_some(), &*peers[host].display);
    let stays = there.embed.mirrors.contains(&xid);
    let freed = there.tree.get(xid).map_or(0, |mirror| mirror.pixels.len());
    let pixels = match peers[0].display.tree.get(xid) {
        Ok(_) if b[0] == 1 => return refuse(14, xid),
        Ok(s) => s.w as usize * s.h as usize,
        Err(_) => u16::from_le_bytes([b[16], b[17]]) as usize * u16::from_le_bytes([b[18], b[19]]) as usize,
    };
    if peers[0].display.embed.guests.len() >= MOST && !guest
        || there.embed.mirrors.len() >= MOST && !stays
        || !there.tree.has_room(pixels, freed)
    {
        return refuse(11, 0);
    }
    if b[0] == 7 {
        release(&mut peers, xid);
        drop(peers);
        let mapped = own.leave_for(fd, sequence, b)?;
        if !settle_in(&mut with_peers(fd, sequence, own, before, after), xid, window) {
            return refuse(11, 0);
        }
        if mapped {
            own.map(fd, xid)?;
        }
        return Ok(true);
    }
    let Some(mine) = there.tree.guest(b) else { return refuse(8, xid) };
    drop(peers);
    own.request(fd, &mine, None, (fd, sequence), (&mut *before, &mut *after))?;
    if own.tree.get(xid).is_ok() && !settle_in(&mut with_peers(fd, sequence, own, before, after), xid, window) {
        own.tree.remove(xid);
        return refuse(11, 0);
    }
    Ok(true)
}

fn with_peers<'a>(
    fd: u32, sequence: u16, own: &'a mut Display, before: &'a mut [Connection], after: &'a mut [Connection],
) -> Vec<Peer<'a>> {
    let mut peers = Vec::with_capacity(1 + before.len() + after.len());
    peers.push(Peer { display: own, fd: Some(fd), sequence });
    peers.extend(before.iter_mut().chain(after).map(Peer::of));
    peers
}

/// Make the mirror of a window of the first connection. False without room.
fn settle_in(peers: &mut [Peer], xid: u32, parent: u32) -> bool {
    let Some(host) = owner(peers, parent) else { return false };
    let Ok([own, host]) = peers.get_disjoint_mut([0, host]) else { return false };
    let Some(place) = place(&own.display.tree, xid) else { return false };
    if host.display.tree.mirror(xid, parent, &own.display.tree).is_err() {
        return false;
    }
    host.display.embed.mirrors.push(xid);
    let guest = Guest { parent, size: (place.w, place.h), viewable: false, stale: true };
    own.display.embed.guests.insert(xid, guest);
    true
}

/// A window of the first connection leaves its parent.
fn release(peers: &mut [Peer], xid: u32) {
    let Some(guest) = peers[0].display.embed.guests.remove(&xid) else { return };
    if let Some(host) = owner(peers, guest.parent) {
        let host = &mut *peers[host].display;
        host.embed.mirrors.retain(|&mirror| mirror != xid);
        host.tree.remove(xid);
        host.dirty = true;
    }
}

/// After a window has gone. The next request can use its number again.
pub(super) fn settle(fd: u32, sequence: u16, own: &mut Display, before: &mut [Connection], after: &mut [Connection]) {
    follow(&mut with_peers(fd, sequence, own, before, after));
    SEQUENCE.store(sequence, Ordering::Relaxed);
}

/// Let windows and mirrors follow each other, and tell the programs.
pub(super) fn tend(clients: &mut [Connection]) {
    follow(&mut clients.iter_mut().map(Peer::of).collect::<Vec<_>>());
}

fn follow(peers: &mut [Peer]) {
    if peers.iter().all(|p| p.display.embed.is_empty()) {
        return;
    }
    // A window that goes can take others along.
    for _ in 0..=DEEPEST {
        drop_mirrors(peers);
        let mut again = false;
        for i in 0..peers.len() {
            SEQUENCE.store(peers[i].sequence, Ordering::Relaxed);
            again |= follow_parents(peers, i);
            report_watched(peers, i);
        }
        if !again {
            break;
        }
    }
}

/// Remove the mirrors of windows that have gone.
fn drop_mirrors(peers: &mut [Peer]) {
    for i in 0..peers.len() {
        let there = |xid: u32| owner(peers, xid).is_some_and(|at| {
            let own = &peers[at].display;
            own.embed.guests.contains_key(&xid) && own.tree.get(xid).is_ok()
        });
        let mirrors = &peers[i].display.embed.mirrors;
        let (kept, gone): (Vec<u32>, Vec<u32>) = mirrors.iter().partition(|&&xid| there(xid));
        let host = &mut *peers[i].display;
        host.dirty |= !gone.is_empty();
        for xid in gone {
            host.tree.remove(xid);
        }
        host.embed.mirrors = kept;
    }
}

/// True if a window went with its parent. A client that has gone does not get
/// its events, the server poll retires it.
fn follow_parents(peers: &mut [Peer], me: usize) -> bool {
    let mut lost = false;
    for (xid, mut guest) in core::mem::take(&mut peers[me].display.embed.guests) {
        let Some(own) = place(&peers[me].display.tree, xid) else { continue };
        let host = owner(peers, guest.parent).filter(|&i| peers[i].display.tree.get(xid).is_ok());
        let Some(host) = host else {
            lost = true;
            let (fd, sequence) = (peers[me].fd.unwrap_or(u32::MAX), peers[me].sequence);
            let mut destroy = [4, 0, 2, 0, 0, 0, 0, 0];
            put32(&mut destroy, 4, xid);
            let _ = peers[me].display.request(fd, &destroy, None, (fd, sequence), (&mut [], &mut []));
            continue;
        };
        let host = &mut *peers[host].display;
        host.dirty |= host.tree.follow(xid, (own.x, own.y, own.mapped));
        let viewable = map_state(&host.tree, xid) == 2;
        let size = (own.w, own.h);
        let appeared = viewable && (!guest.viewable || size != guest.size);
        (guest.viewable, guest.size) = (viewable, size);
        guest.stale |= appeared;
        let own = &mut peers[me];
        own.display.embed.guests.insert(xid, guest);
        if let Some(fd) = own.fd.filter(|_| appeared) {
            let _ = own.display.expose_guest(fd, xid);
        }
    }
    lost
}

fn report_watched(peers: &mut [Peer], me: usize) {
    for (xid, (events, old)) in core::mem::take(&mut peers[me].display.embed.watched) {
        let new = owner(peers, xid).and_then(|i| place(&peers[i].display.tree, xid));
        if let Some(new) = new {
            peers[me].display.embed.watched.insert(xid, (events, new));
        }
        let Some(fd) = peers[me].fd.filter(|_| events & STRUCTURE != 0 && new != Some(old)) else { continue };
        let notify = |kind| {
            let mut event = packet(kind);
            put32(&mut event, 4, xid);
            put32(&mut event, 8, xid);
            event
        };
        let Some(new) = new else {
            let _ = send(fd, &notify(17));
            continue;
        };
        if (Place { mapped: old.mapped, ..new }) != old {
            let mut event = notify(22);
            for (at, value) in [(16, new.x as u16), (18, new.y as u16), (20, new.w), (22, new.h)] {
                put16(&mut event, at, value);
            }
            let _ = send(fd, &event);
        }
        if new.mapped != old.mapped {
            let _ = send(fd, &notify(if new.mapped { 19 } else { 18 }));
        }
    }
}

/// Bring new pictures into the windows of the others.
pub(super) fn show(clients: &mut [Connection]) {
    if clients.iter().all(|c| c.display.embed.guests.is_empty()) {
        return;
    }
    let mut peers: Vec<Peer> = clients.iter_mut().map(Peer::of).collect();
    for peer in &mut peers {
        let dirty = peer.display.dirty;
        peer.display.embed.guests.values_mut().for_each(|guest| guest.stale |= dirty);
    }
    // A picture can go on through several connections.
    for _ in 0..DEEPEST {
        let mut again = false;
        for i in 0..peers.len() {
            again |= show_guests(&mut peers, i);
        }
        if !again {
            break;
        }
    }
}

fn show_guests(peers: &mut [Peer], me: usize) -> bool {
    // Wait for the rest of a picture that comes in strips.
    if peers[me].display.image_start.is_some_and(|start| sys::uptime_ms().wrapping_sub(start) < 12) {
        return false;
    }
    let stale = peers[me].display.embed.guests.iter().filter(|(_, guest)| guest.stale);
    let stale: Vec<(u32, u32)> = stale.map(|(&xid, guest)| (xid, guest.parent)).collect();
    let mut shown = false;
    for (xid, parent) in stale {
        let Some(host) = owner(peers, parent) else { continue };
        let Ok([own, host]) = peers.get_disjoint_mut([me, host]) else { continue };
        let (own, host) = (&mut *own.display, &mut *host.display);
        if map_state(&host.tree, xid) != 2 {
            continue;
        }
        let Some(changed) = host.tree.reflect(xid, &own.tree, &mut own.pixels) else { continue };
        if changed {
            host.dirty = true;
            if let Some(guest) = host.embed.guests.get_mut(&host.tree.outermost(xid)) {
                guest.stale = true;
                shown = true;
            }
        }
        if let Some(guest) = own.embed.guests.get_mut(&xid) {
            guest.stale = false;
        }
    }
    shown
}

impl Display {
    /// ReparentWindow into a window of another connection, in the own tree:
    /// there it has no parent now. True if it was mapped and has to be again.
    fn leave_for(&mut self, fd: u32, sequence: u16, b: &[u8]) -> Result<bool> {
        let xid = id(b, 4);
        let mapped = self.tree.get(xid)?.mapped;
        if mapped {
            let mut unmap = [10, 0, 2, 0, 0, 0, 0, 0];
            put32(&mut unmap, 4, xid);
            self.window_event(fd, &unmap, fd, sequence)?;
        }
        let mut leave = b.to_vec();
        put32(&mut leave, 8, ROOT);
        match protocol::reparent(&mut self.tree, &leave, self.root_events, sequence) {
            Ok(events) => for mut event in events {
                event[12..16].copy_from_slice(&b[8..12]);
                send(fd, &event)?;
            },
            Err((code, value)) => send(fd, &error(sequence, code, 7, value))?,
        }
        Ok(mapped)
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
}
