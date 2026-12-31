//! The ground of an island: a square of fields, most of them open sky.

use super::goods::Good;
use crate::math::{noise, sqrt};
use alloc::vec::Vec;

/// Fields along each side.
pub const SIDE: i32 = 64;
/// Platforms are laid in pieces of so many fields.
pub const PIECE: i32 = 4;
/// Right, down, left, up.
pub const AROUND: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Ground {
    #[default]
    Sky,
    Rock,
    Deck,
    /// A stream. Only roads, belts, track and lines cross it.
    Water,
}

/// What lies on a field that no building covers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Top {
    #[default]
    Free,
    Road,
    /// Carries to this side of AROUND.
    Belt(u8),
    /// Takes from its back, gives to the other three sides in turn.
    Splitter(u8),
    /// Leads to every neighbour with track.
    Rail,
    /// Track in a road.
    Crossing,
}

impl Top {
    pub fn road(self) -> bool {
        matches!(self, Top::Road | Top::Crossing)
    }
    pub fn rail(self) -> bool {
        matches!(self, Top::Rail | Top::Crossing)
    }
}

pub const PIPE: u8 = 1;
pub const CABLE: u8 = 2;

/// Something on a belt: what, since when, and whether it waits at the end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Item {
    pub good: Good,
    pub since: u64,
    pub stuck: bool,
    /// The side it came from, for the picture.
    pub from: u8,
}

#[derive(Clone, Copy, Default)]
pub struct Field {
    pub ground: Ground,
    pub top: Top,
    /// Pipes and cables run above roads and belts.
    pub above: u8,
    /// Height of what is level by itself, see `land`.
    pub level: u8,
    /// A platform on posts above rock, not above the sky.
    pub posts: bool,
    /// Water in a bed that was dug, and in the lake of a weir.
    pub dug: bool,
    pub pond: bool,
    /// Number of the building plus one.
    pub building: u16,
    /// Flat and hard after the steam roller was here.
    pub paved: bool,
    pub item: Option<Item>,
    /// Which way a splitter gives next.
    pub turn: u8,
}

pub fn inside(x: i32, y: i32) -> bool {
    (0..SIDE).contains(&x) && (0..SIDE).contains(&y)
}
pub fn index(x: i32, y: i32) -> usize {
    (y * SIDE + x) as usize
}
pub fn place(i: usize) -> [i32; 2] {
    [i as i32 % SIDE, i as i32 / SIDE]
}

/// The home island: round, with a frayed edge.
pub fn home(seed: u32) -> Vec<Field> {
    let mid = SIDE as f32 / 2.0;
    (0..(SIDE * SIDE) as usize)
        .map(|i| {
            let [x, y] = place(i);
            let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
            let far = sqrt(dx * dx * 0.8 + dy * dy * 1.15);
            let edge = 10.5 + 5.0 * noise(x as f32 * 0.22, y as f32 * 0.22, seed);
            Field { ground: if far < edge { Ground::Rock } else { Ground::Sky }, ..Field::default() }
        })
        .collect()
}
