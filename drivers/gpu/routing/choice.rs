//! Which of two cards draws for a program that has not started to draw yet.
//!
//! The card with the screen keeps the desktop. Work of programs goes to the
//! faster card. A card that has failed, or that has no renderer, gets none.

use alloc::vec::Vec;

pub use libgpu_abi::adapter::{kind, Kind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub bdf: u16,
    pub vendor: u16,
    pub device: u16,
}

/// What the user wants for a program.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wish {
    /// The card that needs less power, which is the one inside the processor.
    Saving,
    /// The faster card.
    Performance,
    Card(Card),
}

impl Wish {
    /// The greatest kind comes first.
    fn order(self, kind: Kind) -> u8 {
        match self {
            Wish::Saving => Kind::Discrete as u8 - kind as u8,
            _ => kind as u8,
        }
    }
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
/// the one the user has chosen, then the faster one, or the other way round if the
/// user wants to save power. The greatest draws.
pub fn rank(card: Option<Card>, wish: Wish) -> (bool, bool, u8) {
    let wanted = if let Wish::Card(wanted) = wish { Some(wanted) } else { None };
    let model = |c: Card| wanted.is_some_and(|p| (p.vendor, p.device) == (c.vendor, c.device));
    (
        card.is_some() && card == wanted,
        card.is_some_and(model),
        wish.order(card.map_or(Kind::Other, |c| kind(c.bdf, c.vendor, c.device))),
    )
}

/// The cards in `/System/Drivers/nt.running` with the description of their Vulkan driver.
/// Among several, one without an address is left out: its service would see all cards.
pub fn listed(text: &str) -> Vec<(Option<Card>, &str)> {
    let (mut card, mut all) = (None, Vec::new());
    for line in text.lines() {
        if let Some(about) = line.strip_prefix("card=") {
            card = named(about);
        } else if let Some(path) = line.strip_prefix("vulkan=") {
            all.push((card, path.trim()));
        }
    }
    if all.len() > 1 {
        all.retain(|(card, _)| card.is_some());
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

/// Whether the second card draws. If the card that the user has chosen is gone or
/// has failed, the faster one draws until it is back.
pub fn second(display: Renderer, other: Renderer, wish: Wish, desktop: bool) -> bool {
    if !other.usable || !display.usable {
        return other.usable;
    }
    if desktop {
        return false;
    }
    if let Wish::Card(wanted) = wish {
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
    wish.order(other.kind()) > wish.order(display.kind())
}
