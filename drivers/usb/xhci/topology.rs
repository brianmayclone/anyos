//! xHCI slot context routing (section 6.2.2). Each external hub adds
//! one nibble. A USB 2 single-TT hub uses alternate setting zero.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Path {
    pub root: u8,
    pub route: u32,
    pub depth: u8,
    pub tt: u32,
}

impl Path {
    pub fn child(self, port: u8, translator: Option<u8>) -> Option<Self> {
        if self.depth >= 5 || port == 0 || port > 15 {
            return None;
        }
        Some(Self {
            root: self.root,
            route: self.route | (u32::from(port) << (4 * self.depth)),
            depth: self.depth + 1,
            // Descendants of a full-speed hub inherit its upstream TT.
            tt: translator.map_or(self.tt, |slot| u32::from(slot) | (u32::from(port) << 8)),
        })
    }

    pub fn context(self, speed: u32, highest: usize, ports: u8, think: u8) -> [u32; 3] {
        [
            self.route | (speed << 20) | (u32::from(ports != 0) << 26) | ((highest as u32) << 27),
            ((u32::from(self.root) + 1) << 16) | (u32::from(ports) << 24),
            self.tt | (u32::from(think & 3) << 16),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downstream_route_keeps_root_and_nearest_translator() {
        let root = Path {
            root: 3,
            ..Path::default()
        };
        let high = root.child(2, None).unwrap();
        let full = high.child(4, Some(7)).unwrap();
        let low = full.child(1, None).unwrap();
        assert_eq!(low.context(2, 3, 0, 0), [0x18200142, 4 << 16, 0x407]);
        assert_eq!(high.context(3, 2, 6, 2), [0x14300002, 0x06040000, 2 << 16]);
    }
    #[test]
    fn route_never_overlaps_speed_or_another_port() {
        let mut path = Path::default();
        assert!(path.child(0, None).is_none());
        assert!(path.child(16, None).is_none());
        for _ in 0..5 {
            path = path.child(15, None).unwrap();
        }
        assert_eq!(path.route, 0xfffff);
        assert!(path.child(1, None).is_none());
    }
}

/// Only the boot scan may wait synchronously for debounce. During normal
/// operation the next 500 ms scan supplies the quiet interval.
#[derive(Clone, Copy, Default)]
pub(super) enum RootPort {
    #[default]
    Empty,
    Pending(u8),
    Bound,
    /// Bound before the controller was started anew, which knows no device yet
    Stale,
}

impl RootPort {
    /// Returns (detach previous device, attempt enumeration now).
    pub fn scan(
        &mut self,
        boot: bool,
        connected: bool,
        changed: bool,
        enabled: bool,
    ) -> (bool, bool) {
        let bound = matches!(self, Self::Bound | Self::Stale);
        // The port may look as if nothing had happened.
        let changed = changed || matches!(self, Self::Stale);
        if !connected {
            *self = Self::Empty;
            return (bound, false);
        }
        if bound && !changed && enabled {
            return (false, false);
        }
        if changed || !matches!(self, Self::Pending(_)) {
            *self = Self::Pending(0);
            if !boot {
                return (bound, false);
            }
        }
        if let Self::Pending(attempts) = self {
            // Some devices need seconds after power on. Later attempts are
            // rare, because each may wait for a timeout.
            *attempts = attempts.saturating_add(1);
            return (bound, matches!(*attempts, 1..=3 | 10 | 20 | 40));
        }
        (bound, false)
    }

    /// The controller was started anew. Its devices have to be set up again.
    pub fn restarted(&mut self) {
        *self = if matches!(self, Self::Bound | Self::Stale) { Self::Stale } else { Self::Empty };
    }

    /// Once all attempts are used up
    pub fn try_again(&mut self) {
        if matches!(self, Self::Pending(40..)) {
            *self = Self::Pending(0);
        }
    }

    pub fn attempts(self) -> u8 {
        if let Self::Pending(attempts) = self { attempts } else { 0 }
    }
}

#[test]
fn debounce_retry_and_replacement() {
    let mut p = RootPort::Empty;
    assert_eq!(p.scan(false, true, true, false), (false, false));
    for _ in 0..3 {
        assert_eq!(p.scan(false, true, false, false), (false, true));
    }
    for attempt in 4..=255 {
        let again = matches!(attempt, 10 | 20 | 40);
        assert_eq!(p.scan(false, true, false, false), (false, again));
    }
    assert_eq!(p.scan(false, true, false, false), (false, false));
    assert_eq!(p.scan(false, false, true, false), (false, false));
    assert_eq!(p.scan(true, true, false, true), (false, true));
    p = RootPort::Pending(39);
    p.try_again();
    assert_eq!(p.attempts(), 39);
    p = RootPort::Pending(40);
    p.try_again();
    assert_eq!(p.scan(false, true, false, false), (false, true));
    p = RootPort::Bound;
    p.try_again();
    assert_eq!(p.scan(false, true, false, true), (false, false));
    assert_eq!(p.scan(false, true, true, true), (true, false));
    assert_eq!(p.scan(false, true, false, true), (false, true));
    p = RootPort::Bound;
    assert_eq!(p.scan(false, true, false, false), (true, false));
}

#[test]
fn devices_come_back_after_a_restart_even_on_quiet_ports() {
    let mut p = RootPort::Bound;
    p.restarted();
    p.restarted();
    assert_eq!(p.scan(false, true, false, true), (true, false));
    assert_eq!(p.scan(false, true, false, true), (false, true));
    // One that is gone is removed as well.
    p = RootPort::Bound;
    p.restarted();
    assert_eq!(p.scan(false, false, false, false), (true, false));
    assert_eq!(p.scan(false, false, false, false), (false, false));
    // One that was given up gets new attempts.
    p = RootPort::Pending(40);
    p.restarted();
    assert_eq!(p.scan(false, true, false, true), (false, false));
    assert_eq!(p.scan(false, true, false, true), (false, true));
}
