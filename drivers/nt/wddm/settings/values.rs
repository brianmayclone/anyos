// SPDX-License-Identifier: MIT
//! What the settings of wdm.h mean, as numbers and names of Microsoft's public headers,
//! and who still has to hear about them
#[cfg(not(test))]
use alloc::vec::Vec;

/// As it lies in memory
pub type Guid = [u8; 16];
const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}
/// GUID_ACDC_POWER_SOURCE: 0 mains, 1 battery
pub const SOURCE: Guid = guid(0x5d3e9a59, 0xe9d5, 0x4b00, [0xa6, 0xbd, 0xff, 0x34, 0xff, 0x51, 0x65, 0x48]);
/// GUID_CONSOLE_DISPLAY_STATE: 0 off, 1 on, 2 dimmed
pub const SCREEN: Guid = guid(0x6fe69556, 0x704a, 0x47a0, [0x8f, 0x24, 0xc2, 0x8d, 0x93, 0x6f, 0xda, 0x47]);
/// GUID_MONITOR_POWER_ON: 0 off, 1 on
pub const MONITOR: Guid = guid(0x02731015, 0x4510, 0x4526, [0x99, 0xe6, 0xe5, 0xa1, 0x7e, 0xbd, 0x1a, 0xea]);
/// GUID_POWERSCHEME_PERSONALITY: one of the three below
pub const SCHEME: Guid = guid(0x245d8541, 0x3943, 0x4422, [0xb0, 0x25, 0x13, 0xa7, 0x84, 0xf6, 0x79, 0xb7]);
/// GUID_LOCK_CONSOLE_ON_WAKE: 0, nobody has to sign in again after a sleep
pub const LOCK: Guid = guid(0x0e796bdb, 0x100d, 0x47d6, [0xa2, 0xd5, 0xf7, 0xd2, 0xda, 0xa5, 0x1f, 0x51]);
const SAVER: Guid = guid(0xa1841308, 0x3541, 0x4fab, [0xbc, 0x81, 0xf7, 0x15, 0x56, 0xf2, 0x0b, 0x4a]);
const FAST: Guid = guid(0x8c5e7fda, 0xe8bf, 0x4a96, [0x9a, 0x85, 0xa6, 0xe2, 0x3a, 0x8c, 0x63, 0x5c]);
const BALANCED: Guid = guid(0x381b4222, 0xf694, 0x41f0, [0x96, 0x85, 0xff, 0x5b, 0xb2, 0x60, 0xdf, 0x2e]);

#[derive(Clone, Copy)]
pub struct State {
    pub battery: bool,
    /// 0 saves power, 1 is balanced, 2 is fast, as the user has chosen
    pub profile: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Number(u32),
    Name(Guid),
}
impl Value {
    /// The bytes, and how many of them count
    pub fn data(self) -> (Guid, usize) {
        match self {
            Self::Name(name) => (name, 16),
            Self::Number(n) => {
                let mut all = [0; 16];
                all[..4].copy_from_slice(&n.to_le_bytes());
                (all, 4)
            }
        }
    }
}
/// None for a setting that anyOS does not have
pub fn value(setting: &Guid, now: State) -> Option<Value> {
    Some(match *setting {
        SOURCE => Value::Number(u32::from(now.battery)),
        // A driver only runs while the computer is awake, and anyOS tells it about its
        // monitors in another way.
        SCREEN | MONITOR => Value::Number(1),
        LOCK => Value::Number(0),
        SCHEME => Value::Name(match now.profile {
            0 => SAVER,
            2 => FAST,
            _ => BALANCED,
        }),
        _ => return None,
    })
}

/// SYSTEM_BATTERY_STATE. `supply` is what the kernel measures: the second number is how many
/// batteries there are, the fourth their state (1 discharges, 2 charges), the fifth percent.
/// A computer of which nobody knows that it runs from its battery has mains power.
pub fn battery(on_battery: bool, supply: Option<[u32; 5]>) -> [u8; 32] {
    let mut all = [0; 32];
    let known = |n: u32| (n != u32::MAX).then_some(n);
    let [_, count, _, state, percent] = supply.unwrap_or([0, 0, 0, 0, u32::MAX]);
    let (present, state) = (known(count).unwrap_or(0) != 0, known(state).unwrap_or(0));
    all[0] = u8::from(!on_battery);
    if present || on_battery {
        all[1] = 1;
        all[2] = u8::from(!on_battery && state & 2 != 0);
        all[3] = u8::from(on_battery);
        // Only how full it is, not how large
        let full = known(percent).map_or(0, |p| p.min(100));
        all[8..12].copy_from_slice(&100u32.to_le_bytes());
        all[12..16].copy_from_slice(&full.to_le_bytes());
    }
    // Nobody knows how long it lasts.
    all[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    all
}

#[derive(Clone, Copy)]
pub struct Wish {
    pub handle: u64,
    /// Address of the domain of the driver, which lives for ever
    pub owner: usize,
    pub setting: Guid,
    pub run: u64,
    pub context: u64,
    /// What it has heard last
    pub told: Option<Value>,
}
/// What drivers want to hear about, and which threads are telling them something. Each card
/// has a control thread of its own, so this can be several at once.
pub struct Wishes {
    all: Vec<Wish>,
    telling: Vec<(u64, u32)>,
}
impl Wishes {
    pub const fn new() -> Self {
        Self { all: Vec::new(), telling: Vec::new() }
    }
    /// False if there are too many, which would be a driver that never takes one back.
    pub fn add(&mut self, wish: Wish) -> bool {
        let room = self.all.len() < 256;
        if room {
            self.all.push(wish);
        }
        room
    }
    /// What this thread has to tell a driver now, until `told`. One that another thread is
    /// telling something is left to that one, which asks again: so the newest value is last.
    pub fn next(&mut self, owner: usize, thread: u32, now: State) -> Option<(Wish, Value)> {
        let telling = &self.telling;
        let found = self.all.iter_mut().filter(|w| w.owner == owner && telling.iter().all(|t| t.0 != w.handle));
        let (wish, new) = found.into_iter().find_map(|w| {
            let new = value(&w.setting, now).filter(|v| w.told != Some(*v))?;
            w.told = Some(new);
            Some((*w, new))
        })?;
        self.telling.push((wish.handle, thread));
        Some((wish, new))
    }
    pub fn told(&mut self, handle: u64, thread: u32) {
        self.telling.retain(|t| *t != (handle, thread));
    }
    pub fn remove(&mut self, handle: u64, owner: usize) -> bool {
        let before = self.all.len();
        self.all.retain(|w| w.handle != handle || w.owner != owner);
        self.all.len() != before
    }
    /// Another thread is in the routine, so its memory must stay.
    pub fn busy(&self, handle: u64, thread: u32) -> bool {
        self.telling.iter().any(|t| t.0 == handle && t.1 != thread)
    }
    pub fn end(&mut self, owner: usize) {
        self.all.retain(|w| w.owner != owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(handle: u64, owner: usize) -> Wish {
        Wish { handle, owner, setting: SOURCE, run: 1, context: 0, told: None }
    }
    #[test]
    fn two_cards_tell_their_drivers_at_the_same_time() {
        let (mains, battery) = (State { battery: false, profile: 1 }, State { battery: true, profile: 1 });
        let mut all = Wishes::new();
        assert!(all.add(wish(1, 10)) && all.add(wish(2, 20)));
        assert_eq!(all.next(10, 100, mains).map(|n| n.0.handle), Some(1));
        assert_eq!(all.next(20, 200, mains).map(|n| n.0.handle), Some(2));
        // The end of one says nothing about the other.
        all.told(2, 200);
        assert!(all.remove(1, 10));
        assert!(all.busy(1, 300) && !all.busy(1, 100) && !all.busy(2, 300));
        all.told(1, 100);
        assert!(!all.busy(1, 300));
        assert!(!all.remove(2, 10), "it belongs to the other driver");
        // A change during a call is told by the same thread afterwards, and by no other.
        assert_eq!(all.next(20, 200, battery).map(|n| n.1), Some(Value::Number(1)));
        assert!(all.next(20, 201, mains).is_none());
        all.told(2, 200);
        assert_eq!(all.next(20, 200, mains).map(|n| n.1), Some(Value::Number(0)));
        all.told(2, 200);
        assert!(all.next(20, 200, mains).is_none());
        all.end(20);
        assert!(all.next(20, 200, battery).is_none());
    }
    #[test]
    fn a_driver_cannot_make_endless_wishes() {
        let mut all = Wishes::new();
        assert!((0..256).all(|n| all.add(wish(n, 1))));
        assert!(!all.add(wish(256, 1)));
    }

    #[test]
    fn a_driver_hears_the_present_state() {
        let now = State { battery: false, profile: 1 };
        assert_eq!(value(&SOURCE, now), Some(Value::Number(0)));
        assert_eq!(value(&SOURCE, State { battery: true, ..now }), Some(Value::Number(1)));
        assert_eq!(value(&SCREEN, now), Some(Value::Number(1)));
        assert_eq!(value(&MONITOR, now), Some(Value::Number(1)));
        let names = [0, 1, 2].map(|profile| value(&SCHEME, State { profile, ..now }));
        assert_eq!(names, [SAVER, BALANCED, FAST].map(|n| Some(Value::Name(n))));
        assert_eq!(value(&[7; 16], now), None);
        // {5d3e9a59-e9d5-4b00-a6bd-ff34ff516548} as it lies in memory
        assert_eq!(SOURCE[..8], [0x59, 0x9a, 0x3e, 0x5d, 0xd5, 0xe9, 0x00, 0x4b]);
    }
    #[test]
    fn a_computer_without_battery_has_mains_power() {
        for supply in [None, Some([0, 0, u32::MAX, u32::MAX, u32::MAX]), Some([u32::MAX; 5])] {
            let all = battery(false, supply);
            assert_eq!(all[..20], [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        let charges = battery(false, Some([0, 1, 1, 2, 80]));
        assert_eq!(charges[..16], [1, 1, 1, 0, 0, 0, 0, 0, 100, 0, 0, 0, 80, 0, 0, 0]);
        let runs = battery(true, Some([0, 1, 0, 1, 30]));
        assert_eq!(runs[..16], [0, 1, 0, 1, 0, 0, 0, 0, 100, 0, 0, 0, 30, 0, 0, 0]);
    }
    #[test]
    fn numbers_have_four_bytes_and_names_sixteen() {
        assert_eq!(Value::Number(0x0102).data().1, 4);
        assert_eq!(Value::Number(0x0102).data().0[..4], [2, 1, 0, 0]);
        assert_eq!(Value::Name(FAST).data(), (FAST, 16));
    }
}
