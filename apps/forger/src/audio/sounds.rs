//! What everything in the world sounds like.

use libsynth::{Ambience, Layer, Wave};

use crate::block;
use crate::life::Species;

use Wave::{Sine, Square, Triangle};

const fn n(low: f32, high: f32, length: f32, gain: f32) -> Layer {
    Layer::noise(low, high, length, gain)
}

const fn t(wave: Wave, from: f32, to: f32, length: f32, gain: f32) -> Layer {
    Layer::tone(wave, from, to, length, gain)
}

/// A foot or a hand on a material, and a block of it that breaks or lands.
pub struct Material {
    pub touch: &'static [Layer],
    pub smash: &'static [Layer],
}

const STONE: Material = Material {
    touch: &[n(700.0, 3800.0, 0.05, 1.1), t(Sine, 210.0, 120.0, 0.05, 0.3)],
    smash: &[n(260.0, 3200.0, 0.2, 1.5), n(900.0, 5000.0, 0.07, 1.0).after(0.05), n(500.0, 3000.0, 0.1, 0.8).after(0.13), t(Sine, 130.0, 60.0, 0.12, 0.6)],
};
const EARTH: Material = Material {
    touch: &[n(90.0, 750.0, 0.09, 1.7), t(Sine, 95.0, 60.0, 0.06, 0.3)],
    smash: &[n(80.0, 1000.0, 0.22, 2.2), n(200.0, 1600.0, 0.12, 0.9).after(0.07), t(Sine, 90.0, 45.0, 0.12, 0.5)],
};
const GRASS: Material = Material {
    touch: &[n(500.0, 3200.0, 0.1, 0.65).swell(0.02), n(90.0, 600.0, 0.07, 1.0)],
    smash: &[n(500.0, 4200.0, 0.2, 1.0).swell(0.02), n(80.0, 800.0, 0.18, 1.7)],
};
const SAND: Material = Material {
    touch: &[n(1100.0, 5200.0, 0.13, 0.65).swell(0.03), n(120.0, 600.0, 0.06, 0.6)],
    smash: &[n(900.0, 5200.0, 0.32, 1.0).swell(0.04), n(120.0, 700.0, 0.12, 1.0)],
};
const SNOW: Material = Material {
    touch: &[n(900.0, 2600.0, 0.05, 0.8).swell(0.015), n(1300.0, 3600.0, 0.09, 0.8).after(0.045).swell(0.02)],
    smash: &[n(600.0, 2800.0, 0.2, 1.1).swell(0.03), n(1200.0, 3600.0, 0.12, 0.6).after(0.09)],
};
const WOOD: Material = Material {
    touch: &[t(Triangle, 250.0, 175.0, 0.08, 0.6), n(300.0, 1700.0, 0.04, 0.9)],
    smash: &[t(Triangle, 190.0, 95.0, 0.16, 0.8), n(400.0, 3000.0, 0.07, 1.3), n(500.0, 3600.0, 0.06, 1.0).after(0.06), t(Triangle, 310.0, 210.0, 0.07, 0.5).after(0.09)],
};
const LEAVES: Material = Material {
    touch: &[n(1800.0, 7500.0, 0.12, 0.5).swell(0.03)],
    smash: &[n(1500.0, 7500.0, 0.26, 0.8).swell(0.05), n(2200.0, 8000.0, 0.14, 0.5).after(0.12).swell(0.03)],
};
const GLASS: Material = Material {
    touch: &[t(Sine, 2100.0, 2050.0, 0.09, 0.25), n(2500.0, 8000.0, 0.025, 0.6)],
    smash: &[
        n(2400.0, 11000.0, 0.26, 1.2),
        t(Sine, 3150.0, 3100.0, 0.34, 0.2).after(0.02),
        t(Sine, 4270.0, 4240.0, 0.28, 0.16).after(0.07),
        t(Sine, 2480.0, 2440.0, 0.3, 0.16).after(0.12),
        t(Sine, 5230.0, 5190.0, 0.2, 0.12).after(0.17),
    ],
};
const METAL: Material = Material {
    touch: &[t(Triangle, 820.0, 800.0, 0.12, 0.25), n(1500.0, 6000.0, 0.03, 0.7)],
    smash: &[t(Triangle, 610.0, 590.0, 0.28, 0.35), t(Sine, 1490.0, 1470.0, 0.22, 0.2), n(900.0, 6000.0, 0.09, 1.1)],
};

/// Lava that lands or meets water.
const MOLTEN: Material = Material {
    touch: &[n(1800.0, 8000.0, 0.3, 0.6).swell(0.04)],
    smash: &[n(2000.0, 9500.0, 0.9, 1.1).swell(0.05), n(120.0, 700.0, 0.2, 1.4), n(1400.0, 6000.0, 0.6, 0.6).after(0.25).swell(0.1)],
};

pub fn material(id: block::Id) -> &'static Material {
    match block::item(id) {
        block::DIRT | block::CLAY | block::CONCRETE_WET => &EARTH,
        block::GRASS => &GRASS,
        block::LAVA => &MOLTEN,
        block::SAND | block::GRAVEL | block::BONES => &SAND,
        block::GUANO => &EARTH,
        block::MOSS => &GRASS,
        block::FERN | block::GLOWCAP => &LEAVES,
        block::ICICLE | block::CAVE_ICE | block::CRYSTAL => &GLASS,
        block::SNOW | block::WOOL | block::WOOLS..block::HIVE | block::DYES..block::WOOLS => &SNOW,
        block::WATER_WHEEL | block::WOOD_LOG | block::WOOD_PLANKS | block::WORKBENCH | block::HELM | block::WHEEL | block::TORCH | block::CHARGE | block::LADDER..=block::SHELF | block::POLE..=block::PADDOCK | block::HIVE | block::NET => &WOOD,
        block::LEAVES | block::NEEDLES | block::CACTUS | block::HAY | block::SAPLING | block::PINE_SAPLING | block::WHEAT | block::FLOWERS..=block::TANSY | block::NEST => &LEAVES,
        block::GLASS | block::RED_GLASS..=block::AMBER_GLASS | block::LAMP | block::LANTERN | block::HONEY | block::OBSIDIAN => &GLASS,
        block::RAIL..=block::HOPPER | block::IRON_ORE | block::CABLE..=block::SWITCH | block::GATE_AND..=block::GATE_NOT => &METAL,
        _ => &STONE,
    }
}

/// A stroke of a saw through a mast.
pub const SAW: &[Layer] = &[n(1100.0, 3600.0, 0.22, 0.55).swell(0.08), n(700.0, 2600.0, 0.2, 0.45).after(0.26).swell(0.07)];
pub const SNOWY: &[Layer] = SNOW.touch;
/// Boards that give way, one wheel over an edge, and getting under way.
pub const CREAK: &[Layer] = &[t(Triangle, 128.0, 176.0, 0.34, 0.16).swell(0.12).trembling(31.0, 0.16), t(Triangle, 262.0, 214.0, 0.2, 0.07).after(0.1).swell(0.06).trembling(43.0, 0.2)];
pub const JOLT: &[Layer] = &[t(Triangle, 120.0, 72.0, 0.08, 0.5), n(200.0, 1300.0, 0.05, 0.7)];
pub const CAST_OFF: &[Layer] = &[t(Triangle, 170.0, 110.0, 0.12, 0.6), n(250.0, 1500.0, 0.05, 0.9), t(Triangle, 230.0, 160.0, 0.09, 0.4).after(0.13)];
/// One blow of a steam engine, its whistle, and a wheel over a joint.
pub const CHUFF: &[Layer] = &[n(130.0, 1300.0, 0.13, 1.5).swell(0.012), n(900.0, 4200.0, 0.09, 0.4).swell(0.01), t(Sine, 105.0, 62.0, 0.09, 0.5)];
pub const WHISTLE: &[Layer] = &[
    t(Sine, 590.0, 622.0, 1.15, 0.4).swell(0.07).trembling(6.0, 0.012),
    t(Triangle, 742.0, 784.0, 1.1, 0.2).swell(0.09).trembling(6.0, 0.012),
    t(Sine, 884.0, 932.0, 1.05, 0.24).swell(0.1).trembling(6.0, 0.012),
    n(1800.0, 6500.0, 1.1, 0.35).swell(0.05),
];
/// The horn of an electric train, a low tone and then a high one.
pub const TRAIN_HORN: &[Layer] = &[
    t(Triangle, 311.0, 311.0, 0.5, 0.5).swell(0.03),
    t(Triangle, 370.0, 370.0, 0.5, 0.4).swell(0.03),
    t(Triangle, 415.0, 415.0, 0.7, 0.5).swell(0.03).after(0.5),
    t(Triangle, 494.0, 494.0, 0.7, 0.4).swell(0.03).after(0.5),
];
pub const CLACK: &[Layer] = &[n(500.0, 3200.0, 0.03, 0.9), t(Triangle, 330.0, 270.0, 0.06, 0.35), n(500.0, 3000.0, 0.03, 0.7).after(0.09)];
pub const CLICK: &[Layer] = &[n(1200.0, 6000.0, 0.02, 0.5), t(Sine, 520.0, 380.0, 0.05, 0.25)];
pub const SWITCH: &[Layer] = &[n(1500.0, 7000.0, 0.02, 1.3), t(Triangle, 340.0, 240.0, 0.05, 0.5), n(1500.0, 6000.0, 0.015, 0.8).after(0.05)];
pub const PICK_UP: &[Layer] = &[t(Sine, 420.0, 880.0, 0.09, 0.28)];
pub const BLOW: &[Layer] = &[t(Sine, 150.0, 60.0, 0.16, 1.2), n(200.0, 1500.0, 0.07, 1.2)];
pub const SPLASH: &[Layer] = &[n(350.0, 4200.0, 0.55, 1.3).swell(0.02), n(1200.0, 7000.0, 0.4, 0.5).after(0.1).swell(0.06), t(Sine, 190.0, 420.0, 0.14, 0.25).after(0.16)];
/// Ice that gives a little, and ice that breaks.
pub const CRACKS: &[Layer] = &[n(1400.0, 8200.0, 0.03, 1.1), t(Sine, 1500.0, 260.0, 0.22, 0.32), n(700.0, 4200.0, 0.05, 0.7).after(0.09), t(Sine, 980.0, 170.0, 0.3, 0.2).after(0.1)];
pub const ICE: &[Layer] = &[n(900.0, 8800.0, 0.09, 1.5), t(Sine, 1300.0, 180.0, 0.25, 0.4), n(500.0, 5200.0, 0.12, 1.0).after(0.07), n(350.0, 3800.0, 0.6, 1.1).after(0.16).swell(0.03)];
pub const PADDLE: &[Layer] = &[n(300.0, 2400.0, 0.4, 0.5).swell(0.12), t(Sine, 260.0, 480.0, 0.08, 0.1).after(0.2)];
pub const EXPLOSION: &[Layer] = &[
    n(1000.0, 9000.0, 0.09, 2.2),
    n(20.0, 420.0, 1.9, 7.0),
    t(Sine, 95.0, 24.0, 0.9, 3.0),
    n(200.0, 1800.0, 0.8, 1.4).after(0.06),
    n(40.0, 260.0, 2.6, 2.4).after(0.35).swell(0.3),
];
pub const THUNDER: &[Layer] = &[
    n(300.0, 4000.0, 0.35, 0.9),
    n(25.0, 300.0, 1.6, 4.0).after(0.08).swell(0.06),
    n(20.0, 170.0, 3.8, 5.0).after(0.5).swell(0.5),
    n(25.0, 220.0, 2.6, 2.6).after(1.7).swell(0.7),
];
/// A volcano that works below the ground.
pub const RUMBLE: &[Layer] = &[n(20.0, 140.0, 3.2, 5.0).swell(0.9), n(30.0, 260.0, 1.8, 2.2).after(0.8).swell(0.5), t(Sine, 38.0, 27.0, 2.6, 1.2).swell(0.8)];
pub const CRACKLE: &[Layer] = &[n(1500.0, 7000.0, 0.018, 0.6), n(900.0, 5000.0, 0.012, 0.4).after(0.07)];
/// A bird, higher or lower with the speed.
pub const BIRDS: [&[Layer]; 3] = [
    &[t(Sine, 3100.0, 3900.0, 0.1, 0.1).swell(0.02), t(Sine, 3500.0, 2900.0, 0.13, 0.1).after(0.14).swell(0.02), t(Sine, 3300.0, 4100.0, 0.09, 0.08).after(0.31).swell(0.02)],
    &[t(Sine, 2500.0, 2300.0, 0.24, 0.1).swell(0.05), t(Sine, 2050.0, 1900.0, 0.34, 0.1).after(0.3).swell(0.05)],
    &[t(Sine, 3600.0, 3700.0, 0.42, 0.08).swell(0.08).trembling(24.0, 0.13)],
];
pub const CRICKET: &[Layer] = &[
    t(Sine, 4300.0, 4300.0, 0.05, 0.05).swell(0.015),
    t(Sine, 4300.0, 4300.0, 0.05, 0.05).after(0.07).swell(0.015),
    t(Sine, 4300.0, 4300.0, 0.05, 0.05).after(0.14).swell(0.015),
];

/// Bees at their home, bees that are angry, and a net through the air.
pub const HUM: &[Layer] = &[t(Triangle, 228.0, 242.0, 0.7, 0.2).swell(0.25).trembling(23.0, 0.05).within(150.0, 1400.0), t(Square, 236.0, 224.0, 0.6, 0.05).swell(0.25).trembling(29.0, 0.06).within(200.0, 1800.0)];
pub const SWARM: &[Layer] = &[t(Square, 262.0, 318.0, 1.3, 0.2).swell(0.2).trembling(31.0, 0.09).within(200.0, 2600.0), t(Triangle, 281.0, 345.0, 1.3, 0.25).swell(0.3).trembling(37.0, 0.09)];
pub const SWISH: &[Layer] = &[n(500.0, 2600.0, 0.22, 0.5).swell(0.09)];

const WOOLLY: &[Layer] = &[
    t(Triangle, 320.0, 235.0, 0.6, 0.5).swell(0.07).trembling(11.0, 0.07).within(180.0, 1500.0),
    t(Square, 322.0, 236.0, 0.5, 0.18).swell(0.08).trembling(11.0, 0.07).within(300.0, 1900.0),
];
const HOPPER: &[Layer] = &[t(Sine, 1250.0, 1750.0, 0.07, 0.25), t(Sine, 1550.0, 1150.0, 0.09, 0.2).after(0.1)];
const HUSK: &[Layer] = &[
    t(Square, 72.0, 48.0, 1.1, 0.7).swell(0.2).trembling(17.0, 0.2).within(40.0, 520.0),
    n(120.0, 800.0, 1.0, 0.7).swell(0.3),
];
const HELPER: &[Layer] = &[t(Sine, 620.0, 780.0, 0.1, 0.25).swell(0.02), t(Sine, 780.0, 930.0, 0.12, 0.22).after(0.13).swell(0.02)];

const HEN: &[Layer] = &[
    t(Triangle, 520.0, 610.0, 0.07, 0.3).swell(0.01).within(400.0, 3000.0),
    t(Triangle, 500.0, 590.0, 0.06, 0.26).after(0.15).swell(0.01).within(400.0, 3000.0),
    t(Triangle, 540.0, 880.0, 0.2, 0.34).after(0.32).swell(0.03).within(400.0, 3600.0),
];
const SHAGGY: &[Layer] = &[
    t(Square, 98.0, 128.0, 1.3, 0.35).swell(0.2).trembling(5.0, 0.03).within(80.0, 750.0),
    t(Triangle, 98.0, 126.0, 1.3, 0.6).swell(0.22).trembling(5.0, 0.03).within(70.0, 520.0),
    n(150.0, 700.0, 1.1, 0.25).swell(0.25),
];
/// Hay between teeth, shears through wool, milk into a can, a tight knot.
pub const MUNCH: &[Layer] = &[n(900.0, 5200.0, 0.09, 0.7).swell(0.02), n(700.0, 4600.0, 0.1, 0.8).after(0.2).swell(0.02), n(800.0, 5000.0, 0.09, 0.6).after(0.41).swell(0.02)];
pub const SHEARS: &[Layer] = &[n(2500.0, 9000.0, 0.05, 0.8), t(Sine, 2900.0, 2700.0, 0.06, 0.12), n(2500.0, 9000.0, 0.05, 0.8).after(0.18), t(Sine, 3000.0, 2750.0, 0.06, 0.12).after(0.18), n(1200.0, 4000.0, 0.14, 0.5).after(0.26).swell(0.03)];
pub const MILKING: &[Layer] = &[n(1600.0, 7000.0, 0.16, 0.55).swell(0.03), t(Sine, 900.0, 1250.0, 0.14, 0.1), n(1400.0, 6000.0, 0.17, 0.55).after(0.3).swell(0.03), t(Sine, 980.0, 1380.0, 0.14, 0.1).after(0.3)];
pub const ROPE: &[Layer] = &[n(500.0, 2400.0, 0.12, 0.7).swell(0.03), t(Triangle, 150.0, 190.0, 0.1, 0.14).after(0.1).swell(0.03)];
/// A float hits the water, is pulled below, a line in the air, on the reel
/// and torn.
pub const PLOP: &[Layer] = &[t(Sine, 240.0, 620.0, 0.09, 0.5), n(600.0, 5000.0, 0.16, 0.5).swell(0.02), t(Sine, 380.0, 820.0, 0.06, 0.2).after(0.13)];
/// Breath that rises through water.
pub const BUBBLES: &[Layer] = &[t(Sine, 210.0, 520.0, 0.08, 0.35), t(Sine, 260.0, 640.0, 0.07, 0.3).after(0.11), t(Sine, 190.0, 480.0, 0.09, 0.35).after(0.2), t(Sine, 300.0, 760.0, 0.06, 0.25).after(0.33), t(Sine, 230.0, 600.0, 0.08, 0.28).after(0.42), n(250.0, 1200.0, 0.6, 0.12).swell(0.1)];
pub const BITE: &[Layer] = &[t(Sine, 520.0, 210.0, 0.1, 0.6), n(500.0, 3600.0, 0.2, 0.7).swell(0.03), t(Sine, 480.0, 190.0, 0.1, 0.6).after(0.24), n(500.0, 3600.0, 0.2, 0.6).after(0.24).swell(0.03)];
pub const CAST: &[Layer] = &[n(700.0, 3200.0, 0.28, 0.7).swell(0.14), n(2500.0, 8000.0, 0.5, 0.22).after(0.2).swell(0.05)];
/// One particle in a radiation counter, a turbine, and the horn of a plant.
pub const TICK: &[Layer] = &[n(2600.0, 11000.0, 0.004, 1.5), t(Triangle, 2100.0, 1500.0, 0.006, 0.4)];
pub const WHIRR: &[Layer] = &[t(Sine, 420.0, 428.0, 0.5, 0.16).swell(0.2), t(Sine, 843.0, 850.0, 0.5, 0.06).swell(0.2), n(900.0, 3000.0, 0.5, 0.14).swell(0.2)];
pub const HORN: &[Layer] = &[t(Triangle, 390.0, 390.0, 0.4, 0.5).swell(0.03).trembling(21.0, 0.3), t(Triangle, 310.0, 310.0, 0.4, 0.5).after(0.42).swell(0.03).trembling(21.0, 0.3)];
pub const RATCHET: &[Layer] = &[n(2200.0, 8000.0, 0.012, 0.6), t(Triangle, 1300.0, 900.0, 0.014, 0.2)];
pub const SNAP: &[Layer] = &[n(1500.0, 9000.0, 0.03, 1.4), t(Triangle, 900.0, 180.0, 0.12, 0.5)];

/// Acid on stone.
pub const FIZZ: &[Layer] = &[n(2600.0, 11000.0, 2.6, 0.45).swell(0.1), n(900.0, 3000.0, 2.2, 0.15).swell(0.2)];
/// A bow is drawn, and the string goes.
pub const DRAW: &[Layer] = &[n(400.0, 1800.0, 0.5, 0.18).swell(0.3), t(Triangle, 110.0, 165.0, 0.55, 0.12).swell(0.3).trembling(27.0, 0.2)];
pub const LOOSE: &[Layer] = &[t(Triangle, 210.0, 140.0, 0.16, 0.7), n(900.0, 5000.0, 0.05, 0.9), n(2200.0, 8000.0, 0.3, 0.25).after(0.03).swell(0.05)];
/// A short bark of alarm, and a grunt.
const DEER: &[Layer] = &[t(Square, 420.0, 250.0, 0.16, 0.4).swell(0.01).within(250.0, 1700.0), n(500.0, 2400.0, 0.13, 0.6).swell(0.01)];
const BOAR: &[Layer] = &[
    t(Square, 82.0, 64.0, 0.22, 0.6).swell(0.03).trembling(23.0, 0.25).within(60.0, 900.0),
    n(150.0, 1100.0, 0.2, 0.6).swell(0.03),
    t(Square, 90.0, 60.0, 0.3, 0.6).after(0.32).swell(0.04).trembling(21.0, 0.25).within(60.0, 900.0),
];

/// A long howl that rises, holds and falls.
const WOLF: &[Layer] = &[
    t(Triangle, 250.0, 430.0, 0.5, 0.5).swell(0.2).within(150.0, 1500.0),
    t(Triangle, 430.0, 415.0, 1.3, 0.55).after(0.42).swell(0.15).trembling(5.0, 0.12).within(150.0, 1600.0),
    t(Sine, 860.0, 830.0, 1.2, 0.12).after(0.45).swell(0.2).trembling(5.0, 0.15),
    t(Triangle, 415.0, 260.0, 0.9, 0.4).after(1.6).swell(0.1).within(150.0, 1300.0),
];

/// A dry hiss, like a brush over wood, and a click of fangs.
const SNAKE: &[Layer] = &[
    n(2200.0, 7600.0, 0.76, 0.66).swell(0.09),
    n(3600.0, 8900.0, 0.31, 0.35).after(0.32).swell(0.08),
];
const SCORPION: &[Layer] = &[
    n(800.0, 5200.0, 0.06, 0.58),
    n(900.0, 6100.0, 0.045, 0.45).after(0.09),
    n(750.0, 4800.0, 0.07, 0.51).after(0.24),
];

pub const SPIDER: &[Layer] = &[
    n(1700.0, 6800.0, 0.5, 0.55).swell(0.07),
    n(2400.0, 8200.0, 0.28, 0.4).after(0.42).swell(0.04),
    t(Square, 1900.0, 700.0, 0.02, 0.16).after(0.74).within(500.0, 4000.0),
];

/// Chirps at the edge of what can be heard.
const BAT: &[Layer] = &[
    t(Sine, 7900.0, 5200.0, 0.022, 0.2),
    t(Sine, 8300.0, 5400.0, 0.02, 0.18).after(0.07),
    t(Sine, 7600.0, 5000.0, 0.024, 0.16).after(0.15),
];
/// A drop into a lake, and on stone.
pub const DRIP: &[Layer] = &[t(Sine, 760.0, 1550.0, 0.06, 0.5), t(Sine, 1250.0, 2100.0, 0.05, 0.16).after(0.05), n(1800.0, 6000.0, 0.012, 0.25)];
pub const DRIP_ON_STONE: &[Layer] = &[n(1500.0, 7000.0, 0.014, 0.6), t(Sine, 1900.0, 1300.0, 0.02, 0.22)];

/// Something clear and hard is touched.
pub const CHIME: &[Layer] = &[t(Sine, 523.3, 523.3, 2.4, 0.42), t(Sine, 1444.0, 1444.0, 1.3, 0.14), t(Sine, 2826.0, 2826.0, 0.6, 0.07), t(Sine, 524.9, 524.9, 2.0, 0.16).swell(0.05), n(3500.0, 11000.0, 0.008, 0.25)];

/// A murmur of three syllables without words.
pub const VILLAGER: &[Layer] = &[
    t(Triangle, 190.0, 225.0, 0.13, 0.5).swell(0.03).within(150.0, 1400.0),
    t(Triangle, 230.0, 180.0, 0.11, 0.45).after(0.16).swell(0.03).within(150.0, 1700.0),
    t(Triangle, 175.0, 150.0, 0.2, 0.45).after(0.3).swell(0.04).within(130.0, 1100.0),
];

/// The voice of a creature, and what it says when hit.
pub fn voice(species: Species) -> &'static [Layer] {
    match species {
        Species::Woolly => WOOLLY,
        Species::Hopper => HOPPER,
        Species::Husk => HUSK,
        Species::Helper => HELPER,
        Species::Villager => VILLAGER,
        Species::Hen => HEN,
        Species::Shaggy => SHAGGY,
        Species::Deer => DEER,
        Species::Boar => BOAR,
        Species::Wolf => WOLF,
        Species::Spider => SPIDER,
        Species::Snake => SNAKE,
        Species::Scorpion => SCORPION,
        Species::Bat => BAT,
        // Nobody has ever heard them.
        Species::Olm | Species::Blindfish => &[],
    }
}

/// Endless noises and their places in the mixer.
pub const RAIN: (usize, Ambience) = (0, Ambience { band: (700.0, 7500.0), waves: (0.13, 0.25) });
pub const WIND: (usize, Ambience) = (1, Ambience { band: (90.0, 520.0), waves: (0.09, 0.75) });
pub const WATER: (usize, Ambience) = (2, Ambience { band: (240.0, 1500.0), waves: (0.31, 0.6) });
pub const DEEP: (usize, Ambience) = (3, Ambience { band: (35.0, 150.0), waves: (0.06, 0.6) });
/// Water along the hull, and wheels on the ground.
pub const HULL: (usize, Ambience) = (5, Ambience { band: (300.0, 2600.0), waves: (0.7, 0.45) });
pub const ROLL: (usize, Ambience) = (6, Ambience { band: (55.0, 420.0), waves: (2.3, 0.35) });
/// Steam that escapes from an engine under pressure.
pub const HISS: (usize, Ambience) = (7, Ambience { band: (2200.0, 9000.0), waves: (0.9, 0.3) });
pub const FIRE: (usize, Ambience) = (4, Ambience { band: (140.0, 900.0), waves: (1.7, 0.5) });
