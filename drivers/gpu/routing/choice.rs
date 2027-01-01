//! Which of two cards draws for a program that has not started to draw yet.
//!
//! The card with the screen keeps the desktop. Work of programs goes to the
//! faster card. A card that has failed, or that has no renderer, gets none.

use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    /// Shares the memory of the processor.
    Integrated,
    /// Of a virtual machine, or unknown.
    Other,
    /// Has memory of its own.
    Discrete,
}

/// Graphics inside AMD processors. They sit behind a bridge like a separate
/// card, so only the number tells them apart.
const AMD_INTEGRATED: [core::ops::RangeInclusive<u16>; 20] = [
    0x1304..=0x131d, // Kaveri
    0x13c0..=0x13c0, // Granite Ridge
    0x1506..=0x1506, // Mendocino
    0x150e..=0x150e, // Strix Point
    0x1586..=0x1586, // Strix Halo
    0x15bf..=0x15bf, // Phoenix
    0x15c8..=0x15c8, // Phoenix 2
    0x15d8..=0x15d8, // Picasso, Raven 2
    0x15dd..=0x15dd, // Raven
    0x15e7..=0x15e7, // Barcelo
    0x1114..=0x1114, // Krackan
    0x1636..=0x1636, // Renoir
    0x1638..=0x1638, // Cezanne
    0x163f..=0x163f, // Van Gogh
    0x164c..=0x164e, // Lucienne, Rembrandt, Raphael
    0x1681..=0x1681, // Rembrandt
    0x1900..=0x1901, // Hawk Point
    0x9830..=0x985f, // Kabini, Mullins
    0x9870..=0x9877, // Carrizo
    0x98e4..=0x98e4, // Stoney
];

/// Intel's own graphics are always on the first bus, its cards never.
pub fn kind(bdf: u16, vendor: u16, device: u16) -> Kind {
    match vendor {
        0x8086 if bdf >> 8 == 0 => Kind::Integrated,
        0x8086 | 0x10de => Kind::Discrete,
        0x1002 if bdf >> 8 == 0 || AMD_INTEGRATED.iter().any(|r| r.contains(&device)) => Kind::Integrated,
        0x1002 => Kind::Discrete,
        _ => Kind::Other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub bdf: u16,
    pub vendor: u16,
    pub device: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct Renderer {
    /// None: the driver does not know its card.
    pub card: Option<Card>,
    /// It has a renderer that has not failed.
    pub usable: bool,
}

impl Renderer {
    fn kind(&self) -> Kind {
        self.card.map_or(Kind::Other, |c| kind(c.bdf, c.vendor, c.device))
    }
}

/// Which cards with the driver of their maker come first for the work of programs:
/// the one the user has chosen, then the faster one. The greatest draws.
pub fn rank(card: Option<Card>, preferred: Option<Card>) -> (bool, bool, Kind) {
    let model = |c: Card| preferred.is_some_and(|p| (p.vendor, p.device) == (c.vendor, c.device));
    (
        card.is_some() && card == preferred,
        card.is_some_and(model),
        card.map_or(Kind::Other, |c| kind(c.bdf, c.vendor, c.device)),
    )
}

/// The cards in `/System/Drivers/nt.running` with the description of their Vulkan driver
pub fn listed(text: &str) -> Vec<(Option<Card>, &str)> {
    let (mut card, mut all) = (None, Vec::new());
    for line in text.lines() {
        if let Some(about) = line.strip_prefix("card=") {
            card = named(about);
        } else if let Some(path) = line.strip_prefix("vulkan=") {
            all.push((card, path.trim()));
        }
    }
    all
}
/// A card such as `01:00.0 10de:2b85`
fn named(text: &str) -> Option<Card> {
    let (place, model) = text.trim().split_once(' ')?;
    let (bus, rest) = place.split_once(':')?;
    let (slot, function) = rest.split_once('.')?;
    let (vendor, device) = model.split_once(':')?;
    let byte = |t| u8::from_str_radix(t, 16).ok();
    let word = |t| u16::from_str_radix(t, 16).ok();
    Some(Card { bdf: super::bdf(byte(bus)?, byte(slot)?, byte(function)?), vendor: word(vendor)?, device: word(device)? })
}

/// Whether the second card draws. `preferred` is the card the user has chosen
/// instead of the automatic choice. If it is gone or has failed, the automatic
/// choice applies until it is back.
pub fn second(display: Renderer, other: Renderer, preferred: Option<Card>, desktop: bool) -> bool {
    if !other.usable || !display.usable {
        return other.usable;
    }
    if desktop {
        return false;
    }
    if let Some(wanted) = preferred {
        // The address changes when a card moves to another slot. Two cards of
        // the same model are only told apart by it.
        let model = |r: &Renderer| r.card.is_some_and(|c| (c.vendor, c.device) == (wanted.vendor, wanted.device));
        let exact = |r: &Renderer| r.card == Some(wanted);
        if exact(&display) || exact(&other) {
            return exact(&other);
        }
        if model(&display) != model(&other) {
            return model(&other);
        }
    }
    other.kind() > display.kind()
}
