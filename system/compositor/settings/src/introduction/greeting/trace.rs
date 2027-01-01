//! Turn the hand-drawn cubics into short line segments once, in writing order.
//! Distance and turning angle control the pace so that strokes flow
//! into each other even if the desktop misses a frame.

use super::letters::{Command, Word};
use alloc::vec::Vec;
use libpixel::pencil::Pencil;

pub const HEIGHT: u32 = 114;
const STEPS: usize = 24;
const SILVER: u32 = 0xfaf9f6;

struct Line {
    from: [f32; 3],
    to: [f32; 3],
    end: f32,
}

pub struct Trace {
    lines: Vec<Line>,
    next: usize,
    length: f32,
}

impl Trace {
    pub fn new(word: &Word, scale: f32) -> Option<Self> {
        let mut lines = Vec::new();
        let paths = word.letters.iter().chain(word.marks);
        let count = paths.clone().map(|(_, path)| path.len()).sum::<usize>();
        lines.try_reserve_exact(count.checked_mul(STEPS)?).ok()?;
        let mut length = 0.0;
        for &(offset, path) in paths {
            let mut tangent = None;
            let mut last = None;
            let point = |x: i16, y: i16| [(offset + x) as f32, y as f32];
            for command in path {
                match *command {
                    Command::Move(x, y) => {
                        let [x, y] = point(x, y);
                        last = Some([x, y, 1.15]);
                        tangent = None;
                        if !lines.is_empty() {
                            length += 12.0; // Lift the pencil between strokes.
                        }
                    }
                    Command::Curve(x1, y1, x2, y2, x3, y3) => {
                        let mut a = last?;
                        let start = a;
                        let p = point(x1, y1);
                        let q = point(x2, y2);
                        let end = point(x3, y3);
                        for k in 1..=STEPS {
                            let t = k as f32 / STEPS as f32;
                            let s = 1.0 - t;
                            let at = |i: usize| {
                                s * s * s * start[i]
                                    + 3.0 * s * t * (s * p[i] + t * q[i])
                                    + t * t * t * end[i]
                            };
                            let (x, y) = (at(0), at(1));
                            let (dx, dy) = ((x - a[0]).abs(), y - a[1]);
                            let distance = dx.max(dy.abs()) + 0.375 * dx.min(dy.abs());
                            // A firmer downstroke, less pressure when turning back up.
                            let radius = 2.15 + 0.85 * dy / distance.max(0.01);
                            let b = [x, y, 0.6 * a[2] + 0.4 * radius];
                            // Change of direction per unit length estimates curvature.
                            // Charge for turning, bounded at sharp reversals.
                            let direction =
                                [(x - a[0]) / distance.max(0.01), dy / distance.max(0.01)];
                            let [tx, ty] = tangent.unwrap_or(direction);
                            let turn = (direction[0] - tx).abs() + (direction[1] - ty).abs();
                            length += distance + (4.0 * turn).min(distance);
                            tangent = Some(direction);
                            lines.push(Line {
                                from: a.map(|v| v * scale),
                                to: b.map(|v| v * scale),
                                end: length,
                            });
                            a = b;
                        }
                        last = Some(a);
                    }
                }
            }
        }
        (!lines.is_empty()).then_some(Self {
            lines,
            next: 0,
            length,
        })
    }

    pub fn draw(&mut self, pixels: &mut [u32], width: u32, fraction: f32) -> Option<[u32; 4]> {
        let mut pencil = Pencil::new(pixels, width, SILVER)?;
        let limit = fraction * self.length;
        while let Some(line) = self.lines.get(self.next) {
            if line.end > limit {
                break;
            }
            pencil.line(line.from, line.to);
            self.next += 1;
        }
        pencil.damage()
    }
}
