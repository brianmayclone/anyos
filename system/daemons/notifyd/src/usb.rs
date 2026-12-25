//! Coalesce a dock's interfaces into one notification after two stable samples.
//! Only use the cached inventory. Never wake the hardware or trust USB strings.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct Device {
    key: [u8; 7],
    kind: u8,
}

#[derive(Default)]
pub struct Monitor {
    previous: Option<Snapshot>,
    settled: Option<Snapshot>,
    /// Name of the device icon that belongs to the last message.
    pub icon: &'static str,
}

#[derive(Clone, PartialEq, Eq)]
struct Snapshot {
    devices: [Device; 256],
    len: usize,
}

impl Snapshot {
    fn contains(&self, device: &Device) -> bool {
        self.devices[..self.len].iter().any(|d| d.key == device.key)
    }
}

impl Monitor {
    pub fn pending(&self) -> bool {
        self.previous != self.settled
    }

    pub fn sample(&mut self, data: &[u8], count: usize, german: bool) -> Option<&'static str> {
        // A full buffer may be truncated. Re-establish a silent baseline
        // after that, or after a denied/unavailable inventory.
        if count >= 256
            || count >= data.len() / 32 && data.len() >= 64 * 32
            || count > data.len() / 32
        {
            *self = Self::default();
            return None;
        }
        let mut current = Snapshot {
            devices: [Device::default(); 256],
            len: 0,
        };
        for row in data.chunks_exact(32).take(count) {
            if row[11] != 1 || row[7] == 9 {
                continue;
            }
            let device = Device {
                key: [row[0], row[1], row[2], row[3], row[4], row[5], row[10]],
                kind: match (row[7], row[8], row[9]) {
                    (3, 1, 1) => 1,
                    (3, 1, 2) => 2,
                    (8, _, _) => 3,
                    (2, 2, 255) | (2, 6 | 13, _) | (224, 1, 3) => 4,
                    (1, _, _) => 5,
                    _ => 0,
                },
            };
            if !current.contains(&device) {
                current.devices[current.len] = device;
                current.len += 1;
            }
        }
        if self.previous.as_ref() != Some(&current) {
            if self.previous.is_none() {
                self.settled = Some(current.clone());
            }
            self.previous = Some(current);
            return None;
        }
        let old = self.settled.as_ref()?;
        if old == &current {
            return None;
        }
        let mut added = current.devices[..current.len]
            .iter()
            .filter(|d| !old.contains(d));
        let kind = added.next().map(|d| d.kind);
        let multiple = added.next().is_some();
        self.settled = Some(current);
        let kind = kind?;
        self.icon = match kind {
            1 if !multiple => "keyboard",
            2 if !multiple => "mouse",
            3 if !multiple => "storage",
            4 if !multiple => "network",
            5 if !multiple => "audio",
            _ => "usb",
        };
        let (en, de) = match kind {
            _ if multiple => ("USB devices connected", "USB-Geräte verbunden"),
            1 => ("Keyboard connected", "Tastatur verbunden"),
            2 => ("Mouse connected", "Maus verbunden"),
            3 => ("USB storage connected", "USB-Speicher verbunden"),
            4 => ("Network adapter connected", "Netzwerkadapter verbunden"),
            5 => ("Audio device connected", "Audiogerät verbunden"),
            _ => ("USB device connected", "USB-Gerät verbunden"),
        };
        Some(if german { de } else { en })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(addr: u8, class: u8, binding: u8) -> [u8; 32] {
        let mut r = [0; 32];
        r[4] = addr;
        r[7..12].copy_from_slice(&[class, 1, 1, 3, binding]);
        r
    }
    #[test]
    fn quiet_boot_composites_hubs_and_failed_probes() {
        let mut m = Monitor::default();
        let k = row(1, 3, 1);
        assert_eq!(m.sample(&k, 1, false), None);
        let group = [k, row(1, 8, 1), row(2, 9, 1), row(3, 3, 2)].concat();
        for _ in 0..3 {
            assert_eq!(m.sample(&group, 4, false), None);
        }
        let ready = [k, row(3, 3, 1)].concat();
        assert_eq!(m.sample(&ready, 2, true), None);
        assert_eq!(m.sample(&ready, 2, true), Some("Tastatur verbunden"));
        assert_eq!(m.sample(&ready, 2, true), None);
    }
    #[test]
    fn large_dock_and_cached_revision() {
        let mut m = Monitor::default();
        let mut rows = [0; 256 * 32];
        assert_eq!(m.sample(&rows, 0, false), None);
        assert!(!m.pending());
        rows[64 * 32..65 * 32].copy_from_slice(&row(9, 3, 1));
        assert_eq!(m.sample(&rows, 65, false), None);
        assert!(m.pending());
        assert_eq!(m.sample(&rows, 65, false), Some("Keyboard connected"));
        assert!(!m.pending());
    }

    #[test]
    fn dock_removal_bounce_and_reconnect() {
        let mut m = Monitor::default();
        let dock = [row(1, 3, 1), row(2, 8, 1)].concat();
        for _ in 0..2 {
            assert_eq!(m.sample(&[], 0, false), None);
            assert_eq!(m.sample(&[], 0, false), None);
            assert_eq!(m.sample(&dock, 2, false), None);
            assert_eq!(m.sample(&dock, 2, false), Some("USB devices connected"));
            assert_eq!(m.sample(&[], 0, false), None);
            assert_eq!(m.sample(&dock, 2, false), None);
            assert_eq!(m.sample(&dock, 2, false), None);
        }
    }
}
