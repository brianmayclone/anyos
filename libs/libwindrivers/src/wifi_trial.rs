//! Whether a new Wi-Fi driver is as good as the one before it. A driver that
//! runs and finds networks may still be unable to join one. So it stays on
//! trial until it has a connection with an address, and the former package
//! stays on the disk until then.
//!
//! One line per kind of card: `VVVV:DDDD trial|good version network`.
//! `network` stands for the one that the former driver was connected to.
#[cfg(test)]
extern crate alloc;
use alloc::{format, string::String};

/// Time for a connection, counted from the first attempt
const LIMIT: u32 = 60_000;
/// Time for an address, once there is a connection
const ADDRESS: u32 = 30_000;
/// A connection with an address has to last this long.
const STEADY: u32 = 2_000;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Mark {
    pub id: [u16; 2],
    pub good: bool,
    pub version: String,
    /// Start of the SHA-256 of its name, which nobody else needs to know
    pub network: Option<u64>,
}
fn mark(line: &str) -> Option<Mark> {
    let mut words = line.split(' ');
    let (v, d) = words.next()?.split_once(':')?;
    let hex = |s| u16::from_str_radix(s, 16).ok();
    let id = [hex(v)?, hex(d)?];
    let good = match words.next()? {
        "trial" => false,
        "good" => true,
        _ => return None,
    };
    let version = words.next()?.into();
    let network = u64::from_str_radix(words.next()?, 16).ok();
    Some(Mark { id, good, version, network })
}
pub fn all(text: &str) -> impl Iterator<Item = Mark> + '_ {
    text.lines().filter_map(mark)
}
/// The file without this kind of card, or with another mark for it
pub fn changed(text: &str, id: [u16; 2], new: Option<&Mark>) -> String {
    let mut out = String::new();
    for m in all(text).filter(|m| m.id != id).chain(new.cloned()) {
        let version = if m.version.is_empty() { "-".into() } else { m.version.replace(char::is_whitespace, "_") };
        let network = m.network.map_or("-".into(), |n| format!("{n:016x}"));
        let state = if m.good { "good" } else { "trial" };
        out.push_str(&format!("{:04X}:{:04X} {state} {version} {network}\n", m.id[0], m.id[1]));
    }
    out
}

/// What the card does at the moment
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sight {
    /// The driver offers no radio.
    Absent,
    Idle,
    Scanning,
    /// It joins a network. True if the former driver was connected to that one.
    Joining(bool),
    /// Connected, with an address or still without
    Linked(bool),
}
/// Why the last attempt ended
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// The password, or something the network demands. Not the fault of the
    /// driver, unless the former one could join this network.
    Network,
    /// It broke off, or nobody answered.
    Driver,
    /// Somebody stopped it, or the network has changed, or there was none.
    Other,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Wait,
    Good,
    Bad,
}
pub struct Watch {
    start: u32,
    /// The driver took over just now from one that was connected.
    followed: bool,
    last: Sight,
    /// Since when the last sight holds
    since: u32,
    /// The first attempt of this round
    first: Option<u32>,
    fault: bool,
    /// The attempt before this was for the network of the former driver.
    same: bool,
    scans: u32,
    found: bool,
}
impl Watch {
    pub fn new(now: u32, followed: bool) -> Self {
        Self { start: now, followed, last: Sight::Idle, since: now, first: None, fault: false, same: false, scans: 0, found: false }
    }
    /// `end` is asked for while no attempt runs, `found` says whether the card
    /// knows any network.
    pub fn step(&mut self, now: u32, sight: Sight, found: bool, end: impl FnOnce() -> End) -> Verdict {
        self.found |= found;
        if sight != self.last {
            self.same = matches!(self.last, Sight::Joining(true));
            self.scans += (sight == Sight::Scanning) as u32;
            self.last = sight;
            self.since = now;
        }
        let held = now.wrapping_sub(self.since);
        match sight {
            Sight::Linked(true) => return if held >= STEADY { Verdict::Good } else { Verdict::Wait },
            Sight::Linked(false) | Sight::Joining(_) => {
                self.first.get_or_insert(now);
            }
            // Also an attempt that was over too soon to be seen leaves its reason.
            Sight::Idle | Sight::Scanning | Sight::Absent => {
                let fault = match end() {
                    End::Driver => true,
                    End::Network => self.same,
                    End::Other => false,
                };
                if fault {
                    self.fault = true;
                    self.first.get_or_insert(now);
                }
            }
        }
        if let Some(first) = self.first {
            let over = now.wrapping_sub(first) >= LIMIT;
            return match sight {
                _ if !over => Verdict::Wait,
                Sight::Linked(_) if held < ADDRESS => Verdict::Wait,
                Sight::Linked(_) => Verdict::Bad,
                _ if self.fault => Verdict::Bad,
                // The first attempt may take longer than that.
                Sight::Joining(_) => Verdict::Wait,
                _ => {
                    self.first = None;
                    Verdict::Wait
                }
            };
        }
        // There was a network a moment ago, and now there is none at all.
        let blind = sight == Sight::Absent || self.scans >= 2 && !self.found;
        if self.followed && blind && now.wrapping_sub(self.start) >= LIMIT { Verdict::Bad } else { Verdict::Wait }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs through sights that each hold for some seconds.
    fn run(followed: bool, end: End, sights: &[(u32, Sight)]) -> (u32, Verdict) {
        trial(followed, end, sights, false)
    }
    /// `quick`: attempts end before anybody sees them.
    fn trial(followed: bool, end: End, sights: &[(u32, Sight)], quick: bool) -> (u32, Verdict) {
        let mut tried = false;
        let mut watch = Watch::new(0, followed);
        let mut now = 0;
        for (seconds, sight) in sights {
            for _ in 0..seconds * 10 {
                let found = !matches!(sight, Sight::Absent) && end != End::Other;
                tried |= matches!(sight, Sight::Joining(_)) || quick;
                match watch.step(now, *sight, found, || if tried { end } else { End::Other }) {
                    Verdict::Wait => now += 100,
                    done => return (now / 1000, done),
                }
            }
        }
        (now / 1000, Verdict::Wait)
    }
    const TRY: [(u32, Sight); 6] = [
        (5, Sight::Scanning), (10, Sight::Joining(true)), (15, Sight::Idle),
        (5, Sight::Scanning), (10, Sight::Joining(true)), (60, Sight::Idle),
    ];
    #[test]
    fn a_driver_that_finds_networks_but_cannot_join_goes_after_a_minute() {
        assert_eq!(run(false, End::Driver, &TRY), (65, Verdict::Bad));
    }
    #[test]
    fn an_attempt_that_fails_at_once_counts_too() {
        assert_eq!(trial(false, End::Driver, &[(99, Sight::Idle)], true), (60, Verdict::Bad));
        assert_eq!(trial(false, End::Network, &[(99, Sight::Idle)], true).1, Verdict::Wait);
    }
    #[test]
    fn a_wrong_password_is_no_fault_unless_the_former_driver_was_connected_there() {
        let strange = TRY.map(|(t, s)| (t, if s == Sight::Joining(true) { Sight::Joining(false) } else { s }));
        assert_eq!(run(true, End::Network, &strange).1, Verdict::Wait);
        assert_eq!(run(false, End::Network, &TRY), (65, Verdict::Bad));
    }
    #[test]
    fn an_address_makes_it_good_and_a_link_without_one_does_not() {
        let link = [(5, Sight::Joining(false)), (4, Sight::Linked(false)), (9, Sight::Linked(true))];
        assert_eq!(run(false, End::Driver, &link), (11, Verdict::Good));
        assert_eq!(run(false, End::Driver, &[(5, Sight::Joining(false)), (99, Sight::Linked(false))]), (60, Verdict::Bad));
        // A late connection still gets its time.
        let late = [(30, Sight::Joining(false)), (25, Sight::Idle), (3, Sight::Joining(false)), (10, Sight::Linked(false)), (5, Sight::Linked(true))];
        assert_eq!(run(false, End::Driver, &late).1, Verdict::Good);
    }
    #[test]
    fn nothing_is_decided_where_no_known_network_is() {
        let quiet = [(5, Sight::Scanning), (30, Sight::Idle), (5, Sight::Scanning), (600, Sight::Idle)];
        assert_eq!(run(true, End::Driver, &quiet).1, Verdict::Wait);
        // With nothing in sight it counts only right after the change.
        assert_eq!(run(true, End::Other, &quiet), (60, Verdict::Bad));
        assert_eq!(run(false, End::Other, &quiet).1, Verdict::Wait);
        assert_eq!(run(true, End::Other, &[(99, Sight::Absent)]), (60, Verdict::Bad));
        // Somebody switched the radio off.
        assert_eq!(run(true, End::Other, &[(99, Sight::Idle)]).1, Verdict::Wait);
    }
    #[test]
    fn marks_survive_the_file() {
        let one = Mark { id: [0x8086, 0x02f0], good: false, version: "23.1 b".into(), network: Some(7) };
        let two = Mark { id: [0x14c3, 0x7961], good: true, version: String::new(), network: None };
        let text = changed(&changed("rubbish\n", one.id, Some(&one)), two.id, Some(&two));
        assert_eq!(text, "8086:02F0 trial 23.1_b 0000000000000007\n14C3:7961 good - -\n");
        assert_eq!(all(&text).count(), 2);
        assert_eq!(changed(&text, one.id, None), "14C3:7961 good - -\n");
    }
}
