//! The settlements follow their work: fields along the stream, an exposed
//! wind farm, a rail yard and a broad clear block for the launch tower.

use super::ground::Terraces;
use super::*;

pub(super) fn streets(w: &mut World) {
    widen(w);
    let terraces = |north, crest, south| Terraces { north, crest, south };
    let (hills, columns): (_, &[i32]) = match w.site {
        Site::Spring => {
            // The lake in the north and its stream come first, above the town.
            step(w);
            slope(w, |_, y| (y - 47).clamp(0, 3));
            grid(w, &[22, 28, 34, 39, 44, 52], &[13, 22, 38, 50]);
            waterworks(w);
            return;
        }
        Site::Glass => (terraces(3, 2, -3), &[12, 20, 28, 37, 43, 52]),
        // Turbines on the crest above the scrap works.
        Site::Storm => (terraces(4, 4, 2), &[15, 23, 29, 37, 43, 52]),
        // Greenhouses in the north lie lower, the fields above the valley.
        Site::Growth => (terraces(-3, 2, 3), &[12, 20, 26, 37, 44, 52]),
        Site::Archive => (terraces(5, 3, -2), &[15, 21, 26, 37, 43, 52]),
        Site::Launch => (terraces(2, 3, 3), &[11, 19, 27, 38, 44, 52]),
        Site::Wreck => (terraces(-3, 3, 0), &[15, 21, 37, 44, 52]),
        Site::Home | Site::Orbit => unreachable!(),
    };
    hills.shape(w);
    let mut rows = hills.rows();
    if w.site == Site::Wreck {
        // Two roads side by side to the shore, the large dump truck fills one.
        *rows.last_mut().unwrap() = 45;
        railway(w, 45, [18, 42], false);
    }
    grid(w, &rows, columns);
}

/// Give local workshops contiguous frontage before placing the housing and utilities.
pub(super) fn industry(w: &mut World, p: &Plan) {
    let works: &[(Kind, usize)] = match w.site {
        Site::Spring => &[(Dredger, 1), (Digger, 1), (TractorYard, 1), (Acre, 4), (Bakery, 2), (Drones, 2), (Lab, 1), (Computer, 2)],
        Site::Glass => &[(DustTrap, 4), (GlassWorks, 4), (TubeShop, 2), (Foundry, 1), (Computer, 2), (Observatory, 1)],
        Site::Storm => &[(Catcher, 4), (Grabber, 1), (Crusher, 1), (Digger, 1), (Miller, 1), (Sorter, 2), (Foundry, 1), (Battery, 2), (SteamTank, 2), (ElectricBoiler, 1), (Drones, 1), (Press, 4)],
        Site::Growth => &[(TractorYard, 1), (Acre, 2), (Greenhouse, 3), (Pharmacy, 2), (Weaver, 2), (Composter, 2), (Digger, 1), (WasteYard, 1), (WastePlant, 1)],
        Site::Archive => &[(Salvage, 2), (Computer, 4), (Smith, 1), (Digger, 1), (Puncher, 1), (Reader, 1), (Lab, 2)],
        Site::Launch => &[(Pad, 1), (Digger, 1), (HullShop, 2), (FuelShop, 2), (SuitShop, 2), (Computer, 1), (SynthHall, 1), (DustTrap, 1)],
        Site::Wreck => &[(Catcher, 4), (Grabber, 1), (Crusher, 1), (Digger, 1), (Sorter, 4), (Foundry, 2), (GearShop, 1), (Smith, 1)],
        Site::Home | Site::Orbit => unreachable!(),
    };
    if w.site == Site::Wreck {
        // The large trucks load close to the shore, next door to a depot.
        must(w, Command::Build { kind: Depot, x: 38, y: 41, turn: 0 });
        must(w, Command::Build { kind: TipperShed, x: 41, y: 42, turn: 0 });
    }
    if w.site == Site::Glass {
        // The stream needs the long free plots, and a yard that drills.
        p.put(w, &[(Digger, 1)]);
        springs::irrigate(w, 28);
    }
    p.put(w, works);
    p.put(w, &[(Council, 1)]);
}

/// Fewer condensers beside the river, fewer algae tanks where they grow twice
/// as fast and larger reserves of power for the computers and the launch pad.
pub(super) fn utilities(w: &mut World, p: &Plan) {
    let (condensers, tanks, presses, wind, solar) = match w.site {
        Site::Spring => (6, 7, 2, 1, 2),
        Site::Storm => (9, 8, 0, 1, 1),
        Site::Growth => (12, 6, 4, 2, 3),
        Site::Launch => (14, 12, 5, 6, 4),
        Site::Archive => (9, 8, 4, 6, 5),
        Site::Glass => (9, 8, 4, 4, 3),
        Site::Wreck => (13, 11, 6, 2, 2),
        _ => (9, 8, 4, 2, 2),
    };
    let kitchens = if w.site == Site::Wreck { 6 } else { 4 };
    p.put(w, &[(Depot, 5), (Condenser, condensers), (Tank, tanks), (Kitchen, kitchens), (Press, presses), (Wind, wind), (Solar, solar), (Battery, 2)]);
}
