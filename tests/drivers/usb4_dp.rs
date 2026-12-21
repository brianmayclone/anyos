// SPDX-License-Identifier: MIT
//! rustc --edition=2021 --test tests/drivers/usb4_dp.rs -o /tmp/usb4-dp-test
#[path = "../../drivers/usb4/dp.rs"]
mod dp;

use dp::{Entry, Error, Reservation, Route, Tunnel};
use std::cell::RefCell;

const ON: u32 = 1 << 31;
const PENDING: u32 = 1 << 28;
const OLD: [u32; 2] = [0x103, 0x402];

fn route() -> Route {
    Route {
        source: 2,
        downstream: 5,
        upstream: 3,
        sink: 7,
        video: 31,
        aux_out: 32,
        aux_in: 33,
        credits: [4, 5, 6, 7],
    }
}

fn path(route: u64, port: u8, offset: u16) -> Entry {
    Entry::Path {
        route,
        port,
        offset,
    }
}

fn entries() -> [Entry; 8] {
    [
        path(5, 3, 62),
        path(0, 2, 18),
        path(5, 3, 64),
        path(0, 2, 16),
        path(0, 5, 66),
        path(5, 7, 16),
        Entry::Adapter { route: 0, port: 2 },
        Entry::Adapter { route: 5, port: 7 },
    ]
}

struct Router {
    words: [[u32; 2]; 8],
    writes: Vec<(usize, [u32; 2])>,
    timeout_after: Option<usize>,
    draining: [u8; 6],
    stale: bool,
    ms: u64,
    stuck: bool,
    changed_on_drain: bool,
    quarantined: bool,
    active_pending: bool,
    ignore: Option<usize>,
}

impl Default for Router {
    fn default() -> Self {
        Self {
            words: [OLD; 8],
            writes: vec![],
            timeout_after: None,
            draining: [0; 6],
            stale: false,
            ms: 0,
            stuck: false,
            changed_on_drain: false,
            quarantined: false,
            active_pending: false,
            ignore: None,
        }
    }
}

struct Link<'a>(&'a RefCell<Router>);

impl Reservation for Link<'_> {
    fn millis(&self) -> u64 {
        self.0.borrow().ms
    }
    fn wait_one_ms(&mut self) {
        self.0.borrow_mut().ms += 1;
    }
    fn quarantine(&mut self) {
        self.0.borrow_mut().quarantined = true;
    }
    fn read(&mut self, entry: Entry) -> Result<[u32; 2], Error> {
        let mut r = self.0.borrow_mut();
        if r.stale {
            return Err(Error::Changed);
        }
        let i = entries().iter().position(|&e| e == entry).unwrap();
        let mut words = r.words[i];
        if i < 6 && r.active_pending && words[0] & ON != 0 {
            words[1] |= PENDING;
        }
        if i < 6 && r.draining[i] > 0 {
            if !r.stuck {
                r.draining[i] -= 1;
            }
            if r.changed_on_drain {
                words[0] ^= 0x20;
            }
            words[1] |= PENDING;
        }
        Ok(words)
    }

    fn write(&mut self, entry: Entry, words: [u32; 2]) -> Result<(), Error> {
        let mut r = self.0.borrow_mut();
        assert!(!r.stale, "wrote to a replacement router");
        let i = entries().iter().position(|&e| e == entry).unwrap();
        r.writes.push((i, words));
        if r.ignore == Some(i) {
            return Ok(());
        }
        if i < 6 {
            assert_eq!(r.draining[i], 0, "reused a draining path");
            if r.words[i][0] & ON != 0 && words[0] & ON == 0 {
                r.draining[i] = 2;
            }
        }
        r.words[i] = words;
        if r.timeout_after == Some(r.writes.len()) {
            return Err(Error::Io);
        }
        Ok(())
    }
}

#[test]
fn routes_video_and_aux_both_ways_then_drains_in_reverse() {
    let hw = RefCell::new(Router::default());
    let mut link = Link(&hw);
    let tunnel = Tunnel::activate(&mut link, route()).unwrap();
    {
        let r = hw.borrow();
        assert_eq!(
            r.writes.iter().map(|x| x.0).collect::<Vec<_>>(),
            (0..8).collect::<Vec<_>>()
        );
        for (i, (out, next, credits, flags)) in [
            (7, 9, 0, 0x101),
            (5, 31, 0, 0x101),
            (7, 8, 5, 0x01000201),
            (5, 32, 4, 0x03000201),
            (2, 8, 7, 0x01000201),
            (3, 33, 6, 0x03000201),
        ]
        .into_iter()
        .enumerate()
        {
            let [a, b] = r.words[i];
            assert_eq!(a >> 31, 1);
            assert_eq!((a >> 11) & 63, out);
            assert_eq!(a & 2047, next);
            assert_eq!((a >> 17) & 127, credits);
            assert_eq!(b, flags);
        }
        assert_eq!(r.words[6..], [[0xc0000103, 0x402]; 2]);
    }
    tunnel.disconnect().unwrap();
    let r = hw.borrow();
    assert_eq!(r.words, [OLD; 8]);
    let restored: Vec<_> = r
        .writes
        .iter()
        .filter(|x| x.1 == OLD)
        .map(|x| x.0)
        .collect();
    assert_eq!(restored, (0..8).rev().collect::<Vec<_>>());
}

#[test]
fn timeout_after_each_possible_write_restores_that_entry_too() {
    for n in 1..=8 {
        let hw = RefCell::new(Router {
            timeout_after: Some(n),
            ..Default::default()
        });
        assert_eq!(
            Tunnel::activate(&mut Link(&hw), route()).err(),
            Some(Error::Io)
        );
        assert_eq!(hw.into_inner().words, [OLD; 8], "write {n}");
    }
}

#[test]
fn unacknowledged_change_fails_verification_and_releases_previous_hops() {
    let hw = RefCell::new(Router {
        ignore: Some(5),
        ..Default::default()
    });
    assert_eq!(
        Tunnel::activate(&mut Link(&hw), route()).err(),
        Some(Error::Verify)
    );
    assert_eq!(hw.into_inner().words, [OLD; 8]);
}

#[test]
fn busy_paths_or_adapters_abort_before_writing() {
    for (i, words) in [
        (0, [ON, 0]),
        (4, [0, PENDING]),
        (6, [1 << 30, 0]),
        (7, [ON, 0]),
    ] {
        let hw = RefCell::new(Router::default());
        hw.borrow_mut().words[i] = words;
        assert_eq!(
            Tunnel::activate(&mut Link(&hw), route()).err(),
            Some(Error::Busy)
        );
        assert!(hw.borrow().writes.is_empty());
    }
}

#[test]
fn rejects_aliases_invalid_ids_and_invalid_credit_counts() {
    let hw = RefCell::new(Router::default());
    for bad in [
        Route {
            aux_out: 31,
            ..route()
        },
        Route {
            source: 5,
            ..route()
        },
        Route { sink: 3, ..route() },
        Route {
            video: 7,
            ..route()
        },
        Route {
            aux_in: 2048,
            ..route()
        },
        Route {
            credits: [1, 0, 1, 1],
            ..route()
        },
        Route {
            credits: [1, 1, 1, 128],
            ..route()
        },
    ] {
        assert_eq!(
            Tunnel::activate(&mut Link(&hw), bad).err(),
            Some(Error::Invalid)
        );
    }
    assert!(hw.borrow().writes.is_empty());
}

#[test]
fn unplug_or_reassignment_never_overwrites_a_new_owner() {
    for stale in [false, true] {
        let hw = RefCell::new(Router::default());
        let mut link = Link(&hw);
        let tunnel = Tunnel::activate(&mut link, route()).unwrap();
        if stale {
            hw.borrow_mut().stale = true;
        } else {
            hw.borrow_mut().words[7][1] ^= 0x1000;
        }
        assert_eq!(tunnel.disconnect(), Err(Error::Cleanup));
        assert_eq!(hw.borrow().writes.len(), 8);
    }
}

#[test]
fn dropping_a_live_tunnel_releases_it() {
    let hw = RefCell::new(Router::default());
    drop(Tunnel::activate(&mut Link(&hw), route()).unwrap());
    assert_eq!(hw.into_inner().words, [OLD; 8]);
}

#[test]
fn active_path_can_report_pending_during_verify_and_disconnect() {
    let hw = RefCell::new(Router {
        active_pending: true,
        ..Default::default()
    });
    let mut link = Link(&hw);
    Tunnel::activate(&mut link, route())
        .unwrap()
        .disconnect()
        .unwrap();
    let r = hw.borrow();
    assert_eq!(r.words, [OLD; 8]);
    assert!(r
        .writes
        .iter()
        .all(|(i, words)| *i >= 6 || words[1] & PENDING == 0));
}

#[test]
fn quarantine_timeout_and_replacement_during_drain() {
    for stuck in [false, true] {
        let hw = RefCell::new(Router {
            stuck,
            changed_on_drain: !stuck,
            ..Default::default()
        });
        let mut link = Link(&hw);
        let tunnel = Tunnel::activate(&mut link, route()).unwrap();
        assert_eq!(tunnel.disconnect(), Err(Error::Cleanup));
        let r = hw.borrow();
        assert!(r.quarantined);
        assert_eq!(r.ms, if stuck { 500 } else { 0 });
        assert_eq!(r.writes.len(), 11);
    }
}
