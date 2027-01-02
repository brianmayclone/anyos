// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Our own templates: themes with a master and seven layouts each.

mod looks;
mod parts;

use alloc::rc::Rc;

use crate::model::{Deck, LayoutId, Master, Slide};
use crate::whole::fresh;

/// Names in English. The program translates them.
pub const NAMES: [&str; 6] = ["Plain White", "Night", "Paper", "Vivid", "Horizon", "Blueprint"];

/// A presentation with its first slide.
pub fn deck(number: usize) -> Deck {
    let mut deck = Deck::default();
    deck.levels = parts::base();
    let master = master(number, &mut deck);
    deck.masters.push(Rc::new(master));
    let first = slide(&deck, LayoutId::default());
    deck.add(0, first);
    deck
}

/// The master of a template. Its bullets are added to the lists of the presentation.
pub fn master(number: usize, deck: &mut Deck) -> Master {
    let list = parts::bullets(deck);
    looks::master(number, list)
}

/// An empty slide with the placeholders of its layout.
pub fn slide(deck: &Deck, id: LayoutId) -> Slide {
    Slide { layout: id, shapes: deck.layout(id).map_or_else(Default::default, |l| fresh(l)), ..Default::default() }
}
