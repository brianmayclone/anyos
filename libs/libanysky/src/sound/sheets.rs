//! What every spot is made of.

use super::deeds::*;
use super::people::*;
use super::spots::{Bed::{self, *}, Deed, Sheet, Spot};
use super::voice::{Dice, Voice};
use alloc::vec::Vec;

const fn air(high: f32, low: f32, loud: f32) -> Bed {
    Air { high, low, loud, beat: 0.11, deep: 0.35 }
}
const fn tone(pitch: f32, loud: f32) -> Bed {
    Hum { pitch, loud, beat: 0.17, deep: 0.3 }
}
/// Evenly, as machines do.
const fn even(every: f32, make: fn(&mut Dice, u32, &mut Vec<Voice>)) -> Deed {
    Deed { every, loose: 0.0, make }
}
const fn loose(every: f32, make: fn(&mut Dice, u32, &mut Vec<Voice>)) -> Deed {
    Deed { every, loose: 1.0, make }
}
const fn sheet_of(loud: f32, music: f32, beds: &'static [Bed], deeds: &'static [Deed]) -> Sheet {
    Sheet { loud, music, beds, deeds }
}

/// In the order of `Spot`.
static SHEETS: [Sheet; 43] = [
    // Heart
    sheet_of(1.13, 0.6, &[Hum { pitch: 55.0, loud: 0.10, beat: 0.8, deep: 0.8 }, Hum { pitch: 82.4, loud: 0.06, beat: 0.8, deep: 0.7 }, air(0.05, 0.01, 0.12)], &[loose(2.2, far), loose(5.0, creak)]),
    // Depot
    sheet_of(1.09, 0.6, &[air(0.05, 0.01, 0.14)], &[loose(1.3, crate_down), loose(2.6, puff), loose(3.5, squeak), loose(4.0, chat), loose(6.0, call)]),
    // Dock
    sheet_of(1.02, 0.6, &[Air { high: 0.05, low: 0.008, loud: 0.45, beat: 0.13, deep: 0.7 }, Hum { pitch: 62.0, loud: 0.05, beat: 7.0, deep: 0.8 }], &[loose(2.4, creak), loose(9.0, horn), loose(5.0, call), loose(3.8, chain), loose(3.0, crate_down)]),
    // Home
    sheet_of(1.58, 0.6, &[air(0.03, 0.008, 0.10)], &[loose(2.0, chat), loose(3.2, table), loose(4.5, glasses), even(0.5, soft_tick), loose(9.0, laugh)]),
    // Water
    sheet_of(0.79, 0.65, &[Air { high: 0.25, low: 0.05, loud: 0.14, beat: 0.4, deep: 0.4 }], &[loose(0.35, drip), loose(0.22, bubble), loose(3.0, puff), loose(5.0, squeak)]),
    // Wheel
    sheet_of(0.61, 0.6, &[Air { high: 0.22, low: 0.03, loud: 0.26, beat: 0.6, deep: 0.3 }], &[even(0.62, paddle), loose(3.2, creak), loose(0.6, drip)]),
    // Bubbles
    sheet_of(1.29, 0.65, &[tone(110.0, 0.025), air(0.10, 0.02, 0.06)], &[loose(0.11, bubble), loose(0.7, drip), loose(4.0, glasses), loose(5.0, puff)]),
    // Kitchen
    sheet_of(0.94, 0.6, &[Air { high: 0.7, low: 0.25, loud: 0.07, beat: 0.3, deep: 0.5 }], &[loose(2.6, chop), loose(2.3, pots), loose(0.25, bubble), loose(3.0, chat), loose(5.0, puff)]),
    // Bakery
    sheet_of(1.03, 0.6, &[Air { high: 0.04, low: 0.006, loud: 0.35, beat: 0.5, deep: 0.4 }], &[loose(0.75, dough), loose(0.16, crackle), loose(4.0, chat), loose(4.5, shovel), loose(5.5, hum)]),
    // Press
    sheet_of(0.90, 0.6, &[air(0.05, 0.01, 0.18), tone(49.0, 0.05)], &[even(1.9, stamp), loose(4.0, ratchet), loose(5.0, shovel)]),
    // Scrap
    sheet_of(0.95, 0.6, &[air(0.05, 0.01, 0.16), tone(73.0, 0.04)], &[loose(0.9, clatter), loose(3.5, chain), loose(4.0, servo), loose(4.0, crate_down)]),
    // Furnace
    sheet_of(0.86, 0.6, &[Air { high: 0.035, low: 0.004, loud: 0.75, beat: 0.7, deep: 0.4 }, Air { high: 0.5, low: 0.2, loud: 0.05, beat: 0.23, deep: 0.8 }], &[loose(0.13, crackle), loose(4.0, shovel), loose(3.0, puff), loose(2.4, pots)]),
    // Shop
    sheet_of(1.36, 0.6, &[tone(98.0, 0.045), Air { high: 0.3, low: 0.1, loud: 0.05, beat: 5.0, deep: 0.6 }], &[loose(2.6, lathe), loose(2.8, rivets), loose(3.0, ratchet), loose(3.4, clatter)]),
    // Loom
    sheet_of(1.48, 0.55, &[air(0.05, 0.01, 0.12), tone(86.0, 0.03)], &[even(0.52, loom), loose(6.0, chat), loose(4.0, squeak)]),
    // Smith
    sheet_of(0.72, 0.5, &[Air { high: 0.035, low: 0.004, loud: 0.45, beat: 0.35, deep: 0.7 }], &[even(0.36, anvil), loose(6.5, hammer), loose(0.2, crackle), loose(5.0, puff)]),
    // Boiler
    sheet_of(0.71, 0.6, &[Air { high: 0.16, low: 0.03, loud: 0.30, beat: 1.7, deep: 0.8 }, Air { high: 0.03, low: 0.004, loud: 0.40, beat: 0.4, deep: 0.3 }], &[loose(5.0, valve), loose(3.4, shovel), loose(0.4, bubble), loose(3.5, contract)]),
    // Turbine
    sheet_of(0.67, 0.6, &[Hum { pitch: 220.0, loud: 0.030, beat: 0.2, deep: 0.4 }, Hum { pitch: 441.5, loud: 0.018, beat: 0.31, deep: 0.5 }, Air { high: 0.4, low: 0.12, loud: 0.13, beat: 11.0, deep: 0.25 }, tone(50.0, 0.08)], &[loose(5.0, valve), loose(3.0, contract)]),
    // Mill
    sheet_of(1.00, 0.65, &[Air { high: 0.05, low: 0.008, loud: 0.42, beat: 0.12, deep: 0.6 }], &[even(0.95, blade), loose(3.6, creak), even(0.475, soft_tick)]),
    // Spark
    sheet_of(2.55, 0.6, &[tone(100.0, 0.022), tone(200.0, 0.022), Hum { pitch: 300.0, loud: 0.016, beat: 0.4, deep: 0.6 }], &[loose(1.5, zap), loose(0.3, crackle), loose(4.0, relays)]),
    // Bench
    sheet_of(1.34, 0.65, &[tone(100.0, 0.025), air(0.3, 0.08, 0.04)], &[loose(1.6, glasses), loose(2.6, puff), loose(3.0, ratchet), loose(4.0, beeps), loose(5.0, murmur)]),
    // Radio
    sheet_of(1.21, 0.25, &[Air { high: 0.5, low: 0.15, loud: 0.09, beat: 0.27, deep: 0.8 }, tone(100.0, 0.015)], &[loose(3.0, dial), loose(0.25, crackle)]),
    // Synths
    sheet_of(3.00, 0.6, &[tone(73.4, 0.018), tone(147.5, 0.014)], &[loose(0.8, servo), loose(2.2, beeps), loose(1.8, relays), loose(3.0, steps)]),
    // Lab
    sheet_of(1.87, 0.65, &[tone(110.0, 0.02), air(0.05, 0.01, 0.06)], &[loose(0.22, bubble), loose(3.0, zap), loose(2.8, glasses), loose(5.0, murmur), even(0.5, soft_tick)]),
    // Station
    sheet_of(1.17, 0.55, &[Air { high: 0.14, low: 0.03, loud: 0.13, beat: 1.1, deep: 0.8 }], &[loose(12.0, speaker), loose(9.0, whistle), loose(3.0, steps), loose(4.0, chat), loose(3.5, puff)]),
    // Engine
    sheet_of(1.03, 0.55, &[air(0.05, 0.01, 0.14)], &[Deed { every: 0.25, loose: 0.06, make: chug }, loose(4.5, ratchet), loose(5.0, squeak), loose(6.0, call)]),
    // Field
    sheet_of(1.20, 0.8, &[Air { high: 0.12, low: 0.03, loud: 0.16, beat: 0.14, deep: 0.8 }], &[loose(1.4, bird), loose(1.1, cricket), loose(3.0, bird)]),
    // Garden
    sheet_of(1.45, 0.75, &[air(0.08, 0.02, 0.07), tone(120.0, 0.014)], &[loose(0.5, drip), loose(2.0, bird), loose(5.0, pour), loose(1.6, cricket)]),
    // Drones
    sheet_of(1.79, 0.6, &[Hum { pitch: 185.0, loud: 0.022, beat: 9.0, deep: 0.6 }, Hum { pitch: 191.0, loud: 0.022, beat: 11.0, deep: 0.6 }, air(0.2, 0.05, 0.07)], &[loose(2.2, rotor), loose(3.5, beeps), loose(4.0, servo)]),
    // Yard
    sheet_of(1.13, 0.55, &[Air { high: 0.05, low: 0.008, loud: 0.28, beat: 0.12, deep: 0.6 }], &[loose(1.9, rivets), loose(1.7, knock), loose(3.5, saw), loose(4.5, creak), loose(5.0, call)]),
    // Relays
    sheet_of(1.46, 0.6, &[tone(100.0, 0.040), air(0.12, 0.02, 0.12), Hum { pitch: 199.0, loud: 0.018, beat: 0.5, deep: 0.5 }], &[loose(0.45, relays), loose(0.7, relays), loose(6.0, count), loose(5.0, beeps)]),
    // Cards
    sheet_of(1.22, 0.55, &[tone(100.0, 0.03), air(0.08, 0.02, 0.10)], &[even(0.105, cards), loose(2.5, relays), loose(4.5, ratchet)]),
    // Pad
    sheet_of(0.74, 0.55, &[Air { high: 0.35, low: 0.08, loud: 0.13, beat: 0.19, deep: 0.8 }, Air { high: 0.04, low: 0.005, loud: 0.40, beat: 0.11, deep: 0.5 }], &[loose(10.0, speaker), loose(4.0, valve), loose(3.0, beeps), loose(4.0, clatter)]),
    // Frost
    sheet_of(1.09, 0.8, &[tone(65.4, 0.06), air(0.02, 0.004, 0.10)], &[loose(0.9, contract), loose(4.0, creak), loose(5.0, far)]),
    // Fusion
    sheet_of(1.10, 0.5, &[Hum { pitch: 43.0, loud: 0.10, beat: 1.6, deep: 0.7 }, Hum { pitch: 129.5, loud: 0.05, beat: 3.2, deep: 0.7 }, Air { high: 0.06, low: 0.01, loud: 0.35, beat: 1.6, deep: 0.6 }, Hum { pitch: 1046.0, loud: 0.010, beat: 5.0, deep: 0.8 }], &[loose(2.6, far), loose(4.0, zap), loose(5.0, beeps)]),
    // Tavern
    sheet_of(1.28, 0.0, &[Air { high: 0.09, low: 0.03, loud: 0.12, beat: 0.23, deep: 0.5 }], &[loose(1.1, banter), loose(0.55, babble), loose(1.4, glasses), loose(6.0, mirth), loose(2.2, table), even(0.175, dance)]),
    // Bath
    sheet_of(0.77, 0.55, &[Air { high: 0.2, low: 0.05, loud: 0.13, beat: 0.3, deep: 0.5 }], &[loose(1.5, splash), loose(0.3, drip), loose(6.0, hum), loose(3.6, chat), loose(4.0, puff)]),
    // Makers
    sheet_of(1.75, 0.55, &[tone(98.0, 0.02), air(0.05, 0.01, 0.08)], &[loose(1.8, knock), loose(3.2, saw), loose(3.0, ratchet), loose(3.6, chat), loose(4.0, zap)]),
    // Cinema
    sheet_of(1.44, 0.0, &[air(0.05, 0.01, 0.07)], &[even(0.0625, reel), even(0.16, piano), loose(7.0, gasp), loose(5.0, murmur)]),
    // Stars
    sheet_of(0.87, 0.7, &[tone(65.4, 0.035), air(0.04, 0.008, 0.10)], &[loose(1.5, far), even(1.0, soft_tick), loose(6.0, servo), loose(8.0, murmur)]),
    // Lamp
    sheet_of(0.69, 0.8, &[Air { high: 0.3, low: 0.08, loud: 0.09, beat: 6.0, deep: 0.35 }], &[loose(1.0, crackle), loose(4.5, steps), loose(1.6, cricket)]),
    // Fountain
    sheet_of(0.56, 0.7, &[Air { high: 0.4, low: 0.08, loud: 0.17, beat: 0.35, deep: 0.4 }], &[loose(0.16, drip), loose(4.0, puff), loose(6.0, giggle), loose(5.0, bird)]),
    // Clock
    sheet_of(0.86, 0.7, &[air(0.05, 0.01, 0.06)], &[even(0.5, tick), Deed { every: 11.0, loose: 0.0, make: chime }, loose(5.0, ratchet), loose(6.0, steps)]),
    // Square
    sheet_of(1.06, 0.75, &[Air { high: 0.06, low: 0.01, loud: 0.25, beat: 0.13, deep: 0.6 }], &[loose(3.0, dove), loose(3.4, steps), loose(5.0, murmur), loose(4.0, bird)]),
];

pub fn sheet(spot: Spot) -> &'static Sheet {
    &SHEETS[spot as usize]
}
