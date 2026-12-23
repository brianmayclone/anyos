//! Progress belongs to the window owner, not to the Dock slot or icon pixels.
use alloc::vec::Vec;
use anyos_std::dock::Progress;

#[derive(Default)]
pub struct Tasks(Vec<(u32, u32, Progress)>);

impl Tasks {
    pub fn visible(&self, owner: u32) -> Progress {
        self.0
            .iter()
            .rev()
            .find(|t| t.0 == owner)
            .map_or(Progress::Hidden, |t| t.2)
    }

    /// A group shows the first of its owners that has something to report.
    pub fn of(&self, item: &crate::types::DockItem) -> Progress {
        item.owners().map(|t| self.visible(t)).find(|p| *p != Progress::Hidden).unwrap_or(Progress::Hidden)
    }

    pub fn update(&mut self, owner: u32, task: u32, kind: u32, value: u32) -> bool {
        let Some(next) = Progress::from_parts(kind, value) else {
            return false;
        };
        if owner == 0 {
            return false;
        }
        let old = self.visible(owner);
        self.0.retain(|t| (t.0, t.1) != (owner, task));
        if next != Progress::Hidden {
            // Evict old jobs from a prolific producer before unrelated owners.
            if self.0.iter().filter(|t| t.0 == owner).count() >= 32 {
                if let Some(i) = self.0.iter().position(|t| t.0 == owner) {
                    self.0.remove(i);
                }
            }
            if self.0.len() >= 512 {
                self.0.remove(0);
            }
            self.0.push((owner, task, next));
        }
        old != self.visible(owner)
    }

    pub fn forget(&mut self, owner: u32) {
        self.0.retain(|t| t.0 != owner);
    }
}

/// Return offset and width inside the track. The busy segment bounces once
/// every 1.6 seconds using the system clock, independent of the frame rate.
pub fn segment(progress: Progress, width: u32, now: u32, hz: u32) -> (u32, u32) {
    if progress == Progress::Busy {
        let len = width.div_ceil(3);
        let phase = (u64::from(now) * 1000 / u64::from(hz.max(1)) % 1600) as u32;
        return ((width - len) * phase.abs_diff(800) / 800, len);
    }
    (0, (width * progress.parts().1 + 500) / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tasks_are_independent_and_clear_on_exit() {
        let mut tasks = Tasks::default();
        assert!(tasks.update(2, 0, 2, 400));
        assert!(tasks.update(2, 1, 1, 0));
        assert!(tasks.update(4, 1, 8, 200));
        assert!(!tasks.update(2, 1, 3, 0));
        assert!(!tasks.update(2, 1, 2, 1001));
        assert_eq!(tasks.visible(2), Progress::Busy);
        assert!(tasks.update(2, 1, 0, 0));
        assert_eq!(tasks.visible(2), Progress::Normal(400));
        tasks.forget(2);
        assert_eq!(tasks.visible(2), Progress::Hidden);
        assert_eq!(tasks.visible(4), Progress::Paused(200));
    }
    #[test]
    fn scaled_segment_stays_inside_track() {
        for width in 1..256 {
            assert_eq!(segment(Progress::Normal(0), width, 0, 100), (0, 0));
            assert_eq!(segment(Progress::Error(1000), width, 0, 100), (0, width));
            for now in [0, 50, 80, 110, 160, u32::MAX] {
                let (x, len) = segment(Progress::Busy, width, now, 100);
                assert!(x + len <= width && len > 0);
            }
        }
    }
}
