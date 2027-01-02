//! Removing versions by age and number. Space that somebody needs is the task
//! of `space.rs`.
//!
//! The clock can be wrong, for example after the battery was empty. So only a
//! small part goes in each hour, and nothing for a while after a jump.
use super::{policy::Policy, *};

const HOUR: u64 = 3600;
/// After the start the clock may not be set yet.
const FIRST: u64 = 600;
/// A clock that differs by more than this has been set.
const JUMP: u64 = 300;
const LEAST: usize = 16;
const PART: usize = 64;

#[derive(Default)]
pub(super) struct Rounds {
    next: Option<u64>,
    /// Time of day and uptime of the last round
    pub(super) last: Option<(u64, u64)>,
}

impl ExFatFs {
    /// Part of the maintenance. `uptime` is in seconds.
    pub(crate) fn thin_versions(&mut self, uptime: u64) {
        if self.versions.records.is_none() || self.versions.busy {
            return;
        }
        let next = *self.versions.rounds.next.get_or_insert(uptime + FIRST);
        if uptime < next {
            return;
        }
        self.versions.rounds.next = Some(uptime + HOUR);
        let most = u64::from(self.cluster_count) / 10;
        for _ in 0..256 {
            match self.versions.index.oldest().filter(|_| self.versions.clusters() > most) {
                Some(id) => self.remove_version(id),
                None => break,
            }
        }
        let Some((now, _)) = timestamps::changed_now(false).mtime else { return };
        let now = u64::from(now);
        let last = self.versions.rounds.last.replace((now, uptime));
        let steady = last.is_none_or(|(then, up)| now.abs_diff(then + uptime.saturating_sub(up)) < JUMP);
        if !steady || self.versions.index.latest() > now + JUMP {
            return;
        }
        let mut old = self.versions.index.superfluous(now, Policy::default());
        old.sort_unstable();
        old.truncate((self.versions.index.len() / PART).max(LEAST));
        for (_, id) in old {
            self.remove_version(id);
        }
    }
}
