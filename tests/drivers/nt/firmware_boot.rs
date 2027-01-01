// SPDX-License-Identifier: MIT
//! Host test of first-picture recovery across simulated boots.
//! rustc --edition 2021 --test tests/drivers/nt/firmware_boot.rs -o /tmp/firmware_boot
//! The kernel marker and shutdown are simulated. No hardware or system files are used.
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libwindrivers;

#[path = "../../../libs/libwindrivers/src/attempts.rs"]
pub mod attempts;
#[path = "../../../libs/libdevices/src/cards.rs"]
#[allow(dead_code)]
mod cards;
#[path = "../../../drivers/nt/wddm/desktop/handoff.rs"]
mod handoff;

use attempts::{Kept, State, Step};
use handoff::{Boot, Permit};

const SLOT: [u8; 3] = [0, 8, 0];
const CARD: [u16; 2] = [0x10de, 0x2b85];
const VERSION: [u8; 32] = [1; 32];
const DARK: &str = "/System/Drivers/nt.failed";
const ENDED: &str = "/System/Drivers/nt.ended";

// Only the file operations of libdevices::cards. Each test keeps its own
// persistent bytes. A successful fsync here does not test disk durability.
mod fs {
    use std::{cell::RefCell, collections::BTreeMap};
    thread_local! {
        static FILES: RefCell<BTreeMap<String, Vec<u8>>> = RefCell::default();
    }
    pub struct Entry {
        pub name: String,
    }
    pub fn read_dir(folder: &str) -> Result<impl Iterator<Item = Entry>, ()> {
        let entries = FILES.with_borrow(|files| {
            files
                .keys()
                .filter_map(|path| {
                    let (parent, name) = path.rsplit_once('/')?;
                    (parent == folder).then(|| Entry { name: name.into() })
                })
                .collect::<Vec<_>>()
        });
        Ok(entries.into_iter())
    }
    pub fn read_to_vec(path: &str) -> Result<Vec<u8>, ()> {
        FILES.with_borrow(|files| files.get(path).cloned().ok_or(()))
    }
    pub fn lstat(path: &str, _: &mut [u32; 7]) -> u32 {
        FILES.with_borrow(|files| {
            if files.contains_key(path) {
                0
            } else {
                u32::MAX
            }
        })
    }
    pub fn write_bytes(path: &str, bytes: &[u8]) -> Result<(), ()> {
        FILES.with_borrow_mut(|files| {
            files.insert(path.into(), bytes.to_vec());
        });
        Ok(())
    }
    pub fn mkdir(path: &str) {
        write_bytes(path, &[]).unwrap();
    }
    pub fn unlink(path: &str) {
        FILES.with_borrow_mut(|files| {
            files.remove(path);
        });
    }
    pub fn open(path: &str, _: u32) -> u32 {
        lstat(path, &mut [0; 7])
    }
    pub fn fsync(fd: i32) -> bool {
        fd == 0
    }
    pub fn close(_: u32) {}
    pub fn sync() {}
}

fn decide(version: &[u8; 32]) -> Step {
    attempts::next(attempts::rule(CARD), &cards::read(SLOT), CARD, version)
}

fn begin_driver() -> (Boot, attempts::Record) {
    assert!(cards::settle());
    let Step::Start(record) = decide(&VERSION) else {
        panic!("first boot refused")
    };
    assert!(cards::write(SLOT, &record));
    // Same serialized slot as desktop::record_dark, before the driver enters.
    fs::write_bytes(DARK, b"00-08-0").unwrap();
    let boot = Boot::new();
    assert!(boot.begin());
    let permit = Permit::new(Some(&boot));
    assert!(permit.before_entry(|| {
        assert!(boot.waiting() && permit.ready());
        permit.release(true);
    }));
    (boot, record)
}

#[test]
fn missing_picture_restarts_once_and_keeps_failed_version_off() {
    let (boot, _) = begin_driver();
    assert!(boot.finish());
    assert!(!boot.picture(), "late picture must not clear recovery");
    assert!(!boot.finish());
    // Even an orderly restart with nt.ended must not permit TryingAgain.
    fs::write_bytes(ENDED, b"").unwrap();
    let standard = Boot::new();
    assert!(cards::settle());
    assert_eq!(decide(&VERSION), Step::GivenUp);
    assert!(!standard.finish());
    assert!(fs::read_to_vec(DARK).is_err() && fs::read_to_vec(ENDED).is_err());
    assert_eq!(cards::unreported(), vec![SLOT]);
    cards::mark_reported();
    // A later boot neither repeats the warning nor retries the broken version.
    assert!(cards::settle());
    assert_eq!(decide(&VERSION), Step::GivenUp);
    assert!(cards::unreported().is_empty());
    assert!(matches!(decide(&[2; 32]), Step::Start(_)));
}

#[test]
fn first_picture_and_orderly_shutdown_keep_working_version() {
    let (boot, record) = begin_driver();
    assert!(boot.picture());
    fs::unlink(DARK);
    assert!(cards::write(SLOT, &record.passed()));
    assert!(!boot.finish());
    fs::write_bytes(ENDED, b"").unwrap();
    assert!(cards::settle());
    assert_eq!(cards::read(SLOT), Kept::Known(record.with(State::Good)));
    assert!(matches!(decide(&VERSION), Step::Start(_)));
    assert!(cards::unreported().is_empty());
}
