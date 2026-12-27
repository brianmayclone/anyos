//! Whether a visit may begin without asking: a computer that runs out of
//! power while a driver is tried helps nobody.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    /// Plugged in, or a computer without a battery.
    Mains,
    Battery,
    /// There is a place for a battery, but nothing tells about the adapter.
    Unknown,
}

impl Power {
    /// `slots` are places for batteries, `present` the batteries in them, and
    /// `state` has the flags of ACPI: 1 discharging, 2 charging.
    pub fn new(slots: u32, present: Option<u32>, plugged_in: Option<bool>, state: Option<u32>) -> Self {
        let state = state.unwrap_or(0);
        match plugged_in {
            // Without a battery it has to be the mains, whatever is reported.
            _ if slots == 0 || present == Some(0) => Self::Mains,
            Some(true) => Self::Mains,
            Some(false) => Self::Battery,
            None if state & 2 != 0 => Self::Mains,
            None if state & 1 != 0 => Self::Battery,
            None => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Power::{self, *};

    #[test]
    fn judges_power() {
        for (slots, present, plugged, state, want) in [
            (0, None, None, None, Mains),
            (1, Some(0), Some(false), None, Mains),
            (1, Some(1), Some(true), Some(0), Mains),
            // A strong computer can use the battery beside a weak adapter.
            (1, Some(1), Some(true), Some(1), Mains),
            (1, Some(1), Some(false), Some(1), Battery),
            (1, Some(1), None, Some(2), Mains),
            (1, Some(1), None, Some(5), Battery),
            (1, Some(1), None, Some(0), Unknown),
            (2, None, None, None, Unknown),
        ] {
            assert_eq!(Power::new(slots, present, plugged, state), want, "{slots} {present:?} {plugged:?} {state:?}");
        }
    }
}
