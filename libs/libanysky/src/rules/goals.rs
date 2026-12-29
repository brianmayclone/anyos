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

pub static GOALS: [Goal; 15] = [
    Goal { title: "Wasser fangen", text: "Baue einen Kondensator an die Straße. Karren holen das Wasser ins Lager.", reached: |w| w.made[Good::Water as usize] >= 1 },
    Goal { title: "Algen züchten", text: "Baue einen Algentank an die Straße. Er bekommt Wasser aus dem Lager.", reached: |w| w.made[Good::Algae as usize] >= 1 },
    Goal { title: "Nahrung kochen", text: "Eine Garküche macht aus Algen und Wasser Nahrung.", reached: |w| w.made[Good::Food as usize] >= 1 },
    Goal { title: "Schrauber anwerben", text: "Baue drei Wohnhäuser an die Straße. Ohne Hände laufen Maschinen langsam.", reached: |w| w.people(1) + w.people(2) >= 20 },
    Goal { title: "Schrott fischen", text: "Schrottfänger brauchen den Inselrand. Verlängere die Straße dorthin.", reached: |w| w.made[Good::Scrap as usize] >= 5 },
    Goal { title: "Feuer machen", text: "Brikettpresse und Dampfkessel bauen, dann ein Rohr zu einem Sortierwerk legen.", reached: |w| w.made[Good::Steel as usize] >= 1 },
    Goal { title: "Messing schmelzen", text: "Die Messinghütte braucht Buntmetall und Dampf.", reached: |w| w.made[Good::Brass as usize] >= 5 },
    Goal { title: "Das erste Getriebe", text: "Stahl und Messing werden in der Getriebewerkstatt zu Getrieben.", reached: |w| w.made[Good::Gear as usize] >= 1 },
    Goal { title: "Handel treiben", text: "Baue einen Lufthafen an den Rand und lege im Handel fest, was verkauft wird.", reached: |w| w.all().any(|(_, b)| b.visit.is_some()) },
    Goal { title: "Forschen", text: "Baue ein Labor und erforsche die Werkstätten.", reached: |w| w.knows(Topic::Workshops) },
    Goal { title: "Mechaniker ausbilden", text: "Stelle Kleidung und Werkzeug her und erforsche die Mechaniker.", reached: |w| w.knows(Topic::Mechanics) },
    Goal { title: "Ein besseres Haus", text: "Wähle ein volles, zufriedenes Haus und werte es auf.", reached: |w| w.people(2) > 0 },
    Goal { title: "Auf Schienen", text: "Erforsche die Eisenbahn. Ein Bahnhof beim Lager, einer bei fernen Maschinen, dazwischen Gleise und ein Zug.", reached: |w| w.trains.iter().flatten().any(|t| t.trips > 1) },
    Goal { title: "Unter Strom", text: "Erforsche Windkraft oder Turbinen und baue ein Röhrenwerk. Halte Dampf für Stürme bereit.", reached: |w| w.made[Good::Tube as usize] >= 1 },
    Goal { title: "Ein Kern für LOTSE", text: "Baue im Kernwerk den ersten Rechenkern.", reached: |w| w.made[Good::Core as usize] >= 1 },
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
    if !b.on {
        return Some(("Abgeschaltet", None));
    }
    if matches!(b.kind, Kind::Heart | Kind::Depot) {
        return None;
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
    for (need, power, none, less) in [(s.steam, false, "Kein Rohr angeschlossen", "Zu wenig Dampf"), (s.power, true, "Kein Kabel angeschlossen", "Zu wenig Strom")] {
        if need > 0 {
            match world.net_of(n, power) {
                None => return Some((none, None)),
                Some(net) if net.demand > 0 && net.share < 990 => return Some((less, None)),
                _ => {}
            }
        }
    }
    if let Some(r) = &s.recipe {
        if b.work.is_none() {
            if let Some((_, t)) = r.takes.iter().enumerate().find(|(i, t)| b.has[*i] < t.1) {
                return Some(("Wartet auf", Some(t.0)));
            }
            if let Some((_, t)) = r.gives.iter().enumerate().find(|(i, t)| b.done[*i] + t.1 > super::kinds::holds(b.kind, t.0)) {
                // Either nobody needs it or the carts are too few.
                let full = world.stock[t.0 as usize] >= world.room();
                return Some(if full { ("Lager voll mit", Some(t.0)) } else { ("Abholung stockt: mehr Lager bauen", None) });
            }
            if b.kind == Kind::Boiler {
                return Some(("Niemand braucht Dampf", None));
            }
        }
    } else if b.kind == Kind::Dock && world.way_to_depot(n).is_none() {
        return Some(("Keine Straße zum Lager", None));
    }
    if s.workers > 0 && world.hands[usize::from(s.mechanics)] < 900 {
        return Some((if s.mechanics { "Zu wenig Mechaniker" } else { "Zu wenig Arbeiter" }, None));
    }
    None
}
