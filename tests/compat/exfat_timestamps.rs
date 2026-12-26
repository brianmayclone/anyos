//! rustc --edition=2021 --test tests/compat/exfat_timestamps.rs
#![allow(dead_code)]

#[path = "../../kernel/src/fs/exfat/timestamps.rs"]
mod exfat;
#[path = "../../kernel/src/fs/fat/datetime.rs"]
pub mod fat;
#[path = "../../kernel/src/fs/timestamps.rs"]
pub mod timestamps;
mod fs {
    pub use crate::{fat, timestamps};
}

mod time {
    pub fn wall_clock_unix_ns() -> u64 {
        1_700_000_003_129_999_999
    }
}

// The timestamp conversions share a module with FAT's wall clock reader.
mod drivers {
    pub mod rtc {
        pub struct Time {
            pub year: u16,
            pub month: u8,
            pub day: u8,
            pub hours: u8,
            pub minutes: u8,
            pub seconds: u8,
        }
        pub fn recent_time() -> Time {
            unreachable!()
        }
    }
}

use timestamps::{FileTimes, TimeUpdate};

#[test]
fn a_change_keeps_the_hundredths() {
    let mut entry = [0; 32];
    assert!(exfat::apply(&mut entry, exfat::changed_now(false)));
    let times = exfat::read(&entry);
    assert_eq!((times.atime, times.mtime, times.mtime_nsec), (0, 1_700_000_003, 120_000_000));
    assert!(exfat::apply(&mut entry, exfat::changed_now(true)));
    // exFAT has no field for the hundredths of the last access.
    assert_eq!(exfat::read(&entry).atime, 1_700_000_002);
}

#[test]
fn odd_seconds_and_fractional_precision() {
    let mut entry = [0x55; 32];
    let times = TimeUpdate {
        atime: Some(1_700_000_001),
        mtime: Some((1_700_000_003, 129_999_999)),
    };
    assert!(exfat::apply(&mut entry, times));
    assert_eq!(&entry[0..12], &[0x55; 12]);
    assert_eq!(&entry[20..25], &[0x55, 112, 0x55, 0x80, 0x80]);
    assert_eq!(&entry[25..], &[0x55; 7]);
    assert_eq!(
        exfat::read(&entry),
        FileTimes {
            atime: 1_700_000_000,
            mtime: 1_700_000_003,
            mtime_nsec: 120_000_000,
        }
    );
}

#[test]
fn entire_vfs_range_roundtrips_with_exfat_precision() {
    for s in [
        exfat::MIN_SECONDS,
        951782400,
        2147483648,
        2208988801,
        4107542400,
        u32::MAX,
    ] {
        let mut entry = [0; 32];
        assert!(exfat::apply(
            &mut entry,
            TimeUpdate {
                atime: Some(s),
                mtime: Some((s, 999_999_999)),
            }
        ));
        assert_eq!(
            exfat::read(&entry),
            FileTimes {
                atime: s & !1,
                mtime: s,
                mtime_nsec: 990_000_000,
            }
        );
    }
}

#[test]
fn omit_preserves_offset_and_subseconds() {
    let mut entry = [0; 32];
    let s = 1_700_000_000;
    assert!(exfat::apply(
        &mut entry,
        TimeUpdate {
            atime: Some(s),
            mtime: Some((s + 1, 20_000_000)),
        }
    ));
    entry[23] = 0xfc; // UTC-01:00
    entry[24] = 0x85; // UTC+01:15
    assert_eq!(
        exfat::read(&entry),
        FileTimes {
            atime: s - 4500,
            mtime: s + 3601,
            mtime_nsec: 20_000_000,
        }
    );
    let old = entry;
    assert!(exfat::apply(
        &mut entry,
        TimeUpdate {
            atime: Some(s + 2),
            mtime: None
        }
    ));
    assert_eq!(&entry[12..16], &old[12..16]);
    assert_eq!((entry[21], entry[23]), (old[21], old[23]));
    assert_eq!(exfat::read(&entry).atime, s + 2);
}

#[test]
fn invalid_update_leaves_both_fields_untouched() {
    for bad in [(u32::MAX, 1_000_000_000)] {
        let mut entry = [0xaa; 32];
        assert!(!exfat::apply(
            &mut entry,
            TimeUpdate {
                atime: Some(1_700_000_000),
                mtime: Some(bad)
            }
        ));
        assert_eq!(entry, [0xaa; 32]);
    }
}

#[test]
fn dates_before_1980_are_stored_as_the_first_date() {
    for early in [(0, 0), (exfat::MIN_SECONDS - 1, 0)] {
        let mut entry = [0; 32];
        assert!(exfat::apply(
            &mut entry,
            TimeUpdate {
                atime: None,
                mtime: Some(early)
            }
        ));
        assert_eq!(exfat::read(&entry).mtime, exfat::MIN_SECONDS);
    }
}

#[test]
fn malformed_or_unrepresentable_disk_fields_do_not_wrap() {
    let mut entry = [0; 32];
    for date in [0x0000u16, 0xfc48, 0xffff] {
        entry[14..16].copy_from_slice(&date.to_le_bytes());
        entry[21] = 199;
        assert_eq!(exfat::read(&entry), FileTimes::default());
    }
    entry[14..16].copy_from_slice(&0xfc47u16.to_le_bytes());
    entry[12..14].copy_from_slice(&0x33ffu16.to_le_bytes());
    assert_eq!(exfat::read(&entry), FileTimes::default());
}
