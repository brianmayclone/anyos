// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What happens on a slide during the show, click by click.

use alloc::vec::Vec;

use crate::change::step;
use crate::{Build, Part, Slide, Start};

/// One build with the time at which it begins, from the start of its click.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub build: Build,
    pub at: u32,
}

impl Cue {
    /// How far it is after this time. `None` before it begins.
    pub fn step(&self, passed: u32) -> Option<u32> {
        Some(step(passed.checked_sub(self.at)?, self.build.time))
    }
}

/// All builds of a slide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Script {
    /// What runs together after one click.
    pub clicks: Vec<Vec<Cue>>,
    /// The first ones do not wait for a click.
    pub by_itself: bool,
}

impl Script {
    /// Leaves out what cannot be played, so that nothing stays hidden for ever:
    /// shapes that are gone or lie in a group, and single paragraphs.
    pub fn new(slide: &Slide) -> Self {
        let mut script = Script::default();
        let (mut begin, mut end) = (0u32, 0u32);
        for build in &slide.builds {
            if build.paragraph.is_some() || !slide.shapes.iter().any(|s| s.id == build.shape && !s.hidden) {
                continue;
            }
            if script.clicks.is_empty() {
                script.by_itself = build.start != Start::Click;
            }
            if build.start == Start::Click || script.clicks.is_empty() {
                script.clicks.push(Vec::new());
                (begin, end) = (0, 0);
            } else if build.start == Start::After {
                begin = end;
            }
            let at = begin.saturating_add(build.delay);
            end = end.max(at.saturating_add(build.time));
            if let Some(click) = script.clicks.last_mut() {
                click.push(Cue { build: build.clone(), at });
            }
        }
        script
    }

    /// What lies over the picture of the slide while this click runs, from the back to
    /// the front. A shape that moves is alone, those between two of them are together.
    /// All shapes behind the first one that moves belong to the picture.
    pub fn piles(&self, slide: &Slide, click: usize) -> Vec<Vec<u32>> {
        let moves = |id: u32| self.clicks.get(click).is_some_and(|cues| cues.iter().any(|c| c.build.shape == id));
        let mut piles: Vec<Vec<u32>> = Vec::new();
        let mut still = false;
        for shape in slide.shapes.iter().filter(|s| !s.hidden) {
            if moves(shape.id) {
                piles.push(alloc::vec![shape.id]);
                still = false;
            } else if !piles.is_empty() && !self.hides(shape.id, click) {
                match piles.last_mut().filter(|_| still) {
                    Some(pile) => pile.push(shape.id),
                    None => piles.push(alloc::vec![shape.id]),
                }
                still = true;
            }
        }
        piles
    }

    /// Milliseconds until everything after this click is over.
    pub fn time(&self, click: usize) -> u32 {
        self.clicks.get(click).into_iter().flatten().map(|c| c.at.saturating_add(c.build.time)).max().unwrap_or(0)
    }

    /// The shape is not seen after so many clicks. Before its first build it is hidden
    /// if that one brings it.
    pub fn hides(&self, shape: u32, clicks: usize) -> bool {
        let own = |from: &[Vec<Cue>], part: fn(Part) -> bool| -> Vec<Part> {
            from.iter().flatten().filter(|c| c.build.shape == shape && part(c.build.part)).map(|c| c.build.part).collect()
        };
        let (done, rest) = self.clicks.split_at(clicks.min(self.clicks.len()));
        let moves = |part| part != Part::Stress;
        match own(done, moves).last() {
            Some(last) => *last == Part::Out,
            None => own(rest, moves).first() == Some(&Part::In),
        }
    }
}
