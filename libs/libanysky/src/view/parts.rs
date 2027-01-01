//! Parts of machines and people that move but keep their shape: gears, wheels,
//! heads. Each is built once and then only put where it is now, which takes
//! much less than building it again for every picture.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::shape::{Paint, Shape, FLOATS};
use crate::math::*;

/// What part it is, with all numbers its shape depends on.
pub type Name = [u32; 5];

/// Name, paint, surface, size of a pixel, size of the part and thrift.
type Key = (Name, [u32; 4], [u32; 4]);

struct Part {
    v: Vec<f32>,
    /// What the shape goes on with.
    paint: Paint,
    skin: f32,
}

/// So many numbers are kept, 24 MiB. Then it begins anew.
const MOST: usize = 6 << 20;

#[derive(Default)]
pub struct Parts {
    all: BTreeMap<Key, Part>,
    floats: usize,
}

/// The nearest of four steps to the next power of two, so that a part is not
/// built anew for every step of the camera.
fn step(x: f32) -> f32 {
    f32::from_bits((x.to_bits() + (1 << 20)) & !((1 << 21) - 1))
}

impl Shape {
    /// Do what `build` does, but only once for each name. It may use paint and
    /// surface as they are, and nothing else that is not in the name.
    /// `rolls`: it does not stay upright.
    pub fn part(&mut self, name: Name, rolls: bool, build: impl FnOnce(&mut Shape)) -> &mut Self {
        let m = self.m;
        let long: [f32; 3] = core::array::from_fn(|k| length([m[k * 4], m[k * 4 + 1], m[k * 4 + 2]]));
        let even = long.iter().all(|l| (l - long[0]).abs() < 0.01 * long[0]);
        let Some(mut parts) = (if even && !self.fine && self.dot > 0.0 { self.parts.take() } else { None }) else {
            build(self);
            return self;
        };
        let (dot, size) = (step(self.dot), (floor(long[0] * 64.0 + 0.5) / 64.0).max(1.0 / 64.0));
        let key = (name, self.paint.map(f32::to_bits), [self.skin, dot, size, self.thrift].map(f32::to_bits));
        if !parts.all.contains_key(&key) {
            let mut s = Shape { m: sized([size; 3]), paint: self.paint, skin: self.skin, dot, thrift: self.thrift, rolls, ..Shape::default() };
            build(&mut s);
            if parts.floats + s.v.len() > MOST {
                *parts = Parts::default();
            }
            parts.floats += s.v.len();
            parts.all.insert(key, Part { v: s.v, paint: s.paint, skin: s.skin });
        }
        if let Some(part) = parts.all.get(&key) {
            self.put(&part.v, size, long[0]);
            (self.paint, self.skin) = (part.paint, part.skin);
        }
        self.parts = Some(parts);
        self
    }

    /// Corners that were built with this size, moved to where the shape is.
    fn put(&mut self, corners: &[f32], size: f32, long: f32) {
        let (m, k, n) = (&self.m, 1.0 / size, 1.0 / long);
        self.v.reserve(corners.len());
        for v in corners.chunks_exact(FLOATS) {
            let mut c = [0.0; FLOATS];
            c.copy_from_slice(v);
            let (p, d) = (point(m, [v[0] * k, v[1] * k, v[2] * k]), direction(m, [v[3] * n, v[4] * n, v[5] * n]));
            c[..3].copy_from_slice(&p);
            c[3..6].copy_from_slice(&d);
            self.v.extend_from_slice(&c);
        }
    }
}
