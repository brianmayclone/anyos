use crate::control::{prepare_render, Control, ControlBase, ControlKind};
use crate::{draw, motion};

// Legacy clients still set an explicit phase from 0..48.
const AUTO: u32 = u32::MAX;
const PROGRESS: u32 = 1 << 31;

pub struct Spinner {
    pub(crate) base: ControlBase,
    phase: u32,
}

impl Spinner {
    pub fn new(base: ControlBase) -> Self {
        Self { base, phase: 0 }
    }
}

impl Control for Spinner {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Spinner
    }

    fn advance_motion(&mut self, now: u32) -> motion::Step {
        if self.base.state != AUTO {
            return motion::Step::default();
        }
        let active = motion::enabled();
        let phase = if active { now % 960 * 1000 / 960 } else { 0 };
        let changed = self.phase != phase;
        self.phase = phase;
        motion::Step { active, changed }
    }

    fn render(&self, surface: &draw::Surface, ax: i32, ay: i32) {
        let b = &self.base;
        let ctx = prepare_render(b, ax, ay);
        let color = if b.color != 0 {
            b.color
        } else {
            crate::theme::colors().accent
        };
        let (start, sweep) = match b.state {
            AUTO => (self.phase, 690),
            n if n & PROGRESS != 0 => (0, (n & !PROGRESS).min(100) * 10),
            n => (
                if motion::enabled() {
                    n % 48 * 1000 / 48
                } else {
                    0
                },
                690,
            ),
        };
        let d = ctx.w.min(ctx.h).min(4096);
        if d < 8 {
            return;
        }
        let x = ctx.x + ((ctx.w - d) / 2) as i32;
        let y = ctx.y + ((ctx.h - d) / 2) as i32;
        let ring = Ring::new(d, start, sweep);
        for j in 0..d {
            for i in 0..d {
                let alpha = ring.alpha(i, j);
                if alpha != 0 {
                    draw::blend_at(
                        surface,
                        x + i as i32,
                        y + j as i32,
                        (color & 0xFFFFFF) | ((alpha * (color >> 24) / 255) << 24),
                    );
                }
            }
        }
    }
}

#[path = "ring.rs"]
mod ring;
use ring::Ring;
