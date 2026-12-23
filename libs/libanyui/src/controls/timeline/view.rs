//! The shown part of a timeline. Knows nothing of drawing.
//! rustc --edition 2021 --test libs/libanyui/src/controls/timeline/view.rs
extern crate alloc;
use alloc::{format, string::String};

/// Nobody needs to see less than this many units.
const SMALLEST: u64 = 10;

/// Times are microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub length: u64,
    pub from: u64,
    pub to: u64,
}

impl View {
    pub fn new(length: u64) -> Self {
        let length = length.max(SMALLEST);
        Self { length, from: 0, to: length }
    }

    pub fn span(&self) -> u64 {
        self.to - self.from
    }

    /// Shows this part, or what comes closest.
    pub fn show(&mut self, from: u64, to: u64) {
        let span = to.saturating_sub(from).clamp(SMALLEST, self.length);
        self.from = from.min(self.length - span);
        self.to = self.from + span;
    }

    /// The time at `x` of `width` pixels.
    pub fn time(&self, x: i32, width: u32) -> u64 {
        let width = width.max(1);
        let x = x.clamp(0, width as i32) as u128;
        self.from + (self.span() as u128 * x / width as u128) as u64
    }

    /// The pixel of a time. May lie outside.
    pub fn x(&self, time: u64, width: u32) -> i32 {
        let distance = time as i128 - self.from as i128;
        (distance * width as i128 / self.span() as i128).clamp(-1_000_000, 1_000_000) as i32
    }

    /// Closer with positive `steps`. The time at `x` stays there.
    pub fn zoom(&mut self, steps: i32, x: i32, width: u32) {
        let fixed = self.time(x, width);
        let mut span = self.span();
        for _ in 0..steps.unsigned_abs().min(20) {
            // Small spans must change, too.
            span = if steps > 0 { span - span / 5 } else { span.saturating_add(span / 4 + 1) };
        }
        let span = span.clamp(SMALLEST, self.length);
        let before = (span as u128 * x.clamp(0, width as i32) as u128 / width.max(1) as u128) as u64;
        let from = fixed.saturating_sub(before);
        self.show(from, from + span);
    }

    pub fn pan(&mut self, pixels: i32, width: u32) {
        let distance = (self.span() as u128 * pixels.unsigned_abs() as u128 / width.max(1) as u128) as u64;
        let from = if pixels < 0 { self.from.saturating_sub(distance) } else { self.from + distance };
        self.show(from, from + self.span());
    }

    /// Distance of the marks of the axis, at least `least` pixels.
    pub fn step(&self, width: u32, least: u32) -> u64 {
        let wanted = self.span() as u128 * least as u128 / width.max(1) as u128;
        let mut step = 1u64;
        loop {
            for factor in [1, 2, 5] {
                if (step * factor) as u128 >= wanted {
                    return step * factor;
                }
            }
            step *= 10;
        }
    }
}

/// A mark of the axis. All marks of one step have the same unit.
pub fn mark(time: u64, step: u64) -> String {
    let (unit, name) = match step {
        0..=999 => (1, "µs"),
        1000..=999_999 => (1000, "ms"),
        _ => (1_000_000, "s"),
    };
    format!("{} {name}", time / unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_inside() {
        let mut v = View::new(1000);
        v.show(900, 1200);
        assert_eq!((v.from, v.to), (700, 1000));
        v.pan(-10_000, 100);
        assert_eq!((v.from, v.to), (0, 300));
        v.pan(i32::MAX, 100);
        assert_eq!((v.from, v.to), (700, 1000));
        v.show(500, 500);
        assert_eq!(v.span(), SMALLEST);
        v.zoom(-1000, 50, 100);
        assert!(v.span() > SMALLEST && v.to <= 1000);
        for _ in 0..10 {
            v.zoom(-20, 50, 100);
        }
        assert_eq!((v.from, v.to), (0, 1000));
        assert_eq!(View::new(0).span(), SMALLEST);
    }

    #[test]
    fn zoom_keeps_the_place() {
        let mut v = View::new(1_000_000);
        let before = v.time(250, 1000);
        for _ in 0..5 {
            v.zoom(2, 250, 1000);
        }
        assert!(v.time(250, 1000).abs_diff(before) < 10, "{before} {}", v.time(250, 1000));
        assert!((249..=250).contains(&v.x(before, 1000)));
        let mut huge = View::new(u64::MAX);
        huge.zoom(-3, 5, 10);
        assert_eq!(huge.to, u64::MAX);
    }

    #[test]
    fn axis() {
        let v = View::new(1_000_000);
        assert_eq!(v.step(1000, 70), 100_000);
        assert_eq!(v.step(100, 70), 1_000_000);
        assert_eq!(mark(200_000, 100_000), "200 ms");
        assert_eq!(mark(3_000_000, 1_000_000), "3 s");
        assert_eq!(mark(40, 20), "40 µs");
    }
}
