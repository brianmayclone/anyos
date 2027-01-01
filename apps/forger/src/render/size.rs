//! How many points of the land are drawn for a window. What is missing comes
//! from the pictures before, while menus and letters keep every point.

/// Points that are enough for a sharp land, 2560 by 1440. More of them come
/// only if somebody asks, or a notebook at a large screen could not keep up.
const PLENTY: u32 = 2560 * 1440;
/// A small window of a fine screen may have this many.
const FEW: u32 = 1920 * 1080;
/// Rows of a screen that always gets the whole limit.
const LARGE: u32 = 2160;
/// Rows that are never given up by themselves.
const LEAST: u32 = 720;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// As much as the card can do, up to a limit.
    Auto,
    Full,
    ThreeQuarters,
    TwoThirds,
    Half,
}

/// A part of the width and of the height.
pub type Part = (u32, u32);

impl Detail {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Full, Self::ThreeQuarters, Self::TwoThirds, Self::Half];
    pub const KEYS: [&'static str; 5] = ["auto", "100", "75", "67", "50"];

    pub fn named(key: &str) -> Option<Self> {
        Self::KEYS.iter().position(|k| *k == key).map(|i| Self::ALL[i])
    }

    /// `slow` tells how often the card could not keep up, see `strain`.
    /// Menus are laid out for `canvas`, larger screens show each of its points
    /// several times. The land needs no more than that by itself either.
    pub fn part(self, window: [u32; 2], canvas: [u32; 2], slow: u8) -> Part {
        const PARTS: [Part; 5] = [(1, 1), (2, 3), (1, 2), (2, 5), (1, 3)];
        match self {
            Self::Full => (1, 1),
            Self::ThreeQuarters => (3, 4),
            Self::TwoThirds => (2, 3),
            Self::Half => (1, 2),
            Self::Auto => {
                let points = |p: &Part| scaled(window, *p).iter().product::<u32>();
                // A little more than the limit is no reason to go down.
                let enough = if window[1] >= LARGE { PLENTY } else { (canvas[0] * canvas[1]).clamp(FEW, PLENTY) };
                let first = PARTS.iter().position(|p| points(p) <= enough + enough / 8).unwrap_or(PARTS.len() - 1);
                let last = PARTS.iter().rposition(|p| p.0 * 2 >= p.1 || scaled(window, *p)[1] >= LEAST).unwrap_or(0);
                PARTS[(first + slow as usize).min(last.max(first))]
            }
        }
    }
}

pub fn scaled(window: [u32; 2], (n, of): Part) -> [u32; 2] {
    window.map(|v| ((v as u64 * n as u64 / of as u64) as u32).max(1))
}
