//! Each finish pairs the atlas tile used in reflections with the colour and
//! surface used by the living shader. Scope it to one mesh at a time.
use super::living::{Coat, Matter};
use super::movers::Movers;
use super::skin::{Ring, Stand};
use crate::{block::Id, math::V3, textures as tile};

#[derive(Clone, Copy)]
pub(super) struct Finish(Id, Coat);

const fn dye(id: Id, matter: Matter, tone: V3, long: f32) -> Finish {
    Finish(id, Coat { matter, tone, long })
}

pub(super) const SKIN: Finish = dye(tile::SKIN, Matter::Skin, [0.83, 0.58, 0.43], 0.);
pub(super) const EAR: Finish = dye(tile::FUR, Matter::Skin, [0.70, 0.39, 0.29], 0.);
pub(super) const MOUTH: Finish = dye(tile::DARK, Matter::Skin, [0.24, 0.08, 0.06], 0.);
pub(super) const HAIR: Finish = dye(tile::HAIR, Matter::Hair, [0.27, 0.15, 0.09], 0.014);
pub(super) const LOCK: Finish = dye(tile::FUR, Matter::Hair, [0.39, 0.24, 0.16], 0.014);
pub(super) const WHITE: Finish = dye(tile::WOOL, Matter::Eye, [0.96, 0.92, 0.85], 0.);
pub(super) const IRIS: Finish = dye(tile::HAIR, Matter::Eye, [0.33, 0.36, 0.19], 0.);
pub(super) const PUPIL: Finish = dye(tile::DARK, Matter::Eye, [0.07, 0.045, 0.03], 0.);
pub(super) const SHIRT: Finish = dye(tile::SHIRT, Matter::Cloth, [0.31, 0.49, 0.36], 0.);
pub(super) const TROUSERS: Finish = dye(tile::TROUSERS, Matter::Cloth, [0.19, 0.27, 0.36], 0.);
pub(super) const BUTTON: Finish = dye(tile::FUR, Matter::Cloth, [0.81, 0.59, 0.28], 0.);
pub(super) const LEATHER: Finish = dye(tile::HAIR, Matter::Cloth, [0.32, 0.18, 0.11], 0.);
pub(super) const SOLE: Finish = dye(tile::DARK, Matter::Cloth, [0.14, 0.09, 0.06], 0.);
pub(super) const ANTLER: Finish = dye(tile::HAIR, Matter::Cloth, [0.58, 0.44, 0.30], 0.);
pub(super) const HORN: Finish = dye(tile::DARK, Matter::Skin, [0.12, 0.08, 0.06], 0.);
pub(super) const FUR: Finish = dye(tile::FUR, Matter::Fur, [0.455, 0.365, 0.302], 0.009);
pub(super) const PALE: Finish = dye(tile::WOOL, Matter::Fur, [0.91, 0.82, 0.66], 0.013);
pub(super) const MANE: Finish = dye(tile::HAIR, Matter::Hair, [0.335, 0.257, 0.209], 0.032);

pub(super) const AMBER: Finish = dye(tile::HAIR, Matter::Eye, [0.37, 0.24, 0.13], 0.);

impl Movers {
    /// Blend the mane into short hair at both ends of a neck. The grain
    /// already carries distance along the tube in metres. Only adjust the
    /// fractional length, keeping the hair material uniform per triangle.
    pub(super) fn mane(&mut self, on: &Stand, rings: &[Ring], rough: f32) {
        let start = self.grains.list.len();
        self.model_tube(on, rings, MANE, rough);
        if on.hurt { return; }
        let length = rings.windows(2).map(|p| crate::math::length(crate::math::sub(p[1].0, p[0].0))).sum::<f32>() * on.size;
        let short = Coat { long: FUR.1.long, ..MANE.1 }.kind(1.0);
        for g in self.grains.list[start..].chunks_exact_mut(super::living::GRAIN) {
            let t = (g[7].min(length - g[7]) / (0.27 * on.size)).clamp(0.0, 1.0);
            let weight = t * t * (3.0 - 2.0 * t);
            g[3] = short + (g[3] - short) * weight;
            for (dst, base) in g[4..7].iter_mut().zip(FUR.1.tone) {
                *dst = base + (*dst - base) * weight;
            }
        }
    }

    pub(super) fn model_tube(&mut self, on: &Stand, rings: &[Ring], finish: Finish, rough: f32) {
        let saved = self.grains.coat.replace(finish.1);
        self.tube(on, rings, finish.0, rough);
        self.grains.coat = saved;
    }

    pub(super) fn model_bead(&mut self, on: &Stand, pos: V3, half: V3, finish: Finish) {
        let saved = self.grains.coat.replace(finish.1);
        self.bead(on, pos, half, finish.0);
        self.grains.coat = saved;
    }
}
