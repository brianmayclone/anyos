//! Every kind of building with its size, price and recipe. New machines are
//! added here, the rest of the rules reads this table.

use super::goods::Good::{self, *};
use super::research::Topic;

pub const COUNT: usize = 25;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Kind {
    Heart, Depot, Dock, House, Condenser, Tank, Kitchen, Press, Catcher, Sorter, Foundry, GearShop, Weaver, Smith,
    Boiler, Turbine, Wind, Solar, DustTrap, GlassWorks, TubeShop, CoreShop, Lifter, Lab, Station,
}

/// What a machine does over and over again.
pub struct Recipe {
    pub ms: u32,
    pub takes: &'static [(Good, u16)],
    pub gives: &'static [(Good, u16)],
}

pub struct Spec {
    pub name: &'static str,
    pub text: &'static str,
    pub size: [i32; 2],
    pub tons: i32,
    pub crowns: i64,
    pub goods: &'static [(Good, u16)],
    pub recipe: Option<Recipe>,
    /// Kilowatts of steam and of current while it is switched on.
    pub steam: i32,
    pub power: i32,
    /// How many people work here and whether they must be mechanics.
    pub workers: u16,
    pub mechanics: bool,
    /// Crowns a minute.
    pub upkeep: i64,
    /// Must touch the open sky.
    pub edge: bool,
    pub needs: Option<Topic>,
}

const fn spec(name: &'static str, text: &'static str, size: [i32; 2], tons: i32, crowns: i64, goods: &'static [(Good, u16)]) -> Spec {
    Spec { name, text, size, tons, crowns, goods, recipe: None, steam: 0, power: 0, workers: 0, mechanics: false, upkeep: 0, edge: false, needs: None }
}
const fn makes(ms: u32, takes: &'static [(Good, u16)], gives: &'static [(Good, u16)]) -> Option<Recipe> {
    Some(Recipe { ms, takes, gives })
}

pub static KINDS: [Spec; COUNT] = [
    spec("Schwebekern", "Hält die Insel in der Luft.", [3, 3], 0, 0, &[]),
    Spec { workers: 4, upkeep: 2, ..spec("Lager", "Dampfkarren holen und bringen Waren über Straßen.", [3, 3], 30, 150, &[(Steel, 8)]) },
    Spec { workers: 4, upkeep: 4, edge: true, ..spec("Lufthafen", "Hier legen Handelsluftschiffe an. Braucht den Inselrand.", [3, 3], 30, 300, &[(Steel, 12)]) },
    spec("Wohnhaus", "Bewohner arbeiten und zahlen. Braucht eine Straße zum Lager.", [2, 2], 12, 40, &[(Steel, 2)]),
    Spec { recipe: makes(3000, &[], &[(Water, 1)]), workers: 2, upkeep: 1, ..spec("Kondensator", "Fängt Wasser aus den Wolken. Läuft ohne Energie.", [2, 2], 10, 0, &[]) },
    Spec { recipe: makes(6000, &[(Water, 1)], &[(Algae, 1)]), workers: 2, upkeep: 1, ..spec("Algentank", "Züchtet Algen in Glasröhren. Läuft ohne Energie.", [2, 2], 14, 0, &[]) },
    Spec { recipe: makes(6000, &[(Algae, 1), (Water, 1)], &[(Food, 1)]), workers: 4, upkeep: 3, ..spec("Garküche", "Kocht Nahrung aus Algen.", [2, 2], 14, 80, &[(Steel, 4)]) },
    Spec { recipe: makes(8000, &[(Algae, 2)], &[(Briquette, 1)]), workers: 2, upkeep: 1, ..spec("Brikettpresse", "Presst Algen zu Brennstoff. Läuft ohne Energie.", [2, 2], 14, 0, &[]) },
    Spec { recipe: makes(4000, &[], &[(Scrap, 1)]), workers: 3, upkeep: 1, edge: true, ..spec("Schrottfänger", "Fischt Trümmer aus dem Himmel. Braucht den Inselrand.", [2, 2], 12, 0, &[]) },
    Spec { recipe: makes(8000, &[(Scrap, 2)], &[(Steel, 1), (Alloy, 1)]), steam: 20, workers: 5, upkeep: 4, ..spec("Sortierwerk", "Trennt Schrott in Stahl und Buntmetall.", [3, 2], 24, 200, &[(Steel, 8)]) },
    Spec { recipe: makes(8000, &[(Alloy, 1)], &[(Brass, 1)]), steam: 20, workers: 5, upkeep: 4, ..spec("Messinghütte", "Schmilzt Buntmetall zu Messing.", [2, 2], 26, 220, &[(Steel, 10)]) },
    Spec { recipe: makes(8000, &[(Steel, 1), (Brass, 1)], &[(Gear, 1)]), steam: 20, workers: 6, upkeep: 5, ..spec("Getriebewerkstatt", "Fräst Zahnräder und baut Getriebe.", [2, 2], 22, 260, &[(Steel, 8), (Brass, 4)]) },
    Spec { recipe: makes(8000, &[(Algae, 2)], &[(Cloth, 1)]), steam: 10, workers: 5, upkeep: 4, needs: Some(Topic::Workshops), ..spec("Weberei", "Webt Kleidung aus Algenfasern.", [2, 2], 18, 260, &[(Steel, 6), (Gear, 2)]) },
    Spec { recipe: makes(12000, &[(Steel, 1), (Briquette, 1)], &[(Tool, 1)]), steam: 10, workers: 5, upkeep: 4, needs: Some(Topic::Workshops), ..spec("Schmiede", "Schmiedet Werkzeug mit dem Dampfhammer.", [2, 2], 22, 260, &[(Steel, 8), (Gear, 2)]) },
    Spec { recipe: makes(8000, &[(Briquette, 1), (Water, 1)], &[]), workers: 3, upkeep: 3, ..spec("Dampfkessel", "Liefert 100 kW Dampf. Kein Sturm hält ihn auf.", [2, 2], 30, 200, &[(Steel, 10)]) },
    Spec { steam: 100, workers: 2, mechanics: true, upkeep: 4, needs: Some(Topic::Turbines), ..spec("Dampfturbine", "Macht aus 100 kW Dampf 60 kW Strom.", [2, 2], 28, 500, &[(Brass, 12), (Gear, 6)]) },
    Spec { workers: 1, mechanics: true, upkeep: 2, needs: Some(Topic::Wind), ..spec("Windrad", "10 bis 60 kW Strom, je nach Wind.", [2, 2], 14, 350, &[(Steel, 10), (Gear, 4)]) },
    Spec { workers: 1, mechanics: true, upkeep: 2, needs: Some(Topic::Solar), ..spec("Solarfeld", "40 kW Strom am Tag, nachts nichts.", [2, 2], 10, 450, &[(Glass, 6), (Brass, 4)]) },
    Spec { recipe: makes(4000, &[], &[(Quartz, 1)]), power: 10, workers: 2, upkeep: 2, needs: Some(Topic::Tubes), ..spec("Staubabscheider", "Zieht mit Hochspannung Quarz aus der Luft.", [2, 2], 14, 300, &[(Steel, 8), (Brass, 4)]) },
    Spec { recipe: makes(8000, &[(Quartz, 2)], &[(Glass, 1)]), steam: 20, workers: 5, upkeep: 4, needs: Some(Topic::Tubes), ..spec("Glashütte", "Bläst Glas aus Quarz.", [2, 2], 24, 350, &[(Steel, 10), (Brass, 4)]) },
    Spec { recipe: makes(8000, &[(Glass, 1), (Brass, 1)], &[(Tube, 1)]), power: 20, workers: 4, mechanics: true, upkeep: 6, needs: Some(Topic::Tubes), ..spec("Röhrenwerk", "Baut Elektronenröhren.", [2, 2], 18, 500, &[(Brass, 10), (Tool, 4)]) },
    Spec { recipe: makes(16000, &[(Tube, 2), (Gear, 1)], &[(Core, 1)]), power: 40, workers: 8, mechanics: true, upkeep: 12, needs: Some(Topic::Cores), ..spec("Kernwerk", "Setzt Rechenkerne für LOTSE zusammen.", [3, 3], 36, 1200, &[(Brass, 20), (Gear, 10), (Tube, 6)]) },
    Spec { steam: 50, workers: 2, upkeep: 4, needs: Some(Topic::Lift), ..spec("Auftriebskessel", "Trägt 400 t, solange er 50 kW Dampf bekommt.", [2, 2], 0, 400, &[(Steel, 12), (Brass, 10)]) },
    Spec { workers: 4, upkeep: 5, ..spec("Labor", "Hier wird geforscht. Mehr Labore forschen schneller.", [3, 2], 20, 250, &[(Steel, 8)]) },
    Spec { workers: 2, upkeep: 2, needs: Some(Topic::Rails), ..spec("Bahnhof", "Sein Kran versorgt alles im Umkreis von 3 Feldern per Zug. Gehört an ein Gleis.", [4, 2], 18, 200, &[(Steel, 10), (Gear, 2)]) },
];

pub const ALL: [Kind; COUNT] = [
    Kind::Heart, Kind::Depot, Kind::Dock, Kind::House, Kind::Condenser, Kind::Tank, Kind::Kitchen, Kind::Press,
    Kind::Catcher, Kind::Sorter, Kind::Foundry, Kind::GearShop, Kind::Weaver, Kind::Smith, Kind::Boiler, Kind::Turbine,
    Kind::Wind, Kind::Solar, Kind::DustTrap, Kind::GlassWorks, Kind::TubeShop, Kind::CoreShop, Kind::Lifter, Kind::Lab,
    Kind::Station,
];

impl Kind {
    pub fn from(n: u8) -> Option<Kind> {
        ALL.get(n as usize).copied()
    }
    pub fn spec(self) -> &'static Spec {
        &KINDS[self as usize]
    }
    /// Width and depth after `turn` quarter turns.
    pub fn size(self, turn: u8) -> [i32; 2] {
        let [w, h] = self.spec().size;
        if turn % 2 == 1 { [h, w] } else { [w, h] }
    }
}

/// Machines keep material for this many rounds and wait when this many are done.
pub const ROUNDS: u16 = 4;

pub fn wants(kind: Kind, good: Good) -> u16 {
    let Some(r) = &kind.spec().recipe else { return 0 };
    r.takes.iter().find(|t| t.0 == good).map_or(0, |t| (t.1 * ROUNDS).max(4))
}
pub fn holds(kind: Kind, good: Good) -> u16 {
    let Some(r) = &kind.spec().recipe else { return 0 };
    r.gives.iter().find(|t| t.0 == good).map_or(0, |t| (t.1 * ROUNDS).max(8))
}
