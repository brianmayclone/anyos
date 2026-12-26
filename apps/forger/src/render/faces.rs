//! Heads and faces: everybody has their own hair, and the people of the
//! story are known from afar.

use super::flesh::Stand;
use super::movers::Movers;
use crate::block;
use crate::math::*;
use crate::textures::{DARK, HAIR, METAL, RED, SHIRT, SKIN, STRAW, WOOL};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hair {
    #[default]
    Short,
    /// Down to the shoulders.
    Long,
    Bun,
    Plait,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hat {
    #[default]
    None,
    /// The cap of an engine driver.
    Cap,
    /// A brim all around.
    Brim,
    /// For work in the sun.
    Straw,
    Scarf,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub hair: block::Id,
    pub cut: Hair,
    pub beard: bool,
    pub moustache: bool,
    pub glasses: bool,
    pub hat: Hat,
    /// Wears the hood of a suit, see `overall.rs`.
    pub covered: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { hair: HAIR, cut: Hair::Short, beard: false, moustache: false, glasses: false, hat: Hat::None, covered: false }
    }
}

/// Who of `village::NAMES` wears long hair.
const LONG: u32 = 1 << 0 | 1 << 2 | 1 << 4 | 1 << 6 | 1 << 8 | 1 << 10 | 1 << 12 | 1 << 14 | 1 << 16 | 1 << 18 | 1 << 20 | 1 << 22;

impl Look {
    /// By the number of a name in `village::NAMES`.
    pub fn of(name: u32) -> Self {
        let plain = Self::default();
        match name {
            // Mara, Jorin, Runa, Kasper and Levin.
            0 => Self { hair: WOOL, cut: Hair::Bun, hat: Hat::Scarf, ..plain },
            1 => Self { hair: block::CLAY, beard: true, hat: Hat::Cap, ..plain },
            4 => Self { hair: SHIRT + 2, cut: Hair::Plait, glasses: true, ..plain },
            7 => Self { hair: DARK, moustache: true, hat: Hat::Brim, ..plain },
            23 => Self { hair: WOOL, beard: true, ..plain },
            _ => {
                let n = name.wrapping_mul(0x9E37_79B9) >> 24;
                let hair = [HAIR, DARK, STRAW, HAIR, block::CLAY, WOOL][n as usize % 6];
                let hat = if n % 5 < 2 { Hat::Straw } else { Hat::None };
                if LONG >> (name & 31) & 1 == 1 {
                    Self { hair, hat, cut: [Hair::Long, Hair::Bun, Hair::Plait][n as usize / 6 % 3], ..plain }
                } else {
                    Self { hair, hat, beard: n / 6 % 3 == 0, moustache: n / 6 % 3 == 1, ..plain }
                }
            }
        }
    }
}

impl Movers {
    /// A head on a neck. `head` turns a place on it with its nod.
    pub(super) fn head(&mut self, on: &Stand, head: &dyn Fn(f32, f32, f32) -> V3, look: Look) {
        if look.covered {
            return;
        }
        self.tube(on, &[([0.0, 1.42, 0.0], 0.065, 0.065), (head(0.0, 0.08, 0.0), 0.06, 0.06)], SKIN, 0.0);
        self.tube(on, &[
            (head(0.0, 0.045, -0.02), 0.05, 0.055),
            (head(0.0, 0.085, -0.012), 0.092, 0.105),
            (head(0.0, 0.17, 0.0), 0.12, 0.132),
            (head(0.0, 0.25, 0.005), 0.115, 0.13),
            (head(0.0, 0.31, 0.01), 0.07, 0.085),
        ], SKIN, 0.0);
        self.tube(on, &[
            (head(0.0, 0.13, 0.055), 0.105, 0.09),
            (head(0.0, 0.22, 0.032), 0.129, 0.118),
            (head(0.0, 0.29, 0.012), 0.117, 0.132),
            (head(0.0, 0.345, 0.012), 0.05, 0.06),
        ], look.hair, 0.03);
        self.bead(on, head(0.0, 0.16, -0.138), [0.017, 0.026, 0.022], SKIN);
        if on.sides >= 8 {
            self.features(on, head, look);
        }
        match look.cut {
            Hair::Short => {}
            Hair::Long => self.tube(on, &[
                (head(0.0, 0.26, 0.05), 0.122, 0.1),
                (head(0.0, 0.12, 0.07), 0.128, 0.078),
                (head(0.0, -0.02, 0.08), 0.12, 0.06),
                (head(0.0, -0.09, 0.08), 0.09, 0.035),
            ], look.hair, 0.0),
            Hair::Bun => self.bead(on, head(0.0, 0.27, 0.155), [0.062, 0.058, 0.055], look.hair),
            Hair::Plait => {
                for i in 0..5 {
                    let y = 0.14 - i as f32 * 0.062;
                    let r = 0.038 - i as f32 * 0.004;
                    self.bead(on, head(0.0, y, 0.145), [r, 0.04, r], look.hair);
                }
                self.bead(on, head(0.0, -0.165, 0.145), [0.026, 0.012, 0.026], RED);
            }
        }
        match look.hat {
            Hat::None => {}
            Hat::Cap => {
                self.tube(on, &[(head(0.0, 0.272, 0.0), 0.132, 0.145), (head(0.0, 0.33, 0.0), 0.14, 0.152), (head(0.0, 0.365, 0.005), 0.12, 0.13), (head(0.0, 0.37, 0.005), 0.01, 0.01)], DARK, 0.0);
                self.bead(on, head(0.0, 0.272, -0.16), [0.09, 0.009, 0.055], DARK);
                self.bead(on, head(0.0, 0.312, -0.15), [0.02, 0.015, 0.006], block::GOLD_ORE);
            }
            Hat::Brim => {
                self.tube(on, &[(head(0.0, 0.274, 0.0), 0.215, 0.23), (head(0.0, 0.287, 0.0), 0.215, 0.23)], DARK, 0.0);
                self.tube(on, &[(head(0.0, 0.28, 0.0), 0.128, 0.142), (head(0.0, 0.4, 0.0), 0.112, 0.125), (head(0.0, 0.408, 0.0), 0.01, 0.01)], DARK, 0.0);
                self.tube(on, &[(head(0.0, 0.288, 0.0), 0.132, 0.146), (head(0.0, 0.315, 0.0), 0.129, 0.143)], RED, 0.0);
            }
            // The wide brim hangs a little.
            Hat::Straw => self.tube(on, &[(head(0.0, 0.265, 0.0), 0.29, 0.31), (head(0.0, 0.285, 0.0), 0.27, 0.29), (head(0.0, 0.3, 0.0), 0.135, 0.15), (head(0.0, 0.37, 0.0), 0.125, 0.14), (head(0.0, 0.415, 0.0), 0.07, 0.08)], STRAW, 0.0),
            Hat::Scarf => self.tube(on, &[([0.0, 1.405, 0.0], 0.11, 0.105), ([0.0, 1.45, 0.0], 0.115, 0.11), ([0.0, 1.49, 0.0], 0.088, 0.086)], RED, 0.0),
        }
    }

    /// Eyes, brows, ears, the mouth and what grows around it.
    fn features(&mut self, on: &Stand, head: &dyn Fn(f32, f32, f32) -> V3, look: Look) {
        self.bead(on, head(0.0, 0.112, -0.121), [0.028, 0.0045, 0.006], RED);
        for side in [-1.0f32, 1.0] {
            self.bead(on, head(0.045 * side, 0.195, -0.121), [0.019, 0.014, 0.012], block::SNOW);
            self.bead(on, head(0.045 * side, 0.195, -0.13), [0.009, 0.012, 0.008], DARK);
            self.tube(on, &[(head(0.022 * side, 0.228, -0.128), 0.006, 0.006), (head(0.07 * side, 0.226, -0.112), 0.005, 0.005)], look.hair, 0.0);
            self.bead(on, head(0.122 * side, 0.18, 0.01), [0.014, 0.032, 0.022], SKIN);
            if look.moustache {
                self.tube(on, &[(head(0.004 * side, 0.131, -0.139), 0.007, 0.008), (head(0.036 * side, 0.126, -0.128), 0.008, 0.008), (head(0.066 * side, 0.137, -0.107), 0.003, 0.003)], look.hair, 0.0);
            }
            if look.beard {
                // Along the jaw up to the ear.
                self.tube(on, &[(head(0.112 * side, 0.19, -0.025), 0.012, 0.03), (head(0.098 * side, 0.11, -0.045), 0.022, 0.042), (head(0.05 * side, 0.062, -0.088), 0.034, 0.034)], look.hair, 0.0);
            }
            if look.glasses {
                // Two rims, open in the middle.
                for (x, y, w, h) in [(0.0, 0.021, 0.024, 0.0028), (0.0, -0.021, 0.024, 0.0028), (0.024, 0.0, 0.0028, 0.021), (-0.024, 0.0, 0.0028, 0.021)] {
                    self.bead(on, head(0.045 * side + x, 0.195 + y, -0.143), [w, h, 0.003], METAL);
                }
                self.tube(on, &[(head(0.069 * side, 0.198, -0.14), 0.0025, 0.0025), (head(0.122 * side, 0.2, -0.01), 0.0025, 0.0025)], METAL, 0.0);
            }
        }
        if look.glasses {
            self.bead(on, head(0.0, 0.199, -0.15), [0.021, 0.0025, 0.0025], METAL);
        }
        if look.beard {
            self.bead(on, head(0.0, 0.058, -0.1), [0.058, 0.04, 0.036], look.hair);
        }
    }
}
