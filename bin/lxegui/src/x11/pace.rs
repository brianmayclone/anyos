// SPDX-License-Identifier: MIT
//! How fast a program draws. One line when its window closes names the pictures per second
//! and the longest time between two of them, which a mean would hide.
use super::{protocol, shm, Display};
use alloc::string::String;
use anyos_std::sys;
use protocol::{coord, id, word};

/// A window that draws less often for most of its time shows no motion.
const LEAST_PER_SECOND: u32 = 10;
const LEAST_MS: u32 = 3000;

#[derive(Default)]
pub(super) struct Pace {
    name: String,
    /// Times of the first and the last picture
    times: Option<(u32, u32)>,
    /// Those after the first one
    pictures: u32,
    longest: u32,
}

impl Pace {
    fn add(&mut self, now: u32) {
        let Some((_, last)) = &mut self.times else {
            self.times = Some((now, now));
            return;
        };
        self.longest = self.longest.max(now.wrapping_sub(*last));
        *last = now;
        self.pictures += 1;
    }

    /// Pictures in ten seconds, and the longest time between two in milliseconds
    fn result(&self) -> Option<(u32, u32)> {
        let (first, last) = self.times?;
        let ms = last.wrapping_sub(first);
        let rate = (u64::from(self.pictures) * 10_000 / u64::from(ms.max(1))) as u32;
        (ms >= LEAST_MS && rate >= LEAST_PER_SECOND * 10).then_some((rate, self.longest))
    }
}

impl Drop for Pace {
    fn drop(&mut self) {
        if let Some((rate, longest)) = self.result() {
            anyos_std::println!(
                "lxe gui: {}: {}.{} pictures per second, longest picture {} ms",
                self.name, rate / 10, rate % 10, longest
            );
        }
    }
}

/// The drawable that this request gives a whole picture, and the lower right corner that the
/// picture reaches there. Nothing for one that is sure to go on.
fn picture(b: &[u8]) -> Option<(u32, i32, i32)> {
    let end = |at: usize, size: u16| coord(b, at) + i32::from(size);
    match b[0] {
        72 if b.len() >= 24 => Some((id(b, 4), end(16, word(b, 12)), end(18, word(b, 14)))),
        shm::OPCODE if b[1] == shm::PUT && b.len() >= 40 => {
            Some((id(b, 4), end(24, word(b, 20)), end(26, word(b, 22))))
        }
        // PresentPixmap
        protocol::PRESENT if b[1] == 1 && b.len() >= 12 => Some((id(b, 4), i32::MAX, i32::MAX)),
        _ => None,
    }
}

impl Display {
    /// Large pictures come in strips, and the one with the last row ends them.
    pub(super) fn count_picture(&mut self, b: &[u8]) {
        let Some((xid, right, bottom)) = picture(b) else { return };
        let Ok(surface) = self.tree.get(xid) else { return };
        if right < surface.w as i32 || bottom < surface.h as i32 {
            return;
        }
        let Some(view) = self.views.get_mut(&xid) else { return };
        if view.changes.pace.name.is_empty() {
            // Not the title, which may be that of a private page.
            view.changes.pace.name = self.application.clone();
        }
        view.changes.pace.add(sys::uptime_ms());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(times: &[u32]) -> Option<(u32, u32)> {
        let mut pace = Pace::default();
        times.iter().for_each(|now| pace.add(*now));
        let result = pace.result();
        pace.times = None;
        result
    }

    #[test]
    fn the_longest_picture_is_not_hidden_by_the_mean() {
        let mut times: Vec<u32> = (0..400).map(|i| i * 10).collect();
        assert_eq!(drawn(&times), Some((1000, 10)));
        times.iter_mut().skip(200).for_each(|t| *t += 250);
        assert_eq!(drawn(&times), Some((941, 260)));
    }

    #[test]
    fn a_window_without_motion_says_nothing() {
        assert_eq!(drawn(&[]), None);
        assert_eq!(drawn(&[5]), None);
        assert_eq!(drawn(&[0, 2000, 4000, 9000]), None);
        assert_eq!(drawn(&(0..50).map(|i| i * 10).collect::<Vec<_>>()), None);
    }

    #[test]
    fn the_clock_may_start_again_from_zero() {
        let times: Vec<u32> = (0..400u32).map(|i| (u32::MAX - 1000).wrapping_add(i * 10)).collect();
        assert_eq!(drawn(&times), Some((1000, 10)));
    }
}
