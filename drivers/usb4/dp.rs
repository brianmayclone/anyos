// SPDX-License-Identifier: MIT
//! USB4 SST tunnel between a host router and one directly attached dock.
//! The connection manager must own BOTH routers, configure the DP adapter
//! capabilities and reserve bandwidth, HopIDs and credits before programming.
//! Firmware-managed routes must never be passed to this interface.
const ENABLE: u32 = 1 << 31;
const PENDING: u32 = 1 << 28;
const ADAPTER_ENABLE: u32 = 3 << 30;
const AUX: u16 = 8;
const VIDEO: u16 = 9;

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Error {
    Invalid,
    Busy,
    Changed,
    Io,
    Verify,
    Cleanup,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Entry {
    // Config space PATH, offset in DWORDs.
    Path { route: u64, port: u8, offset: u16 },
    // Config space ADAPTER, relative to the DP capability.
    Adapter { route: u64, port: u8 },
}

/// An exclusive, generation-scoped reservation. Every operation must reject
/// a replaced router *before* accessing it. Writes must complete before return.
/// The transport owns timeout bounds, link credits and unplug cleanup.
pub trait Reservation {
    /// Monotonic clock and a bounded sleep outside all spinlocks.
    fn millis(&self) -> u64;
    fn wait_one_ms(&mut self);
    /// Prevent reuse of all resources until the manager has reconciled
    /// the remaining path state, including after an implicit disconnect.
    fn quarantine(&mut self);
    fn read(&mut self, entry: Entry) -> Result<[u32; 2], Error>;
    fn write(&mut self, entry: Entry, words: [u32; 2]) -> Result<(), Error>;
}

#[derive(Clone, Copy)]
pub struct Route {
    pub source: u8,
    pub downstream: u8,
    pub upstream: u8,
    pub sink: u8,
    // Allocated ingress HopIDs on the inter-router link. DP protocol
    // endpoints use fixed IDs, unlike the lane adapter between routers.
    pub video: u16,
    pub aux_out: u16,
    pub aux_in: u16,
    // Per-ingress AUX flow-control credits, in path order from the source
    // to the sink and then back. Video uses pre-reserved non-FC buffers.
    pub credits: [u8; 4],
}

#[derive(Clone, Copy)]
struct Change {
    entry: Entry,
    old: [u32; 2],
    new: [u32; 2],
}

impl Change {
    // Pending is hardware-owned. Ignore it only on an enabled path,
    // never on an adapter or while checking the pre-install snapshot.
    fn installed(&self, mut observed: [u32; 2]) -> bool {
        if matches!(self.entry, Entry::Path { .. }) {
            observed[1] &= !PENDING;
        }
        observed == self.new
    }
}

fn hop(route: u64, port: u8, id: u16, out: u8, next: u16, credits: u8, source: bool) -> Change {
    let first = ENABLE | u32::from(next) | u32::from(out) << 11 | u32::from(credits) << 17;
    let second = if credits == 0 {
        1 | (1 << 8)
    } else {
        1 | (2 << 8) | (1 << 24) | (u32::from(source) << 25)
    };
    Change {
        entry: Entry::Path {
            route,
            port,
            offset: 2 * id,
        },
        old: [0; 2],
        new: [first, second],
    }
}

fn adapter(route: u64, port: u8) -> Change {
    Change {
        entry: Entry::Adapter { route, port },
        old: [0; 2],
        new: [0; 2],
    }
}

impl Route {
    pub(super) fn owns(&self, entry: Entry) -> Result<bool, Error> {
        Ok(self.plan()?.iter().any(|c| c.entry == entry))
    }
    fn plan(&self) -> Result<[Change; 8], Error> {
        let Self {
            source: s,
            downstream: d,
            upstream: u,
            sink: t,
            video: v,
            aux_out: a,
            aux_in: b,
            credits: c,
        } = *self;
        if [s, d, u, t].iter().any(|x| !(1..=63).contains(x))
            || s == d
            || u == t
            || [v, a, b].iter().any(|x| !(8..=2047).contains(x))
            || v == a
            || c.iter().any(|x| !(1..=127).contains(x))
        {
            return Err(Error::Invalid);
        }
        let dock = u64::from(d);
        // Install each path destination first, enable adapters last.
        Ok([
            hop(dock, u, v, t, VIDEO, 0, false),
            hop(0, s, VIDEO, d, v, 0, true),
            hop(dock, u, a, t, AUX, c[1], false),
            hop(0, s, AUX, d, a, c[0], true),
            hop(0, d, b, s, AUX, c[3], false),
            hop(dock, t, AUX, u, b, c[2], true),
            adapter(0, s),
            adapter(dock, t),
        ])
    }
}

#[must_use = "retain the reservation until the display is disconnected"]
pub struct Tunnel<'a, T: Reservation> {
    io: &'a mut T,
    changes: [Change; 8],
    applied: usize,
}

impl<'a, T: Reservation> Tunnel<'a, T> {
    pub fn activate(io: &'a mut T, route: Route) -> Result<Self, Error> {
        let mut changes = route.plan()?;
        // Never displace an existing tunnel. Snapshot all words before
        // committing even one path, including reserved adapter fields.
        for change in &mut changes {
            let old = io.read(change.entry)?;
            match change.entry {
                Entry::Path { .. } if old[0] & ENABLE != 0 || old[1] & PENDING != 0 => {
                    return Err(Error::Busy)
                }
                Entry::Adapter { .. } => {
                    if old[0] & ADAPTER_ENABLE != 0 {
                        return Err(Error::Busy);
                    }
                    change.new = [old[0] | ADAPTER_ENABLE, old[1]];
                }
                _ => (),
            }
            change.old = old;
        }
        let mut tunnel = Self {
            io,
            changes,
            applied: 0,
        };
        if let Err(e) = tunnel.install() {
            tunnel.disconnect()?;
            return Err(e);
        }
        Ok(tunnel)
    }

    fn install(&mut self) -> Result<(), Error> {
        for change in self.changes {
            if self.io.read(change.entry)? != change.old {
                return Err(Error::Changed);
            }
            // Include even a timed-out write: it may have reached the router.
            self.applied += 1;
            self.io.write(change.entry, change.new)?;
            if !change.installed(self.io.read(change.entry)?) {
                return Err(Error::Verify);
            }
        }
        Ok(())
    }

    fn restore(&mut self) -> Result<(), Error> {
        while self.applied != 0 {
            let c = self.changes[self.applied - 1];
            let current = self.io.read(c.entry).map_err(|_| Error::Cleanup)?;
            if current != c.old {
                // Refuse to overwrite a changed or replaced route.
                if !c.installed(current) {
                    return Err(Error::Cleanup);
                }
                if matches!(c.entry, Entry::Path { .. }) {
                    self.io
                        .write(c.entry, [c.new[0] & !ENABLE, c.new[1]])
                        .map_err(|_| Error::Cleanup)?;
                    let mut drained = false;
                    let started = self.io.millis();
                    for _ in 0..=500 {
                        let words = self.io.read(c.entry).map_err(|_| Error::Cleanup)?;
                        if words[0] != (c.new[0] & !ENABLE) || words[1] & !PENDING != c.new[1] {
                            return Err(Error::Cleanup);
                        }
                        if words[1] & PENDING == 0 {
                            drained = true;
                            break;
                        }
                        if self.io.millis().wrapping_sub(started) >= 500 {
                            break;
                        }
                        self.io.wait_one_ms();
                    }
                    if !drained {
                        return Err(Error::Cleanup);
                    }
                }
                self.io.write(c.entry, c.old).map_err(|_| Error::Cleanup)?;
                if self.io.read(c.entry).map_err(|_| Error::Cleanup)? != c.old {
                    return Err(Error::Cleanup);
                }
            }
            self.applied -= 1;
        }
        Ok(())
    }

    pub fn disconnect(mut self) -> Result<(), Error> {
        let result = self.restore();
        // On failure the reservation owner must quarantine the route.
        // Never repeat writes implicitly after returning a cleanup error.
        if result.is_err() {
            self.io.quarantine();
        }
        self.applied = 0;
        result
    }
}

impl<T: Reservation> Drop for Tunnel<'_, T> {
    fn drop(&mut self) {
        if self.restore().is_err() {
            self.io.quarantine();
        }
    }
}
