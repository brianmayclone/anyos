//! What can be found out in the lab, in which order and for what price.

use super::goods::Good::{self, *};
use super::time::Event;
use super::world::World;
use super::{Kind, Refused};

pub const COUNT: usize = 15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Topic {
    Belts, Workshops, Mechanics, Lift, BigCarts, ThirdCart, Turbines, Wind, Tubes, Solar, Shield, LongShift, Cores, Rails, LargeEngine,
}

pub struct Entry {
    pub name: &'static str,
    pub text: &'static str,
    pub crowns: i64,
    pub goods: &'static [(Good, u16)],
    pub seconds: u32,
    pub after: Option<Topic>,
}

const fn entry(name: &'static str, text: &'static str, crowns: i64, goods: &'static [(Good, u16)], seconds: u32, after: Option<Topic>) -> Entry {
    Entry { name, text, crowns, goods, seconds, after }
}

pub static TOPICS: [Entry; COUNT] = [
    entry("Förderbänder", "Bänder und Verteiler", 200, &[(Steel, 10)], 60, None),
    entry("Werkstätten", "Weberei und Schmiede", 400, &[(Gear, 6)], 90, None),
    entry("Mechaniker", "Häuser der zweiten Stufe", 600, &[(Tool, 6), (Cloth, 6)], 120, Some(Topic::Workshops)),
    entry("Auftrieb", "Auftriebskessel, +400 t", 500, &[(Brass, 16)], 90, None),
    entry("Große Karren", "Karren tragen 16 statt 8", 400, &[(Gear, 8)], 90, Some(Topic::Belts)),
    entry("Dritter Karren", "Jedes Lager hat 3 Karren", 800, &[(Gear, 12), (Tool, 6)], 120, Some(Topic::BigCarts)),
    entry("Dampfturbinen", "Strom aus Dampf", 700, &[(Brass, 20), (Gear, 8)], 120, Some(Topic::Mechanics)),
    entry("Windkraft", "Windräder", 800, &[(Gear, 14)], 120, Some(Topic::Mechanics)),
    entry("Röhrentechnik", "Quarz, Glas und Röhren", 1000, &[(Tool, 10), (Brass, 20)], 180, Some(Topic::Mechanics)),
    entry("Solarfelder", "Strom aus der Sonne", 1200, &[(Glass, 12)], 180, Some(Topic::Tubes)),
    entry("Abschirmung", "Strom läuft im starken Sturm halb weiter", 1500, &[(Brass, 40)], 180, Some(Topic::Turbines)),
    entry("Lange Schicht", "Fabrik läuft 24 statt 8 Stunden ohne dich", 1500, &[(Tool, 20)], 240, Some(Topic::Mechanics)),
    entry("Rechenkerne", "Das Kernwerk für LOTSE", 2500, &[(Tube, 16)], 300, Some(Topic::Tubes)),
    entry("Eisenbahn", "Gleise, Bahnhöfe und die kleine Lok", 500, &[(Steel, 20), (Gear, 6)], 120, Some(Topic::Belts)),
    entry("Große Lok", "Schneller, mit 120 statt 40 Waren", 1200, &[(Brass, 30), (Tool, 10)], 180, Some(Topic::Rails)),
];

pub fn topic(n: u8) -> Option<Topic> {
    use Topic::*;
    [Belts, Workshops, Mechanics, Lift, BigCarts, ThirdCart, Turbines, Wind, Tubes, Solar, Shield, LongShift, Cores, Rails, LargeEngine].get(n as usize).copied()
}

impl World {
    pub fn knows(&self, topic: Topic) -> bool {
        self.known & (1 << topic as u32) != 0
    }

    pub(super) fn start_research(&mut self, topic: Topic) -> Result<(), Refused> {
        let e = &TOPICS[topic as usize];
        if self.knows(topic) || self.studying.is_some() {
            return Err(Refused::Busy);
        }
        if e.after.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        let labs = self.count(Kind::Lab) as u32;
        if labs == 0 {
            return Err(Refused::NoLab);
        }
        self.pay(e.crowns, e.goods)?;
        let ready = self.now + u64::from(e.seconds) * 1000 / u64::from(labs.min(4));
        self.studying = Some((topic, self.now, ready));
        self.at(ready, Event::Studied);
        Ok(())
    }

    pub(super) fn studied(&mut self) {
        if let Some((topic, _, _)) = self.studying.take() {
            self.known |= 1 << topic as u32;
            self.say(super::world::Note::Studied(topic));
            // A third cart appears at every depot.
            self.lay_out();
        }
    }
}
