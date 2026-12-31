//! Progress of a task behind the text of a field, such as a page that loads
//! behind its address. The fill glides to every new value, never back, and
//! fades out when the task ends.

use crate::motion::{self, Step};

/// Values reach from 0 to this.
pub const FULL: u32 = 1000;
/// Finer steps than the values, or a slow glide would stop early.
const FINE: u32 = 256;
/// A glide covers most of its way in this time.
const GLIDE_MS: u32 = 260;
const FADE_MS: u32 = 320;
/// The strength of the accent colour behind the text.
const TINT: u32 = 72;
/// Width of the soft end.
const SOFT: u32 = 40;

#[derive(Default)]
pub struct FieldProgress {
    shown: u32,
    target: u32,
    /// 0 is hidden, 255 is shown.
    strength: u32,
    fading: bool,
    moving: bool,
    last: u32,
}

impl FieldProgress {
    /// A value starts or moves the fill, FULL lets it fade out once it is
    /// full, None lets it fade out where it is. Without `glide` the fill takes
    /// its new state at once, as when a field turns to another task. Returns
    /// whether something is to be painted.
    pub fn set(&mut self, value: Option<u32>, glide: bool) -> bool {
        let before = (self.target, self.strength, self.fading);
        match value.map(|value| value.min(FULL) * FINE) {
            None if self.strength == 0 => return false,
            // Full already, and on its way out.
            Some(value) if value == FULL * FINE && self.target == value && glide => return false,
            None => self.fading = true,
            Some(value) => {
                if self.strength == 0 || self.fading || !glide {
                    // A new task.
                    if value == FULL * FINE && self.strength == 0 {
                        return false;
                    }
                    self.shown = 0;
                    self.target = 0;
                    self.fading = false;
                    self.strength = 255;
                }
                self.target = self.target.max(value);
            }
        }
        if !glide {
            self.shown = self.target;
            if self.fading || self.target == FULL * FINE {
                *self = Self::default();
            }
        }
        before != (self.target, self.strength, self.fading) || !glide
    }

    pub fn advance(&mut self, now: u32) -> Step {
        let before = (self.shown, self.strength);
        // After a pause there is no frame to catch up with.
        let passed = if self.moving { now.wrapping_sub(self.last).min(100) } else { 16 };
        self.last = now;
        if !motion::enabled() {
            self.shown = self.target;
            if self.fading || self.shown == FULL * FINE {
                *self = Self::default();
            }
        } else if self.fading {
            self.strength = self.strength.saturating_sub((255 * passed).div_ceil(FADE_MS));
            if self.strength == 0 {
                *self = Self::default();
            }
        } else if self.strength != 0 {
            let rest = self.target - self.shown;
            self.shown += (rest * passed).div_ceil(GLIDE_MS).max(FINE).min(rest);
            self.fading = self.shown == FULL * FINE;
        }
        self.moving = self.strength != 0 && (self.fading || self.shown != self.target);
        Step { changed: before != (self.shown, self.strength), active: self.moving }
    }

    /// The filled part of a width, and the strength of the colour.
    pub fn fill(&self, width: u32) -> Option<(u32, u32)> {
        let filled = (width as u64 * self.shown as u64 / (FULL * FINE) as u64) as u32;
        (filled != 0 && self.strength != 0).then_some((filled, self.strength * TINT / 255))
    }

    /// Paint it into a rounded area. Its end is soft, unlike that of selected
    /// text, and the softness goes as it reaches the end of the area.
    pub fn draw(&self, surface: &crate::draw::Surface, area: (i32, i32, u32, u32), radius: u32, color: u32) {
        let (x, y, w, h) = area;
        let Some((filled, strength)) = self.fill(w) else { return };
        let band = crate::theme::scale(1).max(1);
        let bands = soft_bands(filled, w, band);
        let solid = filled - bands * band;
        let paint = |from: u32, width: u32, strength: u32| {
            crate::draw::fill_rounded_rect(
                &surface.with_clip(x + from as i32, y, width, h),
                x, y, w, h, radius, crate::theme::with_alpha(color, strength),
            );
        };
        paint(0, solid, strength);
        for i in 0..bands {
            paint(solid + i * band, band, strength * (bands - i) / (bands + 1));
        }
    }
}

fn soft_bands(filled: u32, width: u32, band: u32) -> u32 {
    filled.min(width - filled).div_euclid(band).min(SOFT)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames until nothing moves, with the widths that were painted.
    fn run(bar: &mut FieldProgress, now: &mut u32) -> alloc::vec::Vec<u32> {
        let mut widths = alloc::vec::Vec::new();
        loop {
            *now += 16;
            let step = bar.advance(*now);
            widths.push(bar.fill(1000).map_or(0, |(width, _)| width));
            assert!(widths.len() < 400, "never comes to rest");
            if !step.active {
                return widths;
            }
        }
    }

    #[test]
    fn glides_forward_rests_and_fades_when_full() {
        let (mut bar, mut now) = (FieldProgress::default(), 1000);
        assert!(bar.fill(1000).is_none());
        assert!(bar.set(Some(300), true));
        let widths = run(&mut bar, &mut now);
        assert!(widths.is_sorted() && widths.len() > 10 && *widths.last().unwrap() == 300);
        // An older, smaller value does not move it back.
        assert!(!bar.set(Some(100), true));
        now += 60_000;
        assert!(!bar.advance(now).active);
        assert!(bar.set(Some(FULL), true));
        let widths = run(&mut bar, &mut now);
        assert!(widths.contains(&1000));
        assert!(bar.fill(1000).is_none());
        assert!(!bar.set(None, true) && !bar.set(Some(FULL), true));
    }

    #[test]
    fn ends_where_it_is_and_starts_again_from_the_left() {
        let (mut bar, mut now) = (FieldProgress::default(), 0);
        bar.set(Some(700), true);
        run(&mut bar, &mut now);
        assert!(bar.set(None, true));
        let widths = run(&mut bar, &mut now);
        assert!(widths[..widths.len() - 1].iter().all(|width| *width == 700));
        assert!(bar.fill(1000).is_none());
        bar.set(Some(700), true);
        run(&mut bar, &mut now);
        bar.set(None, true);
        bar.advance(now + 16);
        bar.set(Some(50), true);
        assert_eq!(*run(&mut bar, &mut now).last().unwrap(), 50);
    }

    #[test]
    fn the_end_is_soft_and_closes_at_both_ends() {
        assert_eq!([0, 6, 200, 394, 400].map(|filled| soft_bands(filled, 400, 1)), [0, 6, 40, 6, 0]);
        assert_eq!(soft_bands(9, 400, 2), 4);
    }

    #[test]
    fn turns_to_another_task_at_once() {
        let mut bar = FieldProgress::default();
        bar.set(Some(700), false);
        assert_eq!(bar.fill(1000).unwrap().0, 700);
        bar.set(Some(200), false);
        assert_eq!(bar.fill(1000).unwrap().0, 200);
        assert!(!bar.advance(5).active);
        bar.set(None, false);
        assert!(bar.fill(1000).is_none());
    }
}
