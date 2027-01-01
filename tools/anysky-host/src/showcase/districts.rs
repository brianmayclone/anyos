//! The settlements follow their work: fields along the stream, an exposed
//! wind farm, a rail yard and a broad clear block for the launch tower.

use super::*;

/// Keep the centre and the quay level. Northbound roads cross the steps
/// straight on, with a landing before the next junction.
fn terrace(w: &mut World, foot: i32, rise: i32) {
    for y in 0..=foot {
        let height = (i32::from(BASE) + (foot - y).min(rise.abs()) * rise.signum()) as u8;
        for x in 0..land::ROW {
            w.land[land::corner(x, y)] = height;
        }
        for x in 0..SIDE {
            w.fields[index(x, y)].level = height;
        }
    }
}

pub(super) fn streets(w: &mut World) {
    match w.site {
        Site::Spring => {
            // Keep the large plots together on the right bank.
            widen(w, 20.0);
            step(w);
            grid(w, &[22, 28, 34, 40, 46], &[22, 38]);
            waterworks(w);
        }
        Site::Glass => {
            widen(w, 19.0);
            grid(w, &[20, 26, 34, 40, 46], &[20, 28, 38, 44]);
        }
        Site::Storm => {
            widen(w, 20.0);
            terrace(w, 26, 4);
            grid(w, &[19, 28, 34, 40, 46, 51], &[23, 29, 37, 43]);
            // A line of turbines along the windy crest above the scrap works.
            for x in [24, 27, 30, 33, 38] {
                must(w, Command::Build { kind: Wind, x, y: 17, turn: 0 });
            }
        }
        Site::Growth => {
            widen(w, 20.0);
            grid(w, &[19, 27, 34, 41, 47], &[20, 26, 37, 45]);
        }
        Site::Archive => {
            widen(w, 18.5);
            grid(w, &[21, 28, 34, 41, 46], &[21, 26, 37, 43]);
        }
        Site::Launch => {
            widen(w, 21.0);
            grid(w, &[18, 25, 34, 43, 49], &[19, 27, 38, 46]);
        }
        Site::Wreck => {
            widen(w, 18.5);
            terrace(w, 23, -3);
            railway(w, 46, [18, 42], false);
            grid(w, &[18, 25, 30, 34, 40, 46], &[21, 37]);
        }
        Site::Home | Site::Orbit => unreachable!(),
    }
}

/// Give local workshops contiguous frontage before placing the housing and utilities.
pub(super) fn industry(w: &mut World, p: &Plan) {
    let works: &[(Kind, usize)] = match w.site {
        Site::Spring => &[(Dredger, 1), (TractorYard, 1), (Acre, 4), (Bakery, 2), (Drones, 2), (Lab, 1), (Computer, 2)],
        Site::Glass => &[(DustTrap, 4), (GlassWorks, 4), (TubeShop, 2), (Foundry, 1), (Computer, 2), (Observatory, 1)],
        Site::Storm => &[(Catcher, 4), (Miller, 1), (Sorter, 2), (Foundry, 1), (Battery, 2), (SteamTank, 2), (ElectricBoiler, 1), (Drones, 1), (Press, 4)],
        Site::Growth => &[(TractorYard, 1), (Acre, 2), (Greenhouse, 3), (Pharmacy, 2), (Weaver, 2), (Composter, 1)],
        Site::Archive => &[(Salvage, 2), (Computer, 4), (Smith, 1), (Digger, 1), (Puncher, 1), (Reader, 1), (Lab, 2)],
        Site::Launch => &[(Pad, 1), (HullShop, 2), (FuelShop, 2), (SuitShop, 2), (Computer, 1), (SynthHall, 1), (DustTrap, 1)],
        Site::Wreck => &[(Catcher, 4), (Grabber, 1), (Crusher, 1), (Digger, 1), (TipperShed, 1), (Sorter, 4), (Foundry, 2), (GearShop, 1), (Smith, 1)],
        Site::Home | Site::Orbit => unreachable!(),
    };
    p.put(w, works);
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
        _ => (9, 8, 4, 2, 2),
    };
    p.put(w, &[(Depot, 2), (Condenser, condensers), (Tank, tanks), (Kitchen, 4), (Press, presses), (Wind, wind), (Solar, solar), (Battery, 2)]);
}
