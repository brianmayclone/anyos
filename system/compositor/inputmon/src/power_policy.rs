//! Warning state belongs to the desktop session, not a particular popup.
//! Unknown samples and brief adapter reconnects must not rearm a warning.
use anyos_std::sys::PowerSources;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Level {
    #[default]
    Normal,
    Low,
    Critical,
}

/// Preserve a known tray item across a failed poll without displaying stale
/// telemetry. Only a successful sample can establish or remove a battery.
pub fn tray_sample(
    previous: Option<PowerSources>,
    sample: Option<PowerSources>,
) -> Option<PowerSources> {
    match sample {
        Some(p) if p.slots == 0 || p.present == Some(0) => None,
        Some(p) => Some(p),
        None => previous.map(|p| PowerSources {
            slots: p.slots,
            present: None,
            plugged_in: None,
            state: None,
            percent: None,
        }),
    }
}

pub fn fill_width(percent: u32) -> u32 {
    if percent == 0 {
        0
    } else {
        ((percent.min(100) * 10 + 50) / 100).max(1)
    }
}

pub fn level(p: PowerSources) -> Level {
    if !matches!(p.present, Some(1..)) {
        return Level::Normal;
    }
    // A dock can report AC present while supplying less power than the
    // machine draws. Trust explicit _BST critical and discharging flags.
    if p.state.is_some_and(|s| s & 4 != 0) {
        return Level::Critical;
    }
    if p.state != Some(1) && (p.plugged_in != Some(false) || p.state == Some(2)) {
        return Level::Normal;
    }
    match p.percent {
        Some(0..=5) => Level::Critical,
        Some(6..=15) => Level::Low,
        _ => Level::Normal,
    }
}

#[derive(Default)]
pub struct Alerts(Level);
impl Alerts {
    pub fn update(&mut self, p: PowerSources) -> Option<Level> {
        let next = level(p);
        if p.slots == 0 || p.present == Some(0) {
            self.0 = Level::Normal;
        } else if next > self.0 {
            self.0 = next;
            return Some(next);
        } else if p.present.is_some() && !p.state.is_some_and(|s| s & 4 != 0) {
            // Recover only beyond a hysteresis band. A one-percent fluctuation
            // near either boundary cannot produce more banners.
            match p.percent {
                Some(20..) => self.0 = Level::Normal,
                Some(9..) if self.0 == Level::Critical => self.0 = Level::Low,
                _ => {}
            }
        }
        None
    }
}
