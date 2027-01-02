//! What to do next. The list leads through the first hours, everything on it
//! is found out from the world itself, so nothing about it is saved.

use super::goods::Good;
use super::kinds::Kind;
use super::research::Topic;
use super::world::World;

pub struct Goal {
    pub title: &'static str,
    pub text: &'static str,
    pub reached: fn(&World) -> bool,
}

pub static GOALS: [Goal; 34] = [
    Goal { title: "Wasser fangen", text: "Baue einen Kondensator an die Straße. Karren holen das Wasser ins Lager.", reached: |w| w.made[Good::Water as usize] >= 1 },
    Goal { title: "Algen züchten", text: "Baue einen Algentank an die Straße. Er bekommt Wasser aus dem Lager.", reached: |w| w.made[Good::Algae as usize] >= 1 },
    Goal { title: "Nahrung kochen", text: "Eine Garküche macht aus Algen und Wasser Nahrung.", reached: |w| w.made[Good::Food as usize] >= 1 },
    Goal { title: "Schrauber anwerben", text: "Baue drei Wohnhäuser an die Straße. Ohne Hände laufen Maschinen langsam.", reached: |w| w.settlers(1) >= 20 },
    Goal { title: "Schrott fischen", text: "Schrottfänger brauchen den Inselrand. Verlängere die Straße dorthin.", reached: |w| w.made[Good::Scrap as usize] >= 5 },
    Goal { title: "Feuer machen", text: "Brikettpresse und Dampfkessel bauen, dann ein Rohr zu einem Sortierwerk legen.", reached: |w| w.made[Good::Steel as usize] >= 1 },
    Goal { title: "Messing schmelzen", text: "Die Messinghütte braucht Buntmetall und Dampf.", reached: |w| w.made[Good::Brass as usize] >= 5 },
    Goal { title: "Das erste Getriebe", text: "Stahl und Messing werden in der Getriebewerkstatt zu Getrieben.", reached: |w| w.made[Good::Gear as usize] >= 1 },
    Goal { title: "Handel treiben", text: "Baue einen Lufthafen an den Rand und lege im Handel fest, was verkauft wird.", reached: |w| w.everyone().any(|b| b.visit.is_some()) },
    Goal { title: "Feierabend", text: "Baue eine Dampfschänke zwischen die Häuser. Laute Maschinen gehören vier Felder weit weg.", reached: |w| w.everyone().any(|b| b.kind == Kind::House && b.quarter & 2 != 0) },
    Goal { title: "Forschen", text: "Baue ein Labor und erforsche die Werkstätten.", reached: |w| w.knows(Topic::Workshops) },
    Goal { title: "Mechaniker ausbilden", text: "Stelle Kleidung und Werkzeug her und erforsche die Mechaniker.", reached: |w| w.knows(Topic::Mechanics) },
    Goal { title: "Ein besseres Haus", text: "Wähle ein volles, zufriedenes Haus und werte es auf.", reached: |w| w.settlers(2) > 0 },
    Goal { title: "Tüfteln", text: "Baue einen Makerspace in die Nähe der Mechaniker. Zufriedene Bastler erfinden schneller.", reached: |w| w.ideas > 0 },
    Goal { title: "Auf Schienen", text: "Erforsche die Eisenbahn. Ein Bahnhof beim Lager, einer bei fernen Maschinen, dazwischen Gleise und ein Zug.", reached: |w| w.trains.iter().flatten().any(|t| t.trips > 1) },
    Goal { title: "Regeln aus Pappe", text: "Erforsche die Lochkarten. Ein Kartenlocher stanzt eine Regel, ein Kartenleser führt sie mit Dampf aus.", reached: |w| w.punched() },
    Goal { title: "Unter Strom", text: "Erforsche Windkraft oder Turbinen und baue ein Röhrenwerk. Halte Dampf für Stürme bereit.", reached: |w| w.made[Good::Tube as usize] >= 1 },
    Goal { title: "Feste Straßen", text: "Erforsche den Straßenbau. Ein Walzenschuppen mit Schrott macht alle Wege schneller.", reached: |w| w.fields.iter().filter(|f| f.paved).count() >= 10 },
    Goal { title: "Das Feld bestellen", text: "Lege Äcker auf festen Boden und stelle einen Schlepperhof daneben.", reached: |w| w.made[Good::Grain as usize] >= 10 },
    Goal { title: "Vorrat an Kraft", text: "Ein Druckkessel oder eine Batterie überbrückt Lücken. Fülle einen davon.", reached: |w| w.everyone().any(|b| b.charge >= 3000) },
    Goal { title: "Zu neuen Inseln", text: "Baue eine Werft an den Rand und schicke über die Karte Siedler los.", reached: |w| w.isles.len() > 1 },
    Goal { title: "Erinnerungen", text: "Auf fernen Inseln liegen alte Lochkarten von LOTSE. Ordne einen Stapel und gib ihn einem Kartenleser.", reached: |w| w.memories > 0 },
    Goal { title: "Die erste Linie", text: "Baue auf der Karte ein Luftschiff und sage ihm, was es laden soll.", reached: |w| w.ships.iter().flatten().any(|s| s.trips >= 2) },
    Goal { title: "Der Bach", text: "Baue auf der Quellinsel ein Wasserrad. Es läuft Tag und Nacht.", reached: |w| w.everyone().any(|b| b.kind == Kind::WaterWheel) },
    Goal { title: "Ins Ungewisse", text: "Schicke ein Forschungsschiff los. Es misst Stürme, findet Wracks und vielleicht eine Insel.", reached: |w| w.soundings > 0 },
    Goal { title: "Ein Kern für LOTSE", text: "Baue im Kernwerk den ersten Rechenkern.", reached: |w| w.made[Good::Core as usize] >= 1 },
    Goal { title: "Signaltechniker", text: "Radios und Brot bringen Mechaniker auf die dritte Stufe.", reached: |w| w.settlers(3) > 0 },
    Goal { title: "Ohne Straßen", text: "Ein Drohnenturm versorgt alles im Umkreis durch die Luft.", reached: |w| w.everyone().any(|b| b.kind == Kind::Drones) },
    Goal { title: "LOTSE wecken", text: "Baue ein Rechenwerk und gib LOTSE eine Aufgabe.", reached: |w| w.lotse.deeds > 0 },
    Goal { title: "Alte Heilkunst", text: "Auf der Gewächsinsel wachsen Kräuter. Die Apotheke macht daraus Medizin.", reached: |w| w.made[Good::Medicine as usize] >= 1 },
    Goal { title: "Der erste Start", text: "Besiedle das Startfeld, baue den Startturm und starte den Satelliten.", reached: |w| w.flew(super::space::Mission::Satellite) },
    Goal { title: "Über dem Wetter", text: "20 Orbitalisten bringen die Station in den Orbit.", reached: |w| w.flew(super::space::Mission::Station) },
    Goal { title: "Steine vom Himmel", text: "Hole Iridium von den Asteroiden und bringe es mit der Fähre hoch. Oben brauchst du Solarfelder, Kühlfächer, eine Synthhalle und den Kristallofen.", reached: |w| w.made[Good::Crystal as usize] >= 1 },
    Goal { title: "Das Fernschiff", text: "30 Kristalle und alles, was wir können. Finde heraus, warum LOTSE verstummte.", reached: |w| w.ending > 0 },
];

/// The first goal that is still open, with its number.
pub fn next(world: &World) -> Option<(usize, &'static Goal)> {
    // Goals count as reached once a later one is, so old worlds do not go back.
    let last = GOALS.iter().rposition(|g| (g.reached)(world)).map_or(0, |n| n + 1);
    let first = GOALS.iter().position(|g| !(g.reached)(world))?;
    let n = first.max(last.saturating_sub(3));
    (n..GOALS.len()).find(|&n| !(GOALS[n].reached)(world)).map(|n| (n, &GOALS[n]))
}

/// Why a building does not run at full speed, in words.
pub fn trouble(world: &World, n: u16) -> Option<(&'static str, Option<Good>)> {
    let b = world.building(n)?;
    let s = b.kind.spec();
    if world.fusion_locked(n) {
        return Some(("Zwangsabschaltung", None));
    }
    if !b.on {
        return Some(("Abgeschaltet", None));
    }
    if matches!(b.kind, Kind::Heart | Kind::Depot | Kind::Radiator) {
        return None;
    }
    if matches!(b.kind, Kind::SteamTank | Kind::Battery) {
        return match world.net_of(n, b.kind == Kind::Battery) {
            None if b.kind == Kind::Battery => Some(("Kein Kabel angeschlossen", None)),
            None => Some(("Kein Rohr angeschlossen", None)),
            _ => (b.charge == 0).then_some(("Leer: Es bleibt nichts übrig", None)),
        };
    }
    if b.kind == Kind::Drones && world.storm >= 2 {
        return Some(("Sturm: Die Drohnen sind gelandet", None));
    }
    if b.kind == Kind::Acre && !world.tended(n) {
        return Some((if b.near.is_empty() { "Kein Schlepperhof hat Zeit dafür" } else { "Der Schlepper hat kein Feuer" }, None));
    }
    if matches!(b.kind, Kind::Computer | Kind::SynthHall | Kind::Fusion) {
        let (gives, asks) = world.thinking();
        if b.kind != Kind::Computer && gives < asks {
            return Some(("Zu wenig Rechenleistung", None));
        }
    }
    if b.kind == Kind::TipperShed {
        if !world.all().any(|(_, b)| b.kind == Kind::Digger && b.level >= super::wide::WIDE) {
            return Some(("Braucht einen Baggerhof der Stufe 4", None));
        }
        if world.way_to_depot(n).is_none() {
            return Some(("Keine Straße zum Lager", None));
        }
        return (!world.filling()).then_some(("Kein Auftrag im Gelände", None));
    }
    if b.kind == Kind::Station {
        let Some(line) = world.line_of(n) else { return Some(("Kein Gleis am Bahnhof", None)) };
        let Some(train) = line.train.and_then(|t| world.train(t)) else { return Some(("Kein Zug auf diesem Gleis", None)) };
        if line.stations.len() < 2 {
            return Some(("Das Gleis braucht einen zweiten Bahnhof", None));
        }
        if !line.depot {
            return Some(("Kein Bahnhof steht beim Lager", None));
        }
        return (train.fuel == 0).then_some(("Dem Zug fehlen", Some(Good::Briquette)));
    }
    if b.kind == Kind::House {
        if world.way_to_depot(n).is_none() {
            return Some(("Keine Straße zum Lager", None));
        }
        let list = super::people::needs(b.level);
        return list.iter().enumerate().find(|(i, _)| b.content & (1 << i) == 0).map(|(_, t)| ("Es fehlt", Some(t.0)));
    }
    if b.kind == Kind::ElectricBoiler {
        if world.net_of(n, false).is_none() {
            return Some(("Kein Rohr angeschlossen", None));
        }
        if world.net_of(n, true).is_some() && !world.wanted(n) {
            return Some(("Niemand braucht Dampf", None));
        }
    }
    for (need, power, none, less) in [(s.steam, false, "Kein Rohr angeschlossen", "Zu wenig Dampf"), (s.power, true, "Kein Kabel angeschlossen", "Zu wenig Strom")] {
        if need > 0 {
            match world.net_of(n, power) {
                None => return Some((none, None)),
                Some(net) if net.demand > 0 && net.share < 990 => return Some((less, None)),
                _ => {}
            }
        }
    }
    if b.kind == Kind::WasteYard {
        if world.waste.vans.get(&n).is_some_and(|v| v.stuck) {
            return Some(("Der Wagen findet nicht zurück", None));
        }
        if world.round_of(n).is_empty() {
            return Some(("Keine Häuser an der Straße", None));
        }
        if b.work.is_none() && !world.sortable(n) {
            return if world.waste.bins.is_empty() { Some(("Müll gibt es ab 30 Einwohnern", None)) } else { None };
        }
    }
    if b.kind == Kind::Council && !world.council_open() {
        return Some(("Keine Straße für die Kehrer", None));
    }
    if matches!(b.kind, Kind::GuardPost | Kind::Precinct) {
        if world.street_doors(b).is_empty() {
            return Some(("Keine Straße für die Streife", None));
        }
        if world.beat_of(n).is_empty() {
            return Some(("Kein Lager an der Straße zu bewachen", None));
        }
    }
    if b.kind == Kind::Ambulance {
        if world.health.cars.get(&n).is_some_and(|c| c.ride.stuck) {
            return Some(("Der Wagen findet nicht zurück", None));
        }
        if world.street_doors(b).is_empty() {
            return Some(("Keine Straße für den Wagen", None));
        }
        if !world.all().any(|(_, b)| matches!(b.kind, Kind::Practice | Kind::Hospital)) {
            return Some(("Keine Praxis und kein Spital auf der Insel", None));
        }
    }
    if b.kind == Kind::BeamPump && !world.drilled(b) {
        return Some(("Der Bagger bohrt noch", None));
    }
    if b.kind == Kind::Pump && world.granted(n) < 1000 {
        return Some(("Der Bach gibt zu wenig Wasser", None));
    }
    if let Some(r) = world.recipe(n) {
        if b.work.is_none() {
            if let Some((_, t)) = r.takes.iter().enumerate().find(|(i, t)| b.has[*i] < t.1 && world.asks(n, t.0) > 0) {
                return Some(("Wartet auf", Some(t.0)));
            }
            if let Some((_, t)) = r.gives.iter().enumerate().filter(|_| b.clogged(&r)).find(|(i, t)| b.done[*i] + t.1 > super::kinds::holds(b.kind, t.0)) {
                // Either nobody needs it or the carts are too few.
                let full = world.stock[t.0 as usize] >= world.room();
                return Some(if full { ("Lager voll mit", Some(t.0)) } else { ("Abholung stockt: mehr Lager bauen", None) });
            }
            match b.kind {
                Kind::Boiler => return Some(("Niemand braucht Dampf", None)),
                Kind::Fusion => return Some(("Kein Kabel oder kein Verbraucher", None)),
                Kind::Paver => return Some(("Alle Straßen sind fest", None)),
                k if k.digs() && world.dig_lacks(k).is_some() => return Some(("Zum Aufschütten fehlt", world.dig_lacks(k))),
                Kind::Digger if world.too_small(b.level) => return Some(("Der Auftrag braucht eine höhere Ausbaustufe", None)),
                Kind::Digger if world.cut_off() => return Some(("Kein Weg vom Lager zur Baustelle", None)),
                Kind::Digger if world.trucks().next().is_some() => return Some(("Wartet auf die Lastwagen", None)),
                k if k.digs() => return Some(("Kein Auftrag im Gelände", None)),
                Kind::TractorYard => return Some(("Kein Acker im Umkreis von 10 Feldern", None)),
                _ => {}
            }
        }
    } else if b.kind == Kind::Dock && world.way_to_depot(n).is_none() {
        return Some(("Keine Straße zum Lager", None));
    }
    if b.kind == Kind::Screw && b.pool == 0 {
        return Some(("Daneben fehlt eine Stufe im Bach", None));
    }
    if let Some(deck) = super::cards::READERS.iter().position(|k| *k == b.kind) {
        if world.decks[deck].cards.is_empty() {
            return Some(("Keine Karten im Stapel", None));
        }
    }
    if s.workers > 0 && world.hands[usize::from(s.crew)] < 900 {
        return Some((["Zu wenig Arbeiter", "Zu wenig Mechaniker", "Zu wenig Signaltechniker", "Zu wenig Orbitalisten"][usize::from(s.crew & 3)], None));
    }
    None
}
