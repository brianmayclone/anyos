// SPDX-License-Identifier: MIT
//! Schedule link checks without holding up a receive that can finish first.

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refresh {
    Later,
    Drain,
    Now,
}

pub(super) fn schedule(last: u32, now: u32, hz: u64, pending: impl FnOnce() -> bool) -> Refresh {
    let elapsed = u64::from(now.wrapping_sub(last));
    let interval = hz / 2;
    if elapsed < interval {
        return Refresh::Later;
    }
    // A receiver may be NAKing until the link comes back. Never make
    // link detection depend on a packet arriving.
    if elapsed - interval < hz / 50 && pending() {
        return Refresh::Drain;
    }
    Refresh::Now
}

#[cfg(test)]
mod tests {
    use super::{schedule, Refresh::*};

    #[test]
    fn completion_allows_control_before_rearming() {
        assert_eq!(schedule(50, 549, 1000, || panic!()), Later);
        assert_eq!(schedule(50, 550, 1000, || true), Drain);
        assert_eq!(schedule(50, 551, 1000, || false), Now);
        assert_eq!(schedule(50, 550, 1000, || false), Now);
    }

    #[test]
    fn silent_endpoint_cannot_block_a_link_check() {
        let start = u32::MAX - 7;
        for hz in [100u32, 250, 1000] {
            let end = start.wrapping_add(hz / 2 + hz / 50);
            assert_eq!(schedule(start, end - 1, hz.into(), || true), Drain);
            assert_eq!(schedule(start, end, hz.into(), || panic!()), Now);
        }
    }
}
