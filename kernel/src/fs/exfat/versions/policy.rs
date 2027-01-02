// SPDX-License-Identifier: MIT
//! Retention for one file history. All times and intervals are in seconds.
//! Update copies never enter this policy. The store must still protect open
//! versions and the bases of retained deltas before removing any candidate.

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

#[derive(Clone, Copy)]
pub(crate) struct Policy {
    pub(crate) interval: u64,
    pub(crate) hourly_after: u64,
    pub(crate) daily_after: u64,
    pub(crate) expire_after: u64,
    pub(crate) limit: u32,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            interval: 60,
            hourly_after: HOUR,
            daily_after: DAY,
            expire_after: 30 * DAY,
            limit: 100,
        }
    }
}

impl Policy {
    /// A clock correction cannot make a future timestamp look ancient.
    pub(crate) fn due(&self, now: u64, latest: Option<u64>) -> bool {
        self.limit != 0 && latest.is_none_or(|saved| now.saturating_sub(saved) >= self.interval)
    }
}

#[derive(PartialEq)]
enum Bucket {
    Hour(u64),
    Day(u64),
}

/// Visit one history in descending order of save time, newest sequence first
/// on ties. Use a single clock sample throughout. Fixed UTC buckets keep the
/// same representative across passes until it moves into the next age tier.
pub(crate) struct Thinning {
    now: u64,
    policy: Policy,
    last: Option<Bucket>,
}

impl Thinning {
    pub(crate) fn new(now: u64, policy: Policy) -> Self {
        Self {
            now,
            policy,
            last: None,
        }
    }

    /// False marks a removal candidate. Only retained entries use the limit.
    pub(crate) fn keep(&mut self, saved: u64) -> bool {
        let age = self.now.saturating_sub(saved);
        if self.policy.limit == 0 || age >= self.policy.expire_after {
            return false;
        }
        let bucket = if age >= self.policy.daily_after {
            Some(Bucket::Day(saved / DAY))
        } else if age >= self.policy.hourly_after {
            Some(Bucket::Hour(saved / HOUR))
        } else {
            None
        };
        if bucket.is_some() && self.last == bucket {
            return false;
        }
        self.last = bucket;
        self.policy.limit -= 1;
        true
    }
}
