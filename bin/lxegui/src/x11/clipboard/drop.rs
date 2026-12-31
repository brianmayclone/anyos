//! A desktop file drop appears as a short-lived XDND source. Only begin
//! after release over an aware window. Hover and Escape transfer no paths.
use super::*;

#[derive(Default)]
pub(crate) struct Target {
    data: Rc<RefCell<Option<(i32, i32, Vec<u8>)>>>,
}

impl Target {
    pub(crate) fn attach(canvas: &ui::Canvas) -> Self {
        let target = Self::default();
        canvas.set_drop_target(true);
        canvas.set_drop_formats(ui::dnd_format_mask(ui::DND_FORMAT_FILES));
        canvas.on_drag_enter(|_| {
            ui::drag_accept(ui::DND_EFFECT_COPY);
        });
        let data = target.data.clone();
        canvas.on_drop(move |_| {
            let Some((x, y)) = ui::drag_pos() else { return };
            let (mut paths, format) = ui::drag_get_payload();
            if format != ui::DND_FORMAT_FILES || paths.is_empty() || paths.last() == Some(&0) {
                return;
            }
            paths.push(0);
            if let Some(list) = super::super::file_paths::to_linux(&paths) {
                data.replace(Some((x, y, list)));
            }
        });
        target
    }
}

pub(super) struct Drop {
    base: u32,
    xid: u32,
    view: alloc::rc::Weak<RefCell<Vec<(u8, u8, i32, i32, u16)>>>,
    start: u32,
    pub(super) selection: u32,
    files: u32,
    copy: u32,
    status: u32,
    finished: u32,
    released: bool,
    bytes: Option<Vec<u8>>,
}

impl Drop {
    fn message(&self, clients: &[Connection], kind: u32, data: [u32; 4]) {
        let mut event = [0; 32];
        event[0] = 33 | 0x80;
        event[1] = 32;
        put32(&mut event, 4, self.xid);
        put32(&mut event, 8, kind);
        put32(&mut event, 12, WINDOW);
        for (i, value) in data.into_iter().enumerate() {
            put32(&mut event, 16 + 4 * i, value);
        }
        post(clients, self.base, event);
    }

    pub(super) fn begin(
        clients: &mut [Connection],
        selections: &mut protocol::Selections,
        now: u32,
    ) -> Option<Self> {
        let (base, xid, view, xy, bytes) = clients.iter().find_map(|client| {
            let scale = client.display.desktop.scale;
            client.display.views.iter().find_map(|(&xid, v)| {
                let (x, y, bytes) = v.drop_target.data.take()?;
                let (left, top) = v.window.get_position();
                let x = left + dpi::edge(x, scale);
                let y = top + dpi::edge(y, scale) + v.title() as i32;
                let xy = (x as u32 & 0xffff) << 16 | (y as u32 & 0xffff);
                Some((client.base, xid, Rc::downgrade(&v.inputs), xy, bytes))
            })
        })?;
        let state = &mut bridge(clients)?.state;
        let aware = state.intern(b"XdndAware");
        let selection = state.intern(b"XdndSelection");
        if selections.owner(selection).is_some() {
            return None;
        }
        let enter = state.intern(b"XdndEnter");
        let position = state.intern(b"XdndPosition");
        let offer = Self {
            base,
            xid,
            view,
            start: now,
            selection,
            files: state.intern(b"text/uri-list"),
            copy: state.intern(b"XdndActionCopy"),
            status: state.intern(b"XdndStatus"),
            finished: state.intern(b"XdndFinished"),
            released: false,
            bytes: Some(bytes),
        };
        let target = clients.iter().find(|c| c.base == base)?;
        let version = target.display.state.property(xid, aware)?;
        if version.len() < 4 || id(version, 0) < 3 {
            return None;
        }
        let version = id(version, 0).min(5);
        set_owner(now, clients, selections, selection, WINDOW);
        offer.message(clients, enter, [version << 24, offer.files, 0, 0]);
        offer.message(clients, position, [0, xy, now, offer.copy]);
        Some(offer)
    }

    pub(super) fn alive(&self, now: u32, selections: &protocol::Selections) -> bool {
        self.view.upgrade().is_some()
            && now.wrapping_sub(self.start) < 5000
            && selections.owner(self.selection).is_some_and(|o| o.0 == BASE)
    }

    pub(super) fn reply(&mut self, e: &[u8; 32], clients: &mut [Connection]) -> bool {
        if e[1] != 32 || id(e, 4) != WINDOW || id(e, 12) != self.xid {
            return true;
        }
        let kind = id(e, 8);
        if kind == self.status && !self.released {
            let Some(own) = bridge(clients) else { return false };
            if id(e, 16) & 1 == 0 || id(e, 28) != self.copy {
                let leave = own.state.intern(b"XdndLeave");
                self.message(clients, leave, [0; 4]);
                return false;
            }
            self.released = true;
            let drop = own.state.intern(b"XdndDrop");
            self.message(clients, drop, [0, self.start, 0, 0]);
        }
        kind != self.finished
    }

    pub(super) fn take(&mut self, base: u32, target: u32) -> Option<(u32, u8, Vec<u8>)> {
        if self.released && base == self.base && target == self.files {
            Some((self.files, 8, self.bytes.take()?))
        } else {
            None
        }
    }
}
