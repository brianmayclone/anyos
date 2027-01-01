// SPDX-License-Identifier: MIT
//! Test desktops only. Measure from the start of the first render attempt
//! through submission and ACKs, excluding idle time before that attempt.
#[derive(Default)]
pub(super) struct Frames {
    pending: Option<u32>,
    total: Samples,
    surfaces: Samples,
    gpu: u64,
    cpu: u64,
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
    pub(super) fn record(&mut self, start: u32, elapsed: u32, frame: Option<bool>, surface: Option<bool>) {
        match frame {
            None => {
                self.pending.get_or_insert(start);
            }
            Some(false) => {}
            Some(true) => {
                let ms = start.wrapping_add(elapsed).wrapping_sub(self.pending.take().unwrap_or(start));
                self.total.add(ms);
                match surface {
                    Some(true) => {
                        self.surfaces.add(ms);
                        self.gpu += 1;
                        if self.gpu == 1 { self.composition(); }
                    }
                    Some(false) => {
                        self.cpu += 1;
                        if self.cpu == 1 { self.composition(); }
                    }
                    None => {} // before the first switch
                }
            }
        }
    }

    fn composition(&self) {
        anyos_std::println!("DESKTOP_COMPOSE gpu={} cpu={}", self.gpu, self.cpu);
    }

    pub(super) fn report(&mut self) {
        if self.gpu + self.cpu > 0 { self.composition(); }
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
    frames.record(0, 3, Some(true), Some(true));
    frames.record(10, 4, Some(true), Some(false));
    frames.record(60, 1, Some(false), Some(true));
    assert_eq!((frames.total.count, frames.total.under_four, frames.total.sum), (2, 1, 7));
    assert_eq!(frames.surfaces.count, 1);
    frames.record(u32::MAX - 199, 150, None, Some(true));
    frames.report();
    frames.record(0, 1, None, Some(false));
    frames.record(50, 3, Some(true), Some(true));
    assert_eq!((frames.total.count, frames.total.longest, frames.surfaces.sum), (1, 253, 253));
}


#[cfg(test)]
#[test]
fn count_full_frames_after_switch_including_first_attempt_failure() {
    let mut frames = Frames::default();
    frames.record(0, 10, Some(true), None);
    frames.record(10, 5, Some(true), Some(false));
    frames.record(15, 2, None, Some(false));
    frames.record(17, 1, Some(false), Some(true));
    frames.report();
    frames.record(18, 8, Some(true), Some(true));
    assert_eq!((frames.gpu, frames.cpu), (1, 1));
}
