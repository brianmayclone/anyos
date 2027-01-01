//! Linux windows that the user resizes or maximizes on the desktop.
use super::protocol::{id, State};
use super::*;

/// Largest edge of a drawable
const LARGEST: u32 = 4096;

/// What a program allows in WM_NORMAL_HINTS (ICCCM 4.1.2.3)
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Limits {
    min: (u32, u32),
    max: (u32, u32),
}

impl Limits {
    fn parse(hints: &[u8]) -> Self {
        let has = |bit: u32, end: usize| hints.len() >= end && id(hints, 0) & bit != 0;
        let size = |at| (id(hints, at).clamp(1, 32767), id(hints, at + 4).clamp(1, 32767));
        let min = if has(1 << 4, 28) { size(20) } else { (1, 1) };
        let max = if has(1 << 5, 36) { size(28) } else { (32767, 32767) };
        Self { min, max: (max.0.max(min.0), max.1.max(min.1)) }
    }

    fn resizable(self) -> bool {
        self.min.0 < self.max.0 || self.min.1 < self.max.1
    }

    fn fit(self, (w, h): (u32, u32)) -> (u32, u32) {
        (w.clamp(self.min.0, self.max.0), h.clamp(self.min.1, self.max.1))
    }

    /// The size for a window that would not fit on the desktop. Shrinking its
    /// picture instead leaves the text blurred, and menus open beside their
    /// titles. That remains for windows that cannot be so small.
    pub fn within(self, size: (u32, u32), area: (u32, u32)) -> (u32, u32) {
        (size.0.min(area.0.max(self.min.0)), size.1.min(area.1.max(self.min.1)))
    }
}

/// Events of the desktop that wait for the X11 connection
#[derive(Default)]
pub(super) struct Changes {
    pub resized: Rc<Cell<bool>>,
    pub maximized: Rc<Cell<Option<bool>>>,
    /// How fast the program draws
    pub pace: super::pace::Pace,
    /// The window got a size that its program refused. It returns to the
    /// nearest allowed one when the user has let go.
    settle: Cell<Option<u32>>,
    /// The program or the user wants the window maximized
    maximal: Cell<bool>,
    /// When the program last learned a size
    told: Cell<u32>,
}

impl State {
    pub(super) fn limits(&self, xid: u32) -> Limits {
        const WM_NORMAL_HINTS: u32 = 40;
        Limits::parse(self.property(xid, WM_NORMAL_HINTS).unwrap_or(&[]))
    }

    pub(super) fn resizable(&self, xid: u32) -> bool {
        !self.borderless(xid) && self.limits(xid).resizable()
    }
}

impl Display {
    /// Whether the desktop decides on the place and size of this window. A late
    /// ConfigureWindow can still carry the size from before maximization. The
    /// desktop owns both axes until it restores the frame, and the client is
    /// told the geometry it actually has.
    pub(super) fn desktop_sizes(&self, xid: u32, mask: u32) -> bool {
        self.views.get(&xid).is_some_and(|v| {
            v.windowed.is_some() || (mask & 0xf != 0 && v.restore.iter().all(Option::is_some))
        })
    }

    /// Older programs take away the border and fill the screen instead of asking for
    /// fullscreen. A window that shows what is behind it stays a window, and so does the
    /// background of a file manager.
    pub(super) fn fills_screen(&self, xid: u32) -> bool {
        let Ok(surface) = self.tree.get(xid) else { return false };
        (surface.w as u32, surface.h as u32) == self.desktop.screen
            && surface.depth != 32
            && self.state.borderless(xid)
            && !self.state.is_background(xid)
            && !self.tree.shapes.is_cut(xid)
    }

    /// Deliver what happened to the frames since the last call.
    pub(super) fn window_changes(&mut self, fd: u32) -> Result<()> {
        const QUIET_MS: u32 = 300;
        // Programs renew all their picture buffers for every size.
        const BETWEEN_MS: u32 = 50;
        for xid in self.views.keys().copied().collect::<Vec<_>>() {
            let view = &self.views[&xid];
            // Going to fullscreen and back has its own way.
            if view.windowed.is_some() || view.fullscreen_event.get().is_some() {
                view.changes.resized.set(false);
                continue;
            }
            if let Some(on) = view.changes.maximized.take() {
                self.maximized_by_user(fd, xid, on)?;
            }
            let changes = &self.views[&xid].changes;
            let now = sys::uptime_ms();
            if changes.resized.get() && now.wrapping_sub(changes.told.get()) >= BETWEEN_MS {
                changes.resized.set(false);
                changes.told.set(now);
                self.resized_by_user(fd, xid)?;
            }
            let view = &self.views[&xid];
            if view.changes.settle.get().is_some_and(|at| sys::uptime_ms().wrapping_sub(at) >= QUIET_MS) {
                view.changes.settle.set(None);
                let (w, h) = view.display_size.get();
                let (w, h) = self.desktop.logical(w, h);
                view.window.resize(w, h);
            }
        }
        Ok(())
    }

    fn resized_by_user(&mut self, fd: u32, xid: u32) -> Result<()> {
        let view = &self.views[&xid];
        let frame = view.window.get_size();
        let shown = view.display_size.get();
        view.changes.settle.set(None);
        // Also reported after the program itself chose the size
        if frame == self.desktop.logical(shown.0, shown.1) || frame.0 == 0 || frame.1 == 0 {
            return Ok(());
        }
        let scale = self.desktop.scale;
        let wanted = (dpi::scale_size(frame.0, scale), dpi::scale_size(frame.1, scale));
        let size = self.state.limits(xid).fit(wanted);
        let size = (size.0.min(LARGEST), size.1.min(LARGEST));
        if size != wanted {
            view.changes.settle.set(Some(sys::uptime_ms()));
        }
        let s = self.tree.get(xid)?;
        if size != (s.w as u32, s.h as u32) && self.tree.resize(xid, size.0, size.1).is_err() {
            // Without memory for the new size the picture stays as it was.
            view.changes.settle.set(Some(sys::uptime_ms()));
            return Ok(());
        }
        let (lw, lh) = self.desktop.logical(size.0, size.1);
        if !view.canvas.set_pixel_size(size.0, size.1) && (lw, lh) != size {
            return Err("device pixel canvas unavailable");
        }
        view.canvas.set_size(lw, lh);
        view.display_size.set(size);
        self.dirty = true;
        self.sync_origin(xid)?;
        self.configure_notify(fd, xid)?;
        self.expose(fd, xid)
    }

    /// A window that already fills the desktop gets a smaller size first, so
    /// there is one to return to. Some programs ask twice. The desktop ignores
    /// the second time, so the window must not get smaller again.
    pub(super) fn ask_to_maximize(&mut self, xid: u32, on: bool) -> Result<()> {
        let s = self.tree.get(xid)?;
        let (w, h) = (s.w as u32, s.h as u32);
        let view = &self.views[&xid];
        let (left, top, aw, ah) = self.desktop.area;
        let title = view.title();
        let first = !view.changes.maximal.replace(on);
        if let Some((x, y, w, h)) = size_to_return(on && first, (w, h), (aw, ah.saturating_sub(title))) {
            let (lw, lh) = self.desktop.logical(w, h);
            view.move_client((left + x) as i32, (top + title + y) as i32, self.desktop.scale);
            view.window.resize(lw, lh);
        }
        view.window.set_maximized(on);
        Ok(())
    }

    /// The compositor has already changed the frame. Programs only learn the
    /// state, and later the size. They draw their own buttons after it.
    fn maximized_by_user(&mut self, fd: u32, xid: u32, on: bool) -> Result<()> {
        self.views[&xid].changes.maximal.set(on);
        let axes = [b"_NET_WM_STATE_MAXIMIZED_HORZ".as_slice(), b"_NET_WM_STATE_MAXIMIZED_VERT"]
            .map(|name| self.state.atom(name).unwrap_or(0));
        let Some((atom, _, updated)) = self.state.change_wm_state(xid, on as u32, axes) else {
            return Ok(());
        };
        let s = self.tree.get(xid)?;
        let events = s.events;
        let old = [Some((s.x, s.w as u32)), Some((s.y, s.h as u32))];
        self.views.get_mut(&xid).unwrap().restore = if on { old } else { [None; 2] };
        self.state.publish_state(xid, atom, updated);
        if events & (1 << 22) != 0 {
            let mut event = packet(28);
            put32(&mut event, 4, xid);
            put32(&mut event, 8, atom);
            put32(&mut event, 12, sys::uptime_ms());
            send(fd, &event)?;
        }
        Ok(())
    }

    /// Dragging the left or upper edge also moves the window.
    fn sync_origin(&mut self, xid: u32) -> Result<()> {
        let origin = self.views[&xid].client_origin(self.desktop.scale);
        let surface = self.tree.get_mut(xid)?;
        (surface.x, surface.y) = origin;
        Ok(())
    }
}

/// Place and size inside the work area for a window without a usable one.
fn size_to_return(on: bool, (w, h): (u32, u32), (aw, ah): (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let unusable = w < 64 || h < 64 || (w >= aw && h >= ah);
    (on && unusable).then(|| (aw / 8, ah / 8, (aw * 3 / 4).max(1), (ah * 3 / 4).max(1)))
}

#[cfg(test)]
mod tests {
    use super::{size_to_return, Limits};

    #[test]
    fn a_maximized_window_has_a_size_to_return_to() {
        let area = (1024, 640);
        assert_eq!(size_to_return(true, (1024, 640), area), Some((128, 80, 768, 480)));
        assert_eq!(size_to_return(true, (1, 1), area), Some((128, 80, 768, 480)));
        assert_eq!(size_to_return(true, (1024, 400), area), None);
        assert_eq!(size_to_return(false, (1024, 640), area), None);
    }

    fn hints(flags: u32, min: (u32, u32), max: (u32, u32)) -> Vec<u8> {
        let mut words = [0u32; 18];
        words[0] = flags;
        (words[5], words[6], words[7], words[8]) = (min.0, min.1, max.0, max.1);
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn follows_the_hints_of_the_program() {
        assert!(Limits::parse(&[]).resizable());
        assert!(!Limits::parse(&hints(48, (640, 480), (640, 480))).resizable());
        assert!(Limits::parse(&hints(0, (640, 480), (640, 480))).resizable());
        let one_way = Limits::parse(&hints(48, (200, 100), (800, 100)));
        assert!(one_way.resizable());
        assert_eq!(one_way.fit((900, 300)), (800, 100));
        assert_eq!(Limits::parse(&hints(16, (200, 100), (0, 0))).fit((50, 4000)), (200, 4000));
        assert_eq!(Limits::parse(&hints(48, (200, 100), (10, 10))).fit((50, 50)), (200, 100));
    }

    #[test]
    fn a_window_fits_on_the_desktop_unless_its_program_forbids_it() {
        let area = (1024, 640);
        let free = Limits::parse(&[]);
        assert_eq!(free.within((1024, 768), area), (1024, 640));
        assert_eq!(free.within((1600, 300), area), (1024, 300));
        assert_eq!(free.within((400, 300), area), (400, 300));
        assert_eq!(Limits::parse(&hints(16, (200, 700), (0, 0))).within((1100, 900), area), (1024, 700));
        assert_eq!(Limits::parse(&hints(16, (900, 100), (0, 0))).within((400, 300), area), (400, 300));
    }
}
