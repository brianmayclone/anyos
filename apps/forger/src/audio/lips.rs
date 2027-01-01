//! What a mouth does while a recording is heard. It is read from the sound
//! itself, so it fits in every language.

use alloc::vec::Vec;

/// Pictures of the mouth in a second, and frames of 48 kHz for one.
const RATE: usize = 50;
const FRAMES: usize = 48_000 / RATE;

/// How a mouth looks: how far it is open, and how wide. Round for an O or U
/// is below zero, wide for an I or S above.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mouth {
    pub open: f32,
    pub wide: f32,
}

#[derive(Default)]
pub struct Lips {
    shapes: Vec<Mouth>,
    /// Of the part that is not complete yet: frames, energy of all, of what
    /// changes fast, and of the middle.
    part: (usize, f32, f32, f32),
    last: f32,
    low: f32,
    /// The loudest so far, others are measured by it.
    peak: f32,
}

impl Lips {
    /// Take in decoded sound, two channels after each other in turn.
    pub fn hear(&mut self, pcm: &[i16]) {
        for f in pcm.chunks_exact(2) {
            let v = (f[0] as f32 + f[1] as f32) / 65_536.0;
            // Below about 900 Hz lies an O, above an I and all that hisses.
            self.low += (v - self.low) * 0.11;
            let fast = v - self.last;
            self.last = v;
            let (n, all, high, low) = self.part;
            self.part = (n + 1, all + v * v, high + fast * fast, low + self.low * self.low);
            if n + 1 == FRAMES {
                self.close();
            }
        }
    }

    fn close(&mut self) {
        let (n, all, high, low) = core::mem::take(&mut self.part);
        let loud = all / n as f32;
        self.peak = (self.peak * 0.998).max(loud).max(1e-5);
        // The root of a root: soft sounds open the mouth too.
        let open = root(root(loud / self.peak));
        let open = ((open - 0.28) * 1.5).clamp(0.0, 1.0);
        let (hiss, deep) = (high / all.max(1e-9), low / all.max(1e-9));
        // What hisses is spoken with the teeth close to each other.
        let closed = (hiss * 2.2).clamp(0.0, 0.75);
        let wide = (hiss * 6.0 - 0.25 - (deep - 0.74) * 2.4).clamp(-1.0, 1.0) * open.min(0.5) * 2.0;
        let goal = Mouth { open: open * (1.0 - closed), wide };
        // Lips open faster than they close.
        let old = self.shapes.last().copied().unwrap_or_default();
        let k = if goal.open > old.open { 0.65 } else { 0.38 };
        self.shapes.push(Mouth { open: old.open + (goal.open - old.open) * k, wide: old.wide + (goal.wide - old.wide) * 0.35 });
    }

    /// The mouth after some milliseconds of the recording.
    pub fn at(&self, ms: u32) -> Mouth {
        let t = ms as f32 * RATE as f32 / 1000.0;
        let i = t as usize;
        let of = |i: usize| self.shapes.get(i).copied().unwrap_or_default();
        let (a, b, k) = (of(i), of(i + 1), t - i as f32);
        Mouth { open: a.open + (b.open - a.open) * k, wide: a.wide + (b.wide - a.wide) * k }
    }
}

fn root(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1FC0_0000);
    for _ in 0..2 {
        y = 0.5 * (y + x / y);
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, loud: f32, ms: usize) -> Vec<i16> {
        (0..48 * ms).flat_map(|i| { let v = ((i as f32 * hz * core::f32::consts::TAU / 48_000.0).sin() * loud * 32_000.0) as i16; [v, v] }).collect()
    }

    #[test]
    fn silence_closes_it_and_sounds_differ() {
        let mut l = Lips::default();
        l.hear(&tone(300.0, 0.6, 300));
        l.hear(&tone(300.0, 0.0, 300));
        l.hear(&tone(6000.0, 0.3, 300));
        let (o, rest, s) = (l.at(250), l.at(580), l.at(850));
        assert!(o.open > 0.7 && o.wide < -0.2, "{o:?}");
        assert!(rest.open < 0.05 && rest.wide.abs() < 0.05, "{rest:?}");
        assert!(s.wide > 0.4 && s.open < o.open * 0.6, "{s:?}");
        assert_eq!(l.at(90_000), Mouth::default());
    }

    #[test]
    fn pieces_make_no_difference() {
        let all = tone(440.0, 0.5, 200);
        let (mut a, mut b) = (Lips::default(), Lips::default());
        a.hear(&all);
        all.chunks(334).for_each(|c| b.hear(c));
        assert_eq!(a.shapes, b.shapes);
    }
}
