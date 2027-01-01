// SPDX-License-Identifier: MIT
//! Test desktops only. Measure from the start of the first render attempt
//! through submission and ACKs, excluding idle time before that attempt.
#[derive(Default)]
pub(super) struct Frames {
    pending: Option<u32>,
    total: Samples,
    surfaces: Samples,
}

#[derive(Default)]
struct Samples {
    count: u32,
    under_four: u32,
    longest: u32,
    sum: u64,
}

impl Samples {
    fn add(&mut self, ms: u32) {
        self.count += 1;
        self.under_four += u32::from(ms < 4);
        self.longest = self.longest.max(ms);
        self.sum += u64::from(ms);
    }
}

impl Frames {
    pub(super) fn record(&mut self, start: u32, elapsed: u32, frame: Option<bool>, surface: bool) {
        match frame {
            None => {
                self.pending.get_or_insert(start);
            }
            Some(false) => {}
            Some(true) => {
                let ms = start.wrapping_add(elapsed).wrapping_sub(self.pending.take().unwrap_or(start));
                self.total.add(ms);
                if surface {
                    self.surfaces.add(ms);
                }
            }
        }
    }

    pub(super) fn report(&mut self) {
        for (name, batch) in [("all", &mut self.total), ("with_surface", &mut self.surfaces)] {
            if batch.count != 0 {
                anyos_std::println!(
                    "DESKTOP_TIME {} frames={} under4ms={} sum_ms={} longest_ms={}",
                    name, batch.count, batch.under_four, batch.sum, batch.longest
                );
                *batch = Samples::default();
            }
        }
    }
}

#[cfg(test)]
#[test]
fn count_only_published_frames_and_include_holds_across_reports() {
    let mut frames = Frames::default();
    frames.record(0, 3, Some(true), true);
    frames.record(10, 4, Some(true), false);
    frames.record(60, 1, Some(false), true);
    assert_eq!((frames.total.count, frames.total.under_four, frames.total.sum), (2, 1, 7));
    assert_eq!(frames.surfaces.count, 1);
    frames.record(u32::MAX - 199, 150, None, true);
    frames.report();
    frames.record(0, 1, None, false);
    frames.record(50, 3, Some(true), true);
    assert_eq!((frames.total.count, frames.total.longest, frames.surfaces.sum), (1, 253, 253));
}
