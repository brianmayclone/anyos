//! Paints the shadows anew whenever something was built or dug. That is much
//! work, so it is spread over several pictures. Until it is done the old
//! shadows stay.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;

use super::buildings;
use super::ground::{self, Land, TILE};
use super::light::SUN;
use super::models::Key;
use super::scene::{look_of, middle, quarter};
use super::shade::{self, Shade};
use super::shape::{Detail, Shape};
use crate::rules::island::SIDE;
use crate::rules::World;

pub(super) const TILES: usize = ((SIDE / TILE) * (SIDE / TILE)) as usize;
/// Pieces of ground and buildings for one picture.
const PIECES: usize = 6;
const HOUSES: usize = 16;

enum Step {
    Rest,
    /// Ground and lines that changed are shaped.
    Shapes,
    Ground(Shade, usize),
    Buildings(Shade, usize),
    Finish(Shade),
}

/// The finished pictures.
pub(super) struct Done {
    pub side: usize,
    pub page: Vec<u8>,
    /// Only without a graphics card.
    pub grey: Option<Vec<u8>>,
}

pub(super) struct Shading {
    /// Ground and lines of every tile, `None` if they have changed.
    casts: Vec<[Option<Shape>; 2]>,
    kinds: BTreeMap<Key, Shape>,
    /// Heights below all shadows, and the corners they were made from.
    base: Rc<Vec<u8>>,
    laid: Vec<[u8; 4]>,
    step: Step,
    /// Something changed since the last begin.
    due: bool,
    simple: bool,
}

impl Shading {
    pub fn new(simple: bool) -> Shading {
        Shading { casts: (0..TILES).map(|_| [None, None]).collect(), kinds: BTreeMap::new(), base: Rc::new(Vec::new()), laid: Vec::new(), step: Step::Rest, due: false, simple }
    }
    /// The ground of this tile has changed, or its `lines`.
    pub fn changed(&mut self, tile: usize, lines: bool) {
        self.casts[tile][usize::from(lines)] = None;
        self.due = true;
        // Those already painted would be the old ones, but the shapes may be needed still.
        if matches!(self.step, Step::Ground(..)) {
            self.step = Step::Shapes;
        }
    }

    /// One part of the work, or all of it. Returns new shadows when they are done.
    pub fn work(&mut self, world: &World, land: &Land, how: Detail, all: bool) -> Option<Done> {
        if all && self.due {
            self.step = Step::Rest;
        }
        loop {
            let done = self.part(world, land, how);
            if done.is_some() || !all || matches!(self.step, Step::Rest) {
                return done;
            }
        }
    }

    fn part(&mut self, world: &World, land: &Land, how: Detail) -> Option<Done> {
        self.step = match core::mem::replace(&mut self.step, Step::Rest) {
            Step::Rest if !self.due => Step::Rest,
            Step::Rest | Step::Shapes => {
                self.due = false;
                match (0..TILES * 2).find(|i| self.casts[i / 2][i % 2].is_none()) {
                    Some(i) => {
                        let wide = SIDE / TILE;
                        let at = [i as i32 / 2 % wide, i as i32 / 2 / wide];
                        self.casts[i / 2][i % 2] = Some(if i % 2 == 0 { ground::island(world, land, at, how) } else { ground::lines(world, at, how) });
                        Step::Shapes
                    }
                    None => {
                        shade::ground(world, self.simple, Rc::make_mut(&mut self.base), &mut self.laid);
                        Step::Ground(Shade::new(self.simple, self.base.clone(), SUN), 0)
                    }
                }
            }
            Step::Ground(mut shade, from) => {
                for shape in self.casts.iter().flatten().skip(from).take(PIECES).flatten() {
                    shade.cast(shape, [0.0; 3], [1.0, 0.0]);
                }
                if from + PIECES < TILES * 2 { Step::Ground(shade, from + PIECES) } else { Step::Buildings(shade, 0) }
            }
            Step::Buildings(mut shade, from) => {
                let mut count = 0;
                for (_, b) in world.all().skip(from).take(HOUSES) {
                    let key = (b.kind, b.level, look_of(b));
                    let model = self.kinds.entry(key).or_insert_with(|| buildings::model(key.0, key.1, key.2, Detail { fine: true, ..how }));
                    shade.cast(model, middle(world, b), quarter(b.turn));
                    shade.stand([b.x, b.y], b.size());
                    count += 1;
                }
                if count == HOUSES { Step::Buildings(shade, from + HOUSES) } else { Step::Finish(shade) }
            }
            Step::Finish(mut shade) => {
                if shade.finish() {
                    return Some(Done { side: shade.side, page: shade.page, grey: self.simple.then_some(shade.grey) });
                }
                Step::Finish(shade)
            }
        };
        None
    }
}
