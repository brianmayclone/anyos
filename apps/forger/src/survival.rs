//! Gameplay state is advanced at a fixed simulation frequency. A long menu
//! pause or slow frame cannot cause arbitrarily large collision steps.
pub const STEP: f32 = 1.0 / 60.0;
pub const MAX_AIR: f32 = 12.0;

#[derive(Default)]
pub struct Clock {
    last_ms: Option<u32>,
    remainder: u32,
}

impl Clock {
    pub fn steps(&mut self, now: u32) -> u32 {
        let dt = self.last_ms.replace(now).map_or(0, |t| now.wrapping_sub(t));
        self.remainder += dt.min(150) * 60;
        let steps = self.remainder / 1000;
        self.remainder %= 1000;
        steps
    }
}

#[derive(Clone, Copy)]
pub struct Vitals {
    pub survival: bool,
    pub health: f32,
    pub air: f32,
    pub rescues: u32,
    pub recovering: f32,
    fall_start: Option<f32>,
}

impl Vitals {
    pub fn new(survival: bool) -> Self {
        Self {
            survival,
            health: 100.0,
            air: MAX_AIR,
            rescues: 0,
            recovering: 0.0,
            fall_start: None,
        }
    }

    pub fn step(&mut self, y: f32, grounded: bool, wet: bool, submerged: bool) -> bool {
        if !self.survival {
            return false;
        }
        self.recovering = (self.recovering - STEP).max(0.0);
        if submerged {
            self.air = (self.air - STEP).max(0.0);
            if self.air == 0.0 {
                self.health -= 12.0 * STEP;
            }
        } else {
            self.air = (self.air + STEP * 4.0).min(MAX_AIR);
        }
        if wet {
            self.fall_start = None;
        } else if grounded {
            if let Some(top) = self.fall_start.take() {
                let fall = (top - y - 3.5).max(0.0);
                if fall > 0.0 {
                    self.health -= fall * 8.0;
                    self.recovering = 5.0;
                }
            }
            if self.recovering == 0.0 {
                self.health = (self.health + 1.5 * STEP).min(100.0);
            }
        } else {
            self.fall_start = Some(self.fall_start.unwrap_or(y).max(y));
        }
        self.health <= 0.0 || y < -16.0
    }

    /// A night in a bed.
    pub fn rest(&mut self) {
        self.health = 100.0;
        self.recovering = 0.0;
    }

    pub fn rescue(&mut self) {
        let rescues = self.rescues.saturating_add(1);
        *self = Self::new(true);
        self.rescues = rescues;
        self.recovering = 4.0;
    }
}

/// Health a meal gives back.
pub fn food(id: u8) -> Option<f32> {
    match id {
        crate::block::EGG => Some(20.0),
        crate::block::MILK => Some(35.0),
        crate::block::FISH => Some(12.0),
        crate::block::GRILLED => Some(45.0),
        crate::block::MEAT => Some(8.0),
        crate::block::ROAST => Some(60.0),
        // To wash wounds with.
        crate::block::SOAP => Some(25.0),
        _ => None,
    }
}

pub fn overlaps_player(
    pos: (f32, f32, f32),
    width: f32,
    height: f32,
    cell: (i32, i32, i32),
) -> bool {
    let (x, y, z) = pos;
    let (bx, by, bz) = (cell.0 as f32, cell.1 as f32, cell.2 as f32);
    let r = width * 0.5;
    x + r > bx
        && x - r < bx + 1.0
        && z + r > bz
        && z - r < bz + 1.0
        && y + height > by
        && y < by + 1.0
}
