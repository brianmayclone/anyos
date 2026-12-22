// SPDX-License-Identifier: MIT
//! Brightness of a notebook panel on Intel graphics. The chipset makes a pulse
//! signal, whose share of on-time is the brightness. The firmware has set it up
//! already, so only that share changes. Register layout as in Intel's
//! programmer's reference and the i915 driver (MIT).

const CONTROL: u32 = 0xc_8250;
const SECOND: u32 = 0xc_8254;
const DUTY: u32 = 0xc_8258;
const ENABLE: u32 = 1 << 31;
/// A panel without light cannot show how to undo it.
const DARKEST: u32 = 5;

pub trait Registers {
    fn read(&self, at: u32) -> u32;
    fn write(&self, at: u32, value: u32);
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Layout {
    /// Sunrise and Union Point: period and on-time share a register.
    Shared,
    /// Cannon Point and later
    Split,
}
/// By the device number of the chipset's ISA bridge (00:1f.0)
pub fn layout(bridge: u16) -> Option<Layout> {
    match bridge & 0xff80 {
        0xa100 | 0x9d00 | 0xa280 => Some(Layout::Shared),
        // Cannon, Comet, Ice, Tiger, Alder and Raptor Point
        0xa300 | 0x9d80 | 0x0280 | 0x0680 | 0x3480 | 0xa080 | 0x4380 | 0x7a80 | 0x5180 | 0x7a00 => {
            Some(Layout::Split)
        }
        _ => None,
    }
}
fn values(r: &impl Registers, layout: Layout) -> Option<(u32, u32)> {
    if r.read(CONTROL) & ENABLE == 0 {
        return None; // no panel, or one that takes its brightness another way
    }
    let second = r.read(SECOND);
    let (period, on) = match layout {
        Layout::Shared => (second >> 16, second & 0xffff),
        Layout::Split => (second, r.read(DUTY)),
    };
    (period >= 100 && period < 1 << 24 && on <= period).then_some((period, on))
}
/// Percent, or none without a panel on this signal
pub fn get(r: &impl Registers, layout: Layout) -> Option<u32> {
    values(r, layout).map(|(period, on)| ((u64::from(on) * 100 + u64::from(period) / 2) / u64::from(period)) as u32)
}
/// No light, until `set`
pub fn off(r: &impl Registers, layout: Layout) {
    if let Some((period, _)) = values(r, layout) {
        match layout {
            Layout::Shared => r.write(SECOND, period << 16),
            Layout::Split => r.write(DUTY, 0),
        }
    }
}
pub fn set(r: &impl Registers, layout: Layout, percent: u32) -> bool {
    let Some((period, _)) = values(r, layout) else { return false };
    let on = (u64::from(period) * u64::from(percent.clamp(DARKEST, 100)) / 100) as u32;
    match layout {
        Layout::Shared => r.write(SECOND, period << 16 | on),
        Layout::Split => r.write(DUTY, on),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};
    struct Mock(RefCell<HashMap<u32, u32>>);
    impl Registers for Mock {
        fn read(&self, at: u32) -> u32 {
            *self.0.borrow().get(&at).unwrap_or(&0)
        }
        fn write(&self, at: u32, value: u32) {
            assert_ne!(at, CONTROL);
            self.0.borrow_mut().insert(at, value);
        }
    }
    fn mock(all: &[(u32, u32)]) -> Mock {
        Mock(RefCell::new(all.iter().copied().collect()))
    }
    #[test]
    fn share_of_the_signal_is_the_brightness() {
        let split = mock(&[(CONTROL, ENABLE), (SECOND, 96_000), (DUTY, 48_000)]);
        assert_eq!(get(&split, Layout::Split), Some(50));
        assert!(set(&split, Layout::Split, 75) && split.read(DUTY) == 72_000 && split.read(SECOND) == 96_000);
        let shared = mock(&[(CONTROL, ENABLE), (SECOND, 7500 << 16 | 7500)]);
        assert_eq!(get(&shared, Layout::Shared), Some(100));
        assert!(set(&shared, Layout::Shared, 20) && shared.read(SECOND) == 7500 << 16 | 1500);
        off(&shared, Layout::Shared);
        assert_eq!(shared.read(SECOND), 7500 << 16);
        assert!(set(&shared, Layout::Shared, 20));
        // Never dark, never beyond the period
        assert!(set(&split, Layout::Split, 0) && get(&split, Layout::Split) == Some(5));
        assert!(set(&split, Layout::Split, 900) && get(&split, Layout::Split) == Some(100));
    }
    #[test]
    fn unknown_or_unused_signals_stay_alone() {
        for bad in [mock(&[]), mock(&[(SECOND, 96_000), (DUTY, 1)]), mock(&[(CONTROL, ENABLE)]),
            mock(&[(CONTROL, ENABLE), (SECOND, 200), (DUTY, 300)]), mock(&[(CONTROL, !0), (SECOND, !0), (DUTY, !0)])]
        {
            let before = bad.0.borrow().clone();
            assert!(get(&bad, Layout::Split).is_none() && !set(&bad, Layout::Split, 50));
            assert_eq!(before, *bad.0.borrow());
        }
        assert_eq!([layout(0x0284), layout(0x9d4e), layout(0x5182), layout(0x2918)],
            [Some(Layout::Split), Some(Layout::Shared), Some(Layout::Split), None]);
    }
}
