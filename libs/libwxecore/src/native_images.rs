//! Native images of .NET Framework that installations have ordered. As the
//! scheduled task of Windows does, the system runner has them made later.
#[cfg(not(feature = "host"))]
use crate::config::WxeConfig;
#[cfg(not(feature = "host"))]
use crate::rootfs::path_exists;
#[cfg(not(feature = "host"))]
use alloc::{format, string::String};
#[cfg(not(feature = "host"))]
use anyos_std::fs;

/// REG_DWORD 1. The generator sets it with an order and clears it at the end.
#[cfg(not(feature = "host"))]
const PENDING: [u8; 8] = [4, 0, 0, 0, 1, 0, 0, 0];
/// Checks without a new order before the work begins, two minutes in all.
const QUIET: u32 = 8;
/// Checks after a failure before the work is tried again, one hour in all.
const PAUSE: u32 = 240;
/// More attempts after failures with the same orders.
const RETRIES: u32 = 2;

/// Native path of the program that has the images made.
#[cfg(not(feature = "host"))]
pub fn program(config: &WxeConfig) -> String {
    format!("{}/nativeimages.exe", config.system32())
}

/// Number of registered programs and libraries if some of them wait. Only
/// the 64-bit generator is asked. The one for 32 bits cannot reach its workers
/// yet, and it would strike its orders off the list.
#[cfg(not(feature = "host"))]
pub fn ordered(config: &WxeConfig) -> Option<u32> {
    let drive = &config.drive_c;
    let roots = format!("{drive}/Windows/WXERegistry/800000026/KSOFTWARE/KMicrosoft/K~002ENETFramework/Kv2~002E0~002E50727/KNGenService/KRoots");
    let waiting = path_exists(&format!("{drive}/Windows/Microsoft.NET/Framework64/v4.0.30319/ngen.exe"))
        && fs::read_to_vec(&format!("{roots}/VWorkPending")).is_ok_and(|value| value == PENDING);
    waiting.then(|| match fs::readdir_long(&roots, &mut []) {
        u32::MAX => 0,
        count => count,
    })
}

/// Waits until an installation has placed its last order. The same orders are
/// not carried out twice. If the generator fails, for example because the disk
/// is full, it gets a few more chances, but a library that cannot be compiled
/// must not keep the computer busy forever.
#[derive(Default)]
pub struct Patience {
    count: Option<u32>,
    checks: u32,
    tried: Option<u32>,
    pause: u32,
    failures: u32,
}

impl Patience {
    pub fn due(&mut self, count: Option<u32>) -> bool {
        if count.is_none() {
            self.tried = None;
        }
        if count != self.count {
            self.count = count;
            self.checks = 0;
            self.pause = 0;
            self.failures = 0;
        }
        if self.pause > 0 {
            self.pause -= 1;
            return false;
        }
        if count.is_none() || count == self.tried {
            return false;
        }
        self.checks += 1;
        if self.checks <= QUIET {
            return false;
        }
        self.tried = count;
        true
    }

    /// The generator ended with an error.
    pub fn failed(&mut self) {
        if self.failures < RETRIES {
            self.failures += 1;
            self.pause = PAUSE;
            self.checks = 0;
            self.tried = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_waits_for_the_last_order_and_is_tried_once() {
        let mut wait = Patience::default();
        assert!(!wait.due(None));
        for _ in 0..QUIET {
            assert!(!wait.due(Some(3)));
        }
        // Another order starts the time again.
        for _ in 0..QUIET {
            assert!(!wait.due(Some(4)));
        }
        assert!(wait.due(Some(4)));
        for _ in 0..100 {
            assert!(!wait.due(Some(4)));
        }
        // New orders, or the same number after everything was done, count again.
        assert_eq!((0..=QUIET).filter(|_| wait.due(Some(5))).count(), 1);
        assert!(!wait.due(None));
        assert_eq!((0..=QUIET).filter(|_| wait.due(Some(5))).count(), 1);
    }

    #[test]
    fn failures_are_tried_again_after_a_pause_and_not_forever() {
        let mut wait = Patience::default();
        let first = |wait: &mut Patience| (1..2000).find(|_| wait.due(Some(3)));
        assert_eq!(first(&mut wait), Some(QUIET + 1));
        for _ in 0..RETRIES {
            wait.failed();
            assert_eq!(first(&mut wait), Some(PAUSE + QUIET + 1));
        }
        wait.failed();
        assert_eq!(first(&mut wait), None);
        // New orders do not wait for the pause of the old ones.
        assert_eq!((1..2000).find(|_| wait.due(Some(4))), Some(QUIET + 1));
        wait.failed();
        assert_eq!((1..2000).find(|_| wait.due(Some(5))), Some(QUIET + 1));
    }
}
