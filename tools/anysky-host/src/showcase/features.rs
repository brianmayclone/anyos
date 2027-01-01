//! Working examples of the systems that need more than a building.
use super::{first, must, pass, Command, Kind, Site, World};
use libanysky::rules::ideas;
use libanysky::rules::island::{HIGH, MEDIUM};
use libanysky::rules::observatory::{LOTSE, PLAN, UPGRADE};
use Kind::*;

/// The wind turbine north of the railway feeds the town through four
/// transformers. A cable in the service lane would bypass the entire line.
pub(super) fn power(w: &mut World) {
    for y in 43..=45 {
        must(w, Command::Road { x: 47, y });
    }
    must(w, Command::Build { kind: Wind, x: 45, y: 43, turn: 3 });
    for (x, y, voltage) in [(24, 45, MEDIUM), (26, 45, HIGH), (41, 44, HIGH), (43, 44, MEDIUM)] {
        must(w, Command::Substation { x, y, voltage });
    }
    for (x, y, voltage) in [(23, 45, 0), (25, 45, MEDIUM), (27, 45, HIGH), (40, 44, HIGH), (42, 44, MEDIUM), (44, 44, 0)] {
        must(w, Command::Mast { x, y, voltage });
    }
}

fn buildings(w: &World, kind: Kind) -> Vec<u16> {
    w.all().filter(|(_, b)| b.kind == kind).map(|(n, _)| n).collect()
}

/// Choose the recipe before the first cart is ordered and before the
/// shelves are stocked. A works can only change after its old output leaves.
pub(super) fn recipe(w: &mut World, building: u16, kind: Kind) {
    match (w.site, kind) {
        (Site::Growth, Weaver | Pharmacy) if w.count(kind) == 1 => {
            must(w, Command::Crop { building, action: 1 });
        }
        (Site::Spring, Kitchen) if w.count(kind) <= 2 => {
            let action = w.count(kind) as u8;
            must(w, Command::Crop { building, action });
        }
        _ => {}
    }
}

/// The spring rotates grain, potatoes and beans. Growth processes flax and
/// herbs in its local workshops and treats the soil automatically.
pub(super) fn farming(w: &mut World) {
    w.ideas |= 0b1001 | (1 << ideas::SEEDER) | (1 << ideas::CATCHER) | (1 << ideas::DOSER);
    for building in buildings(w, TractorYard) {
        let action = match w.site { Site::Spring => 1, Site::Growth => 3, _ => 2 };
        must(w, Command::Crop { building, action });
        if w.site == Site::Spring {
            must(w, Command::Crop { building, action: 4 });
        }
    }
    if w.site == Site::Growth {
        for building in buildings(w, Acre) {
            must(w, Command::Crop { building, action: 3 });
            must(w, Command::Crop { building, action: 6 });
        }
    }
}

/// A refit in flight waits for landing. Work in stages to leave a model of
/// each generation in the hangar, including one for the player to upgrade.
fn refit(w: &mut World, slots: u8) {
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        for building in buildings(w, Drones) {
            for slot in 0..slots {
                must(w, Command::UpgradeDrone { building, slot });
            }
        }
    }
    w.visit(0);
}

/// Start the press and the crews before the trial run so the player opens
/// an actual stack of newspapers and can send help to any island.
pub(super) fn prepare(w: &mut World) {
    w.paper.press_on = true;
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        if w.site == Site::Wreck {
            let yard = first(w, Digger);
            for _ in 1..4 {
                must(w, Command::UpgradeDigger(yard));
            }
        }
        // Preventive maintenance, including lines and wind turbines.
        for building in buildings(w, RepairShop) {
            for action in [3, 4] {
                must(w, Command::Repair { building, action });
            }
        }
    }
    refit(w, 3);
    let towers = buildings(w, Observatory);
    let (building, second) = (towers[0], towers[1]);
    must(w, Command::Telescope { building: second, action: PLAN });
    must(w, Command::Telescope { building: second, action: UPGRADE });
    must(w, Command::Telescope { building, action: UPGRADE });
    // Upgrading a telescope takes 60, 120 and 180 seconds. Wait for
    // the next five-second weather tick before ordering another lens.
    for (seconds, slots) in [(70, 2), (130, 1)] {
        pass(w, seconds);
        must(w, Command::Telescope { building, action: UPGRADE });
        refit(w, slots);
    }
}

/// Keep the asteroid course open for the player and LOTSE.
pub(super) fn finish(w: &mut World) {
    let building = first(w, Observatory);
    assert_eq!(w.scope(building).level, 4);
    must(w, Command::Telescope { building, action: PLAN });
    must(w, Command::Telescope { building, action: LOTSE });
}
