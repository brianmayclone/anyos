//! What can be found out in the lab, in which order and for what price.

use super::goods::Good::{self, *};
use super::time::Event;
use super::world::World;
use super::{Kind, Refused};

pub const COUNT: usize = 51;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Topic {
    Belts, Workshops, Mechanics, Lift, BigCarts, ThirdCart, Turbines, Wind, Tubes, Solar, Shield, LongShift, Cores, Rails, LargeEngine,
    Storage, Water, Farming, Paving, Airships, Signals, Drones, Lotse, Healing, Rockets, Orbitals, Synths, Fusion,
    Cards, SmallCards,
    LowVoltage, MediumVoltage, HighVoltage,
    DroneLift, DroneRotor, DroneNav,
    Earth, Mining, Hydraulics, Lifts, Bridges, Rack, SteamRoad, Reclaim, Bucket, Wheel, Walking,
    Dowsing, Wells, Cleaning, WastePower,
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
    entry("Speicher", "Druckkessel und Batterien", 600, &[(Brass, 16), (Gear, 8)], 120, Some(Topic::Turbines)),
    entry("Wasserkraft", "Wasserräder und Pumpwerke am Bach", 600, &[(Gear, 12)], 120, Some(Topic::Mechanics)),
    entry("Landwirtschaft", "Schlepper, Äcker und Brot", 500, &[(Gear, 10), (Tool, 6)], 120, Some(Topic::Mechanics)),
    entry("Straßenbau", "Die Dampfwalze befestigt Straßen", 300, &[(Steel, 20), (Gear, 2)], 90, Some(Topic::Belts)),
    entry("Luftschiffe", "Werft, Linien und neue Inseln", 1200, &[(Cloth, 20), (Gear, 16)], 180, Some(Topic::Mechanics)),
    entry("Signaltechniker", "Dritte Stufe und Radios", 2000, &[(Tube, 8), (Glass, 8)], 240, Some(Topic::Tubes)),
    entry("Drohnen", "Lieferung ohne Straßen", 1800, &[(Tube, 12), (Gear, 12)], 180, Some(Topic::Signals)),
    entry("LOTSE", "Rechenwerke. Weckt die KI", 7000, &[(Core, 4)], 300, Some(Topic::Cores)),
    entry("Heilkunde", "Gewächshaus und Apotheke", 4000, &[(Glass, 20), (Radio, 4)], 240, Some(Topic::Signals)),
    entry("Raketen", "Rumpf, Treibstoff, Anzüge, Startturm", 14000, &[(Core, 6), (Tool, 20)], 360, Some(Topic::Signals)),
    entry("Orbitalisten", "Vierte Stufe der Bewohner", 16000, &[(Suit, 6), (Medicine, 6)], 360, Some(Topic::Rockets)),
    entry("Synths", "Arbeiter, die keine Luft brauchen", 20000, &[(Core, 12)], 360, Some(Topic::Lotse)),
    entry("Fusion", "1000 kW aus einer Kammer", 40000, &[(Iridium, 10), (Core, 16)], 600, Some(Topic::Orbitals)),
    entry("Lochkarten", "Regeln, die mit Dampf laufen, ohne LOTSE", 600, &[(Steel, 10), (Gear, 8)], 120, Some(Topic::Mechanics)),
    entry("Kleine Karten", "96 Spalten: zwei Bedingungen je Karte", 1800, &[(Gear, 16), (Tube, 6)], 180, Some(Topic::Signals)),
    entry("Niederspannung", "Masten bis 5 Felder für Mechaniker", 500, &[(Brass, 8), (Gear, 4)], 90, Some(Topic::Mechanics)),
    entry("Mittelspannung", "10 Felder und Umspannwerke für Signaltechniker", 2000, &[(Glass, 10), (Tube, 4)], 180, Some(Topic::LowVoltage)),
    entry("Hochspannung", "15 Felder und Umspannwerke für Orbitalisten", 6000, &[(Core, 6), (Radio, 4)], 300, Some(Topic::MediumVoltage)),
    entry("Drohnen II - Lastgreifer", "Umbau auf 6 Waren, 10 Felder und 100 ms pro Feld", 1200, &[(Gear, 18), (Brass, 24)], 150, Some(Topic::Drones)),
    entry("Drohnen III - Doppelrotor", "Umbau auf 8 Waren, 12 Felder und 85 ms pro Feld", 2400, &[(Tube, 14), (Tool, 12)], 210, Some(Topic::DroneLift)),
    entry("Drohnen IV - Fluglotse", "Umbau auf 10 Waren, 14 Felder und 70 ms pro Feld", 4200, &[(Radio, 8), (Alloy, 18)], 300, Some(Topic::DroneRotor)),
    entry("Erdbau", "Der Dampfbagger ebnet Hänge und schüttet Rampen auf", 400, &[(Steel, 20), (Gear, 4)], 90, Some(Topic::Paving)),
    entry("Bergbau", "Die Felsfräse schneidet Wände und bohrt Tunnel", 1600, &[(Tool, 16), (Gear, 16)], 180, Some(Topic::Earth)),
    entry("Wasserbau", "Kanalbagger, Stauwerke und die Wasserschnecke", 1000, &[(Brass, 20), (Gear, 10)], 150, Some(Topic::Water)),
    entry("Schrägaufzüge", "Ein Seil zieht Karren über jede Felswand", 600, &[(Steel, 20), (Gear, 8)], 120, Some(Topic::Earth)),
    entry("Brückenbau", "Viadukte über Täler, Bäche und Straßen", 900, &[(Steel, 40), (Brass, 12)], 150, Some(Topic::Rails)),
    entry("Zahnradbahn", "Züge klettern auch Rampen ohne Absatz hinauf", 1400, &[(Gear, 24), (Tool, 10)], 180, Some(Topic::LargeEngine)),
    entry("Dampfstraße", "Dampfrohre unter neuen und bestehenden Straßen verlegen", 400, &[(Brass, 12), (Gear, 4)], 90, Some(Topic::Paving)),
    entry("Landgewinnung", "Dampflastwagen bringen Stein und Erde für neues Land", 800, &[(Steel, 30), (Tool, 6)], 150, Some(Topic::Earth)),
    entry("Löffelbagger", "Baggerhof II mit zwei Lastwagen, bis 4 Stufen über und unter dem Tal", 1200, &[(Gear, 18), (Steel, 24)], 150, Some(Topic::Reclaim)),
    entry("Schaufelrad", "Baggerhof III mit Förderband, bis 8 Stufen über dem Tal", 2400, &[(Tube, 14), (Tool, 12)], 210, Some(Topic::Bucket)),
    entry("Schreitwerk", "Baggerhof IV mit großen Muldenkippern, bis 16 Stufen über dem Tal", 4200, &[(Core, 2), (Tube, 18)], 300, Some(Topic::Wheel)),
    entry("Wünschelrute", "Ein Rutengänger sucht Wasseradern", 500, &[(Brass, 12), (Gear, 4)], 90, Some(Topic::Hydraulics)),
    entry("Quellbohrung", "Balancierpumpen speisen neue Bäche, Äcker am Bach brauchen keine Karren für Wasser", 1400, &[(Gear, 16), (Tool, 10)], 150, Some(Topic::Dowsing)),
    entry("Stadtreinigung", "Müllhöfe leeren die Tonnen. Aus Bioabfall wird Erde", 500, &[(Gear, 12), (Tool, 6)], 120, Some(Topic::Mechanics)),
    entry("Müllverbrennung", "Ein Kraftwerk macht aus Restmüll Strom", 1200, &[(Brass, 20), (Tool, 10)], 180, Some(Topic::Cleaning)),
];

pub fn topic(n: u8) -> Option<Topic> {
    use Topic::*;
    [Belts, Workshops, Mechanics, Lift, BigCarts, ThirdCart, Turbines, Wind, Tubes, Solar, Shield, LongShift, Cores, Rails, LargeEngine, Storage, Water, Farming, Paving, Airships, Signals, Drones, Lotse, Healing, Rockets, Orbitals, Synths, Fusion, Cards, SmallCards, LowVoltage, MediumVoltage, HighVoltage, DroneLift, DroneRotor, DroneNav, Earth, Mining, Hydraulics, Lifts, Bridges, Rack, SteamRoad, Reclaim, Bucket, Wheel, Walking, Dowsing, Wells, Cleaning, WastePower].get(n as usize).copied()
}

impl World {
    pub fn knows(&self, topic: Topic) -> bool {
        self.known & (1u64 << topic as u32) != 0
    }

    pub(super) fn start_research(&mut self, topic: Topic) -> Result<(), Refused> {
        let e = &TOPICS[topic as usize];
        if self.knows(topic) || self.studying.is_some() {
            return Err(Refused::Busy);
        }
        if e.after.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        let labs = self.everyone().filter(|b| b.kind == Kind::Lab).count() as u32;
        if labs == 0 {
            return Err(Refused::NoLab);
        }
        self.pay(e.crowns, e.goods)?;
        let part = if self.invented(super::ideas::LABS) { 950 } else { 1000 };
        let ready = self.now + u64::from(e.seconds) * part / u64::from(labs.min(4));
        self.studying = Some((topic, self.now, ready));
        self.at(ready, Event::Studied);
        Ok(())
    }

    pub(super) fn studied(&mut self) {
        if let Some((topic, _, _)) = self.studying.take() {
            self.known |= 1u64 << topic as u32;
            self.say(super::world::Note::Studied(topic));
            // A third cart appears at every depot of every isle.
            self.everywhere(World::lay_out);
        }
    }
}
