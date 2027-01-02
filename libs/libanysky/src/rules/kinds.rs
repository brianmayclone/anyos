//! Every kind of building with its size, price and recipe. New machines are
//! added here, the rest of the rules reads this table.

use super::goods::Good::{self, *};
use super::research::Topic;
use super::sites::Site;

pub const COUNT: usize = 87;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u8)]
pub enum Kind {
    Heart, Depot, Dock, House, Condenser, Tank, Kitchen, Press, Catcher, Sorter, Foundry, GearShop, Weaver, Smith,
    Boiler, Turbine, Wind, Solar, DustTrap, GlassWorks, TubeShop, CoreShop, Lifter, Lab, Station,
    SteamTank, Battery, WaterWheel, Pump, Paver, TractorYard, Acre, Bakery, Drones, Yard, Computer, RadioShop, Greenhouse,
    Pharmacy, SuitShop, HullShop, FuelShop, Pad, SynthHall, Radiator, CrystalOven, Salvage, Fusion, BusYard,
    Tavern, Bath, Makerspace, Cinema, Observatory,
    BrassLamp, SteamFountain, ClockColumn,
    AviatorStatue, AutomatonStatue,
    Puncher, Reader, SmallReader,
    ElectricBoiler, RepairShop,
    Digger, Miller, Dredger, Weir, Screw,
    Printworks, ReadingBox,
    Grabber, Crusher, Composter, TipperShed,
    BeamPump,
    WasteYard, WastePlant,
    Council,
    Playground, Kindergarten, School,
    Practice, Ambulance, Hospital,
    GuardPost, Precinct,
}

/// What a machine does over and over again.
#[derive(Clone, Copy)]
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
    /// How many people work here and what they must have learned: 0 anybody,
    /// 1 mechanics, 2 signallers, 3 orbitalists.
    pub workers: u16,
    pub crew: u8,
    /// Crowns a minute.
    pub upkeep: i64,
    /// Must touch the open sky.
    pub edge: bool,
    /// Must touch flowing water.
    pub stream: bool,
    /// The only place where it can stand.
    pub only: Option<Site>,
    pub needs: Option<Topic>,
}

const fn spec(name: &'static str, text: &'static str, size: [i32; 2], tons: i32, crowns: i64, goods: &'static [(Good, u16)]) -> Spec {
    Spec { name, text, size, tons, crowns, goods, recipe: None, steam: 0, power: 0, workers: 0, crew: 0, upkeep: 0, edge: false, stream: false, only: None, needs: None }
}
const fn makes(ms: u32, takes: &'static [(Good, u16)], gives: &'static [(Good, u16)]) -> Option<Recipe> {
    Some(Recipe { ms, takes, gives })
}

const DECORATION: &str = "Deko: +4 Zufriedenheit für Wohnhäuser im Umkreis von 8 Feldern. Jede Art zählt nur einmal.";
const STATUE: &str = "Deko: +4 Zufriedenheit für Wohnhäuser im Umkreis von 12 Feldern. Jede Art zählt nur einmal.";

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
    Spec { steam: 100, workers: 2, crew: 1, upkeep: 4, needs: Some(Topic::Turbines), ..spec("Dampfturbine", "Macht aus 100 kW Dampf 60 kW Strom.", [2, 2], 28, 500, &[(Brass, 12), (Gear, 6)]) },
    Spec { workers: 1, crew: 1, upkeep: 2, needs: Some(Topic::Wind), ..spec("Windrad", "10 bis 60 kW Strom, je nach Wind. Jede Stufe über dem Tal bringt 5 % mehr.", [2, 2], 14, 350, &[(Steel, 10), (Gear, 4)]) },
    Spec { workers: 1, crew: 1, upkeep: 2, needs: Some(Topic::Solar), ..spec("Solarfeld", "40 kW Strom am Tag, nachts nichts.", [2, 2], 10, 450, &[(Glass, 6), (Brass, 4)]) },
    Spec { recipe: makes(4000, &[], &[(Quartz, 1)]), power: 10, workers: 2, upkeep: 2, needs: Some(Topic::Tubes), ..spec("Staubabscheider", "Zieht mit Hochspannung Quarz aus der Luft.", [2, 2], 14, 300, &[(Steel, 8), (Brass, 4)]) },
    Spec { recipe: makes(8000, &[(Quartz, 2)], &[(Glass, 1)]), steam: 20, workers: 5, upkeep: 4, needs: Some(Topic::Tubes), ..spec("Glashütte", "Bläst Glas aus Quarz.", [2, 2], 24, 350, &[(Steel, 10), (Brass, 4)]) },
    Spec { recipe: makes(8000, &[(Glass, 1), (Brass, 1)], &[(Tube, 1)]), power: 20, workers: 4, crew: 1, upkeep: 6, needs: Some(Topic::Tubes), ..spec("Röhrenwerk", "Baut Elektronenröhren.", [2, 2], 18, 500, &[(Brass, 10), (Tool, 4)]) },
    Spec { recipe: makes(16000, &[(Tube, 2), (Gear, 1)], &[(Core, 1)]), power: 40, workers: 8, crew: 1, upkeep: 12, needs: Some(Topic::Cores), ..spec("Kernwerk", "Setzt Rechenkerne für LOTSE zusammen.", [3, 3], 36, 1200, &[(Brass, 20), (Gear, 10), (Tube, 6)]) },
    Spec { steam: 50, workers: 2, upkeep: 4, needs: Some(Topic::Lift), ..spec("Auftriebskessel", "Trägt 400 t, solange er 50 kW Dampf bekommt.", [2, 2], 0, 400, &[(Steel, 12), (Brass, 10)]) },
    Spec { workers: 4, upkeep: 5, ..spec("Labor", "Hier wird geforscht. Mehr Labore forschen schneller.", [3, 2], 20, 250, &[(Steel, 8)]) },
    Spec { workers: 2, upkeep: 2, needs: Some(Topic::Rails), ..spec("Bahnhof", "Sein Kran versorgt alles im Umkreis von 3 Feldern per Zug. Gehört an ein Gleis.", [4, 2], 18, 200, &[(Steel, 10), (Gear, 2)]) },
    Spec { needs: Some(Topic::Storage), upkeep: 1, ..spec("Druckkessel", "Speichert Dampf: 100 kW für 80 Sekunden. An ein Rohr anschließen.", [2, 2], 24, 300, &[(Steel, 12), (Brass, 4)]) },
    Spec { needs: Some(Topic::Storage), upkeep: 1, ..spec("Batterie", "Speichert Strom: 100 kW für eine Minute. Hilft nachts und bei Flaute.", [2, 2], 20, 500, &[(Brass, 12), (Glass, 4)]) },
    Spec { workers: 1, crew: 1, upkeep: 2, stream: true, needs: Some(Topic::Water), ..spec("Wasserrad", "50 kW Strom, Tag und Nacht. Gehört an einen Bach, an Gefälle bringt es bis zu 125 kW.", [2, 2], 14, 400, &[(Steel, 10), (Gear, 6)]) },
    Spec { recipe: makes(2000, &[], &[(Water, 1)]), workers: 2, upkeep: 1, stream: true, needs: Some(Topic::Water), ..spec("Pumpwerk", "Pumpt Wasser aus dem Bach, schneller als jeder Kondensator.", [2, 2], 12, 150, &[(Steel, 6), (Gear, 2)]) },
    Spec { recipe: makes(3000, &[(Scrap, 1)], &[]), workers: 2, upkeep: 2, needs: Some(Topic::Paving), ..spec("Walzenschuppen", "Die Dampfwalze walzt Schrott in alle Straßen. Dort fahren Karren fast doppelt so schnell.", [2, 2], 20, 250, &[(Steel, 12), (Gear, 4)]) },
    Spec { recipe: makes(15000, &[(Briquette, 1)], &[]), workers: 3, upkeep: 2, needs: Some(Topic::Farming), ..spec("Schlepperhof", "Sein Glühkopfschlepper bestellt bis zu 6 Äcker im Umkreis von 10 Feldern.", [3, 2], 22, 300, &[(Steel, 12), (Gear, 6)]) },
    Spec { recipe: makes(12000, &[(Water, 2)], &[(Grain, 3)]), workers: 1, upkeep: 1, needs: Some(Topic::Farming), ..spec("Acker", "Getreide auf festem Boden. Braucht einen Schlepperhof in der Nähe. Für Äcker nebeneinander reicht eine Straße.", [4, 4], 0, 40, &[]) },
    Spec { recipe: makes(8000, &[(Grain, 2), (Water, 1)], &[(Bread, 2)]), steam: 10, workers: 4, upkeep: 3, needs: Some(Topic::Farming), ..spec("Dampfbäckerei", "Backt Brot für Signaltechniker.", [2, 2], 18, 260, &[(Steel, 8), (Brass, 4)]) },
    Spec { power: 30, workers: 2, crew: 1, upkeep: 4, needs: Some(Topic::Drones), ..spec("Drohnenturm", "Vier Drohnen starten mit je 4 Waren und 9 Feldern Reichweite. Nach der Forschung einzeln ausbauen.", [2, 2], 16, 900, &[(Brass, 12), (Tube, 6), (Gear, 6)]) },
    Spec { steam: 30, workers: 8, crew: 1, upkeep: 6, edge: true, needs: Some(Topic::Airships), ..spec("Luftschiffwerft", "Baut Luftschiffe und rüstet Siedler für neue Inseln aus. Braucht den Inselrand.", [4, 3], 50, 1000, &[(Steel, 30), (Gear, 10), (Cloth, 10)]) },
    Spec { power: 40, workers: 2, crew: 2, upkeep: 8, needs: Some(Topic::Lotse), ..spec("Rechenwerk", "10 Einheiten Rechenleistung für alle Inseln. Am Rohr heizt seine Abwärme mit 15 kW.", [3, 2], 26, 1500, &[(Core, 2), (Tube, 8), (Brass, 16)]) },
    Spec { recipe: makes(12000, &[(Tube, 1), (Brass, 1)], &[(Radio, 1)]), power: 10, workers: 4, crew: 1, upkeep: 5, needs: Some(Topic::Signals), ..spec("Radiowerk", "Baut Röhrenradios für Signaltechniker.", [2, 2], 18, 600, &[(Steel, 8), (Tube, 4)]) },
    Spec { recipe: makes(10000, &[(Water, 2)], &[(Herb, 2)]), power: 10, workers: 3, upkeep: 4, only: Some(Site::Growth), needs: Some(Topic::Healing), ..spec("Gewächshaus", "Kräuter aus alter Biotechnik. Wächst nur auf der Gewächsinsel.", [3, 2], 20, 500, &[(Glass, 12), (Brass, 6)]) },
    Spec { recipe: makes(12000, &[(Herb, 2), (Glass, 1)], &[(Medicine, 1)]), steam: 10, workers: 4, crew: 2, upkeep: 6, needs: Some(Topic::Healing), ..spec("Apotheke", "Destilliert Medizin aus Kräutern.", [2, 2], 18, 700, &[(Glass, 8), (Brass, 8)]) },
    Spec { recipe: makes(16000, &[(Cloth, 2), (Tube, 1)], &[(Suit, 1)]), power: 20, workers: 5, crew: 2, upkeep: 7, needs: Some(Topic::Rockets), ..spec("Anzugschneiderei", "Näht Druckanzüge aus Leder, Stoff und Messing.", [2, 2], 18, 800, &[(Brass, 10), (Tool, 6)]) },
    Spec { recipe: makes(12000, &[(Steel, 3), (Brass, 1)], &[(Hull, 1)]), steam: 40, workers: 6, crew: 1, upkeep: 7, needs: Some(Topic::Rockets), ..spec("Rumpfwerk", "Nietet Rumpfteile für Raketen.", [3, 2], 34, 900, &[(Steel, 24), (Gear, 10)]) },
    Spec { recipe: makes(8000, &[(Algae, 2), (Water, 1)], &[(Fuel, 1)]), power: 40, workers: 4, crew: 2, upkeep: 6, needs: Some(Topic::Rockets), ..spec("Treibstoffwerk", "Spaltet Algen und Wasser zu Raketentreibstoff.", [2, 2], 22, 900, &[(Steel, 12), (Glass, 8)]) },
    Spec { power: 30, workers: 10, crew: 2, upkeep: 12, only: Some(Site::Launch), needs: Some(Topic::Rockets), ..spec("Startturm", "Von hier starten Raketen. Steht auf dem Startfeld.", [4, 4], 60, 10000, &[(Steel, 60), (Hull, 10), (Core, 2)]) },
    Spec { power: 40, upkeep: 6, needs: Some(Topic::Synths), ..spec("Synthhalle", "Synths arbeiten in jedem Beruf, 10 Stellen je Stufe. Braucht 5 Einheiten Rechenleistung.", [3, 2], 24, 6000, &[(Core, 4), (Gear, 12), (Brass, 16)]) },
    Spec { only: Some(Site::Orbit), ..spec("Kühlfächer", "Strahlt 150 kW Wärme ins All ab.", [2, 2], 0, 500, &[(Steel, 10), (Brass, 6)]) },
    Spec { recipe: makes(20000, &[(Quartz, 2), (Iridium, 1)], &[(Crystal, 1)]), power: 80, workers: 4, crew: 3, upkeep: 14, only: Some(Site::Orbit), ..spec("Kristallofen", "Züchtet in Schwerelosigkeit Kristalle für das Fernschiff.", [3, 3], 0, 10000, &[(Hull, 8), (Core, 2)]) },
    Spec { recipe: makes(30000, &[(Tool, 1)], &[(Core, 1)]), power: 20, workers: 5, crew: 2, upkeep: 8, only: Some(Site::Archive), needs: Some(Topic::Lotse), ..spec("Bergungsturm", "Birgt Rechenkerne aus dem alten Rechenzentrum.", [3, 3], 30, 1200, &[(Steel, 20), (Gear, 8)]) },
    Spec { recipe: makes(20000, &[(Fuel, 1), (Water, 1)], &[]), workers: 6, crew: 3, upkeep: 20, needs: Some(Topic::Fusion), ..spec("Fusionskammer", "1000 kW Strom. Braucht 10 Einheiten Rechenleistung zur Steuerung.", [5, 5], 80, 30000, &[(Iridium, 20), (Core, 10), (Hull, 20)]) },
    Spec { recipe: makes(20000, &[(Briquette, 1)], &[]), workers: 2, upkeep: 3, needs: Some(Topic::Paving), ..spec("Omnibushof", "Der Dampfomnibus fährt alle zur Arbeit: Auf dieser Insel schafft jeder ein Viertel mehr.", [3, 2], 20, 350, &[(Steel, 14), (Gear, 6)]) },
    Spec { recipe: makes(30000, &[(Food, 1), (Water, 1)], &[]), workers: 2, upkeep: 2, ..spec("Dampfschänke", "Hier trifft man sich nach der Arbeit. Für Häuser im Umkreis von 8 Feldern.", [2, 2], 14, 120, &[(Steel, 6)]) },
    Spec { recipe: makes(15000, &[(Water, 2)], &[]), steam: 20, workers: 3, upkeep: 3, needs: Some(Topic::Mechanics), ..spec("Badehaus", "Heißes Wasser für Häuser im Umkreis von 8 Feldern.", [3, 2], 24, 300, &[(Steel, 10), (Brass, 6)]) },
    Spec { recipe: makes(60000, &[(Steel, 5), (Tool, 1)], &[]), workers: 4, upkeep: 3, needs: Some(Topic::Mechanics), ..spec("Makerspace", "Bewohner basteln, bis eine Erfindung reif ist. Laut, wirkt im Umkreis von 8 Feldern.", [3, 2], 22, 400, &[(Steel, 12), (Gear, 4)]) },
    Spec { power: 20, workers: 3, crew: 1, upkeep: 6, needs: Some(Topic::Signals), ..spec("Lichtspielhaus", "Bewegte Bilder für Häuser im Umkreis von 8 Feldern. Ohne Strom bleibt es dunkel.", [3, 2], 26, 900, &[(Brass, 10), (Tube, 4), (Cloth, 8)]) },
    Spec { recipe: makes(60000, &[(Glass, 1)], &[]), power: 15, workers: 2, crew: 2, upkeep: 8, needs: Some(Topic::Orbitals), ..spec("Sternwarte", "Ein Blick zu den Sternen für Häuser im Umkreis von 8 Feldern.", [2, 2], 22, 1800, &[(Glass, 16), (Brass, 12)]) },
    spec("Messinglaterne", DECORATION, [1, 1], 1, 20, &[(Brass, 1)]),
    spec("Dampfbrunnen", DECORATION, [2, 2], 6, 90, &[(Steel, 4), (Brass, 3)]),
    spec("Uhrensäule", DECORATION, [1, 1], 3, 60, &[(Brass, 2), (Gear, 1)]),
    spec("Luftschifferdenkmal", STATUE, [2, 2], 12, 180, &[(Steel, 8), (Brass, 6)]),
    spec("Messingkoloss", STATUE, [2, 2], 16, 240, &[(Brass, 8), (Gear, 3)]),
    Spec { steam: 5, workers: 2, crew: 1, upkeep: 2, needs: Some(Topic::Cards), ..spec("Kartenlocher", "Hier werden Regeln in Karten gestanzt.", [2, 2], 14, 250, &[(Steel, 6), (Gear, 4)]) },
    Spec { steam: 20, workers: 2, crew: 1, upkeep: 3, needs: Some(Topic::Cards), ..spec("Kartenleser", "Liest Karten mit 80 Spalten, 5 Sekunden je Karte. Kein Sturm hält ihn auf.", [3, 2], 24, 400, &[(Steel, 10), (Brass, 6), (Gear, 8)]) },
    Spec { steam: 15, workers: 1, crew: 2, upkeep: 4, needs: Some(Topic::SmallCards), ..spec("Kompaktleser", "Liest kleine Karten mit 96 Spalten, doppelt so schnell.", [2, 2], 16, 900, &[(Brass, 12), (Gear, 10), (Tube, 4)]) },
    Spec { recipe: makes(8000, &[(Water, 1)], &[]), power: 100, workers: 1, crew: 1, upkeep: 3, needs: Some(Topic::Turbines), ..spec("Elektrokessel", "Macht aus 100 kW Strom 80 kW Dampf, leise und ohne Briketts. Für Turbinen allein bleibt er kalt.", [2, 2], 26, 450, &[(Brass, 12), (Gear, 4)]) },
    Spec { workers: 2, upkeep: 3, needs: Some(Topic::Mechanics), ..spec("Reparaturwerkstatt", "Eine Kolonne wartet Maschinen und Leitungen. Braucht eine Straße zum Lager.", [3, 2], 20, 320, &[(Steel, 10), (Gear, 2)]) },
    Spec { recipe: makes(8000, &[(Briquette, 1)], &[]), workers: 3, upkeep: 3, needs: Some(Topic::Earth), ..spec("Baggerhof", "Der Bagger formt das Gelände. Für neues Land holen Lastwagen Material vom Lager. Jeden Hof kannst du einzeln ausbauen.", [3, 2], 24, 300, &[(Steel, 16), (Gear, 6)]) },
    Spec { recipe: makes(12000, &[(Briquette, 1), (Water, 1)], &[]), steam: 30, workers: 4, crew: 1, upkeep: 6, needs: Some(Topic::Mining), ..spec("Fräsenschuppen", "Die Felsfräse schneidet steile Wände zurück und bohrt Tunnel.", [3, 2], 32, 900, &[(Steel, 24), (Gear, 12), (Tool, 8)]) },
    Spec { recipe: makes(10000, &[(Briquette, 1)], &[]), workers: 3, upkeep: 3, needs: Some(Topic::Hydraulics), ..spec("Kanalbagger", "Seine Eimerkette gräbt neue Bachbetten, immer bergab.", [3, 2], 24, 400, &[(Steel, 16), (Gear, 8)]) },
    Spec { workers: 1, upkeep: 1, stream: true, needs: Some(Topic::Hydraulics), ..spec("Stauwerk", "Staut den Bach auf dem ebenen Boden daneben zu einem See auf.", [2, 1], 12, 350, &[(Steel, 14), (Brass, 6)]) },
    Spec { stream: true, upkeep: 2, needs: Some(Topic::Hydraulics), ..spec("Wasserschnecke", "Speichert Strom als Wasser: Steht sie neben einer Stufe im Bach, füllt sie den See darüber.", [2, 2], 18, 600, &[(Steel, 12), (Brass, 10), (Gear, 6)]) },
    Spec { steam: 10, workers: 2, upkeep: 2, needs: Some(Topic::Mechanics), ..spec("Druckerei", "Druckt morgens die Zeitung. Schalte die Presse im Lesegerät (N) ein. Verbinde die Lesekästen über Straßen.", [3, 2], 20, 300, &[(Steel, 10), (Gear, 4), (Brass, 2)]) },
    Spec { needs: Some(Topic::Mechanics), ..spec("Lesekasten", "Hier hält der Zeitungsbote. Im Wohnviertel zeigt der Kasten ein offenes Gesuch an.", [1, 1], 2, 40, &[(Steel, 2), (Brass, 1)]) },
    Spec { recipe: makes(4000, &[], &[(Spoil, 1)]), workers: 3, upkeep: 2, edge: true, needs: Some(Topic::Reclaim), ..spec("Brockenfänger", "Sein Greifer angelt treibende Felsbrocken und macht Abraum daraus. Braucht den Inselrand, aber keine Energie.", [2, 2], 14, 120, &[(Steel, 8), (Gear, 2)]) },
    Spec { recipe: makes(8000, &[(Spoil, 2)], &[(Stone, 1)]), steam: 20, workers: 4, upkeep: 4, needs: Some(Topic::Reclaim), ..spec("Steinbrecher", "Bricht Abraum zu Steinen für neues Land.", [3, 2], 26, 260, &[(Steel, 14), (Gear, 4)]) },
    Spec { recipe: makes(16000, &[(Algae, 2), (Water, 1)], &[(Soil, 1)]), workers: 3, upkeep: 2, needs: Some(Topic::Reclaim), ..spec("Kompostwerk", "Lässt Algen zu Erde reifen, ab 8 Bioabfall im Lager diesen. Läuft ohne Energie.", [3, 2], 18, 160, &[(Steel, 8), (Gear, 2)]) },
    Spec { recipe: makes(8000, &[(Stone, 20), (Spoil, 15), (Soil, 10)], &[]), workers: 2, upkeep: 3, needs: Some(Topic::Walking), ..spec("Kipperschuppen", "Umschlagplatz nahe der Baustelle: Karren bringen Stein, Abraum und Erde, der große Muldenkipper lädt sie hier.", [3, 2], 24, 400, &[(Steel, 18), (Gear, 6)]) },
    Spec { steam: 30, workers: 2, upkeep: 3, needs: Some(Topic::Wells), ..spec("Balancierpumpe", "Hebt Wasser aus einer Ader in ein neues Bachbett. Braucht 30 kW Dampf, sonst versiegt der Bach.", [3, 3], 40, 900, &[(Steel, 20), (Brass, 10), (Gear, 8)]) },
    Spec { recipe: makes(4000, &[], &[(Organic, 1), (Residue, 1)]), workers: 4, upkeep: 3, needs: Some(Topic::Cleaning), ..spec("Müllhof", "Ein Dampfwagen leert die Tonnen der Häuser bis 40 Straßenfelder weit. Der Hof trennt Bioabfall und Restmüll.", [3, 2], 24, 350, &[(Steel, 12), (Gear, 4)]) },
    Spec { recipe: makes(8000, &[(Residue, 1)], &[]), workers: 4, crew: 1, upkeep: 4, needs: Some(Topic::WastePower), ..spec("Müllkraftwerk", "Verbrennt Restmüll zu 60 kW Strom. Es läuft auch, wenn niemand den Strom braucht.", [3, 3], 34, 900, &[(Steel, 20), (Brass, 12), (Gear, 6)]) },
    Spec { workers: 3, upkeep: 2, ..spec("Gemeindebüro", "Schickt einen Straßenkehrer zu den Müllhaufen. Ausgebaut zum Rathaus sind es drei. Eines je Insel, ab 30 Einwohnern.", [2, 2], 18, 150, &[(Steel, 6)]) },
    spec("Spielplatz", "Schaukel und Karussell erfüllen Geselligkeit für Familien im Umkreis von 8 Feldern.", [3, 2], 6, 90, &[(Steel, 3), (Brass, 2)]),
    Spec { workers: 1, upkeep: 1, ..spec("Kindergarten", "Bei gleicher Wartezeit haben Kinder im Umkreis von 8 Feldern Vorrang bei der Einschulung.", [3, 2], 12, 160, &[(Steel, 6), (Brass, 3)]) },
    Spec { workers: 2, upkeep: 2, needs: Some(Topic::Mechanics), ..spec("Schule", "12 Schulplätze im Umkreis von 8 Feldern. Nach zwei Saisons können Kinder eine Lehre beginnen.", [3, 3], 22, 350, &[(Steel, 12), (Gear, 4), (Cloth, 4)]) },
    Spec { workers: 2, upkeep: 2, needs: Some(Topic::Mechanics), ..spec("Arztpraxis", "Arzt und Pflegekraft besuchen Kranke im Umkreis von 8 Feldern zu Fuß. 2 Behandlungsplätze.", [2, 2], 16, 280, &[(Steel, 8), (Cloth, 2)]) },
    Spec { workers: 3, crew: 1, upkeep: 3, needs: Some(Topic::Signals), ..spec("Rettungswache", "Ihr Dampfwagen bringt Kranke über Straßen zum nächsten freien Platz in Praxis oder Spital.", [3, 2], 22, 600, &[(Steel, 12), (Gear, 6), (Tube, 2)]) },
    Spec { workers: 6, crew: 1, upkeep: 7, needs: Some(Topic::Healing), ..spec("Inselspital", "6 Behandlungsplätze, auch für den Krankenwagen. Mit Medizin dauert es nur halb so lang.", [4, 3], 46, 1600, &[(Steel, 24), (Glass, 10), (Cloth, 8)]) },
    Spec { workers: 2, upkeep: 2, ..spec("Wachstube", "Nachts geht eine Fußstreife von Lager zu Lager. Bis zu drei Lager bilden ihre Runde.", [2, 2], 14, 260, &[(Steel, 6), (Brass, 4)]) },
    Spec { workers: 4, crew: 1, upkeep: 4, needs: Some(Topic::Signals), ..spec("Polizeirevier", "Ein schneller Dampfwagen fährt Streife, und ein Ermittler sucht Spuren und Beute.", [3, 2], 24, 900, &[(Steel, 16), (Brass, 8), (Tube, 4)]) },
];

pub const ALL: [Kind; COUNT] = [
    Kind::Heart, Kind::Depot, Kind::Dock, Kind::House, Kind::Condenser, Kind::Tank, Kind::Kitchen, Kind::Press,
    Kind::Catcher, Kind::Sorter, Kind::Foundry, Kind::GearShop, Kind::Weaver, Kind::Smith, Kind::Boiler, Kind::Turbine,
    Kind::Wind, Kind::Solar, Kind::DustTrap, Kind::GlassWorks, Kind::TubeShop, Kind::CoreShop, Kind::Lifter, Kind::Lab,
    Kind::Station, Kind::SteamTank, Kind::Battery, Kind::WaterWheel, Kind::Pump, Kind::Paver, Kind::TractorYard, Kind::Acre,
    Kind::Bakery, Kind::Drones, Kind::Yard, Kind::Computer, Kind::RadioShop, Kind::Greenhouse, Kind::Pharmacy, Kind::SuitShop,
    Kind::HullShop, Kind::FuelShop, Kind::Pad, Kind::SynthHall, Kind::Radiator, Kind::CrystalOven, Kind::Salvage, Kind::Fusion,
    Kind::BusYard, Kind::Tavern, Kind::Bath, Kind::Makerspace, Kind::Cinema, Kind::Observatory,
    Kind::BrassLamp, Kind::SteamFountain, Kind::ClockColumn,
    Kind::AviatorStatue, Kind::AutomatonStatue,
    Kind::Puncher, Kind::Reader, Kind::SmallReader,
    Kind::ElectricBoiler, Kind::RepairShop,
    Kind::Digger, Kind::Miller, Kind::Dredger, Kind::Weir, Kind::Screw,
    Kind::Printworks, Kind::ReadingBox,
    Kind::Grabber, Kind::Crusher, Kind::Composter, Kind::TipperShed,
    Kind::BeamPump,
    Kind::WasteYard, Kind::WastePlant,
    Kind::Council,
    Kind::Playground, Kind::Kindergarten, Kind::School,
    Kind::Practice, Kind::Ambulance, Kind::Hospital,
    Kind::GuardPost, Kind::Precinct,
];

impl Kind {
    pub fn from(n: u8) -> Option<Kind> {
        ALL.get(n as usize).copied()
    }
    pub fn spec(self) -> &'static Spec {
        &KINDS[self as usize]
    }
    /// Works only while somebody needs it, and others wait for its fire.
    pub fn fired(self) -> bool {
        matches!(self, Kind::Boiler | Kind::ElectricBoiler | Kind::Fusion | Kind::TractorYard)
    }
    /// Starting or stopping changes what a net gets.
    pub fn feeds(self) -> bool {
        self.fired() || self == Kind::WastePlant
    }
    /// Gives current without a recipe.
    pub fn dynamo(self) -> bool {
        matches!(self, Kind::Turbine | Kind::Wind | Kind::Solar | Kind::WaterWheel)
    }
    /// Whether pipes or cables connect to it.
    pub fn joins(self, power: bool) -> bool {
        let s = self.spec();
        if power { s.power > 0 || self.dynamo() || matches!(self, Kind::Battery | Kind::Fusion | Kind::WastePlant | Kind::Screw) } else { s.steam > 0 || matches!(self, Kind::Boiler | Kind::ElectricBoiler | Kind::SteamTank | Kind::Computer) }
    }
    /// Needs air, wind or ground that there is not in orbit.
    pub fn earthly(self) -> bool {
        matches!(self, Kind::House | Kind::School | Kind::Kindergarten | Kind::Playground | Kind::Practice | Kind::Ambulance | Kind::Hospital | Kind::GuardPost | Kind::Precinct | Kind::Condenser | Kind::Catcher | Kind::Wind | Kind::Acre | Kind::TractorYard | Kind::DustTrap | Kind::Lifter | Kind::Yard | Kind::Dock | Kind::Paver | Kind::Boiler | Kind::BusYard | Kind::Digger | Kind::Miller | Kind::Dredger | Kind::Grabber | Kind::Crusher | Kind::Composter | Kind::TipperShed | Kind::BeamPump | Kind::WasteYard | Kind::WastePlant | Kind::Council) || self.leisure() || self.decoration()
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
    if matches!((kind, good), (Kind::Kitchen, Potato | Bean) | (Kind::Weaver, Flax)) {
        return 2 * ROUNDS;
    }
    if (kind, good) == (Kind::Composter, Organic) { return 2 * ROUNDS; }

    let Some(r) = &kind.spec().recipe else { return 0 };
    r.takes.iter().find(|t| t.0 == good).map_or(0, |t| (t.1 * ROUNDS).max(4))
}
pub fn holds(kind: Kind, good: Good) -> u16 {
    match (kind, good) {
        (Kind::Acre, Potato) => return 3 * ROUNDS,
        (Kind::Acre, Bean | Flax) | (Kind::Pharmacy, Spray) => return 2 * ROUNDS,
        _ => {}
    }

    let Some(r) = &kind.spec().recipe else { return 0 };
    r.gives.iter().find(|t| t.0 == good).map_or(0, |t| (t.1 * ROUNDS).max(8))
}
