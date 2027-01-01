// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Shapes that come and go on a slide of the show.

use alloc::vec::Vec;

use libslides::layer::Layer;
use libslides::play::Script;
use libslides::{change, Deck, Effect, Part};
use libtypeset::slides::Slides;

use crate::paint;

/// What runs after one click.
pub struct Running {
    click: usize,
    /// The slide as far as it lies behind everything that moves.
    ground: (usize, usize, Vec<u32>),
    /// What moves and what lies before it, from the back to the front. A pile of
    /// shapes that stay has the number of its first one.
    layers: Vec<(u32, Layer)>,
    pub picture: Vec<u32>,
    since: u32,
}

impl Running {
    /// `None` if there is nothing after this click.
    pub fn new(deck: &Deck, number: usize, script: &Script, click: usize, supply: &mut Slides, size: (usize, usize)) -> Option<Self> {
        script.clicks.get(click)?;
        let piles = script.piles(deck.slides.get(number)?, click);
        let above = |id: u32| piles.iter().any(|pile| pile.contains(&id));
        let ground = paint::fitted(deck, number, supply, size.0, size.1, false, &|id| above(id) || script.hides(id, click));
        let layers = piles.iter().filter_map(|pile| Some((*pile.first()?, paint::layer(deck, number, pile, supply, (ground.0, ground.1))?))).collect();
        // Drawing took its time, the movement has not begun yet.
        Some(Self { click, picture: ground.2.clone(), ground, layers, since: anyos_std::sys::uptime_ms() })
    }

    pub fn size(&self) -> (usize, usize) {
        (self.ground.0, self.ground.1)
    }

    /// Draws how it is now. Says whether it goes on.
    pub fn advance(&mut self, script: &Script) -> bool {
        let passed = anyos_std::sys::uptime_ms().wrapping_sub(self.since);
        let Some(cues) = script.clicks.get(self.click).filter(|_| passed < script.time(self.click)) else { return false };
        self.picture.copy_from_slice(&self.ground.2);
        for (id, layer) in &self.layers {
            // The last one that has begun counts.
            let now = cues.iter().filter(|c| c.build.shape == *id).filter_map(|c| Some((c, c.step(passed)?))).last();
            match now {
                Some((cue, step)) => layer.put(cue.build.effect, cue.build.part, step, &mut self.picture, self.ground.0),
                None if script.hides(*id, self.click) => {}
                None => layer.put(Effect::None, Part::In, change::WHOLE, &mut self.picture, self.ground.0),
            }
        }
        true
    }
}
