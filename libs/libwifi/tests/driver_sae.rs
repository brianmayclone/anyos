// SPDX-License-Identifier: MIT
//! SAE with a driver that only carries the frames, against a second station
//! of the same core in the place of the access point.
#![cfg(feature = "station")]
use libwifi::{
    station::{
        driver_sae::{Commit, DriverSae, Step},
        Capabilities, Error, Target,
    },
    wpa_core::{AuthFrameRx, EntropyError, Sae, SaeStatus, SaeUpdates},
    Beacon,
};

const STATION: [u8; 6] = [2, 0, 0, 0, 0, 1];
const AP: [u8; 6] = [2, 0, 0, 0, 0, 2];
const NAME: &[u8] = b"lab";
const RSN: [u8; 22] = [48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 8, 0xc0, 0];
/// The access point offers the newer method as well.
const RSNXE: [u8; 3] = [244, 1, 0x20];

type Source = Box<dyn FnMut(&mut [u8; 32]) -> Result<(), EntropyError>>;
fn source(mut seed: u8) -> Source {
    Box::new(move |out| {
        seed = seed.wrapping_add(1);
        out.iter_mut().enumerate().for_each(|(i, b)| *b = seed.wrapping_mul(31) ^ i as u8);
        out[0] = 0x11;
        Ok(())
    })
}
fn start(ies: &[u8], password: &[u8], pmf: bool) -> Result<DriverSae, Error> {
    let beacon = Beacon::parse(0x11, ies).unwrap();
    let radio = Capabilities { ccmp: true, pmf, ..Default::default() };
    let target = Target { station: STATION, peer: AP, ssid: NAME, beacon: &beacon, radio };
    DriverSae::start(target, password, &mut source(1))
}
fn access_point(password: &[u8]) -> Sae {
    Sae::new_looping(AP, STATION, NAME, password, &RSN, None, &mut source(77)).unwrap()
}
fn commit_body(c: &Commit) -> Vec<u8> {
    [&c.group.to_le_bytes()[..], &c.token, &c.scalar, &c.element].concat()
}
fn give(ap: &mut Sae, seq: u16, body: &[u8]) -> SaeUpdates {
    ap.handle_frame(STATION, AuthFrameRx { seq, status_code: 0, body })
}
/// As it arrives on air, with or without the header
fn on_air(header: bool, seq: u16, status: u16, body: &[u8]) -> Vec<u8> {
    let mut frame = Vec::new();
    if header {
        frame.extend([0xb0, 0, 0, 0]);
        frame.extend([STATION, AP, AP].concat());
        frame.extend([0, 0]);
    }
    for word in [3, seq, status] {
        frame.extend(word.to_le_bytes());
    }
    frame.extend(body);
    frame
}
fn frame_of(updates: &SaeUpdates, seq: u16) -> Vec<u8> {
    updates.frames().iter().find(|f| f.seq == seq).unwrap().body().to_vec()
}

#[test]
fn the_driver_carries_a_complete_exchange() {
    for header in [false, true] {
        let ies = [&[0, 3][..], NAME, &RSN, &RSNXE].concat();
        let mut station = start(&ies, b"test-only", true).unwrap();
        let mut ap = access_point(b"test-only");
        let commit = station.commit();
        assert_eq!((commit.group, commit.token.len()), (19, 0));
        assert_eq!((commit.scalar.len(), commit.element.len()), (32, 64));
        assert_eq!(station.commit(), commit, "asked again");
        let reply = give(&mut ap, 1, &commit_body(&commit));
        assert_eq!(station.receive(&on_air(header, 1, 0, b"")), Step::Wait);
        let step = station.receive(&on_air(header, 1, 0, &frame_of(&reply, 1)));
        let Step::Confirm { number, confirm } = step else { panic!("{step:?}") };
        assert_eq!(confirm.len(), 32);
        // A repeated confirm has a number of its own.
        let step = station.repeat_confirm();
        let Step::Confirm { number: next, confirm: again } = step else { panic!("{step:?}") };
        assert_eq!(next, number + 1);
        assert_ne!(confirm, again);
        let last = give(&mut ap, 2, &[&next.to_le_bytes()[..], &again].concat());
        assert_eq!(last.status, SaeStatus::Accepted);
        let confirm = frame_of(&reply, 2);
        assert_eq!(station.receive(&on_air(header, 2, 0, &confirm)), Step::Accepted);
        let mut keys = station.finish().unwrap();
        assert!(keys.protects_management());
        assert_eq!(keys.ies(), RSN);
        // Drivers build the element themselves.
        let with = |caps: &[u8]| {
            let mut e = [&RSN[..20], caps].concat();
            e[1] = e.len() as u8 - 2;
            e
        };
        for good in [&[0x80, 0][..], &[0xbc, 0], &[0xc0, 0, 0, 0], &[0xc0, 0, 0, 0, 0, 15, 172, 6]] {
            assert_eq!(keys.adopt(&with(good)), Ok(()));
            assert_eq!(keys.ies(), with(good));
        }
        for bad in [&[0, 0][..], &[0x40, 0], &[0xc2, 0], &[0xc0, 0, 0, 0, 0, 15, 172, 11], &[0xc0]] {
            assert!(keys.adopt(&with(bad)).is_err(), "{bad:?}");
        }
        let mut other = with(&[0xc0, 0]);
        other[19] = 2;
        assert!(keys.adopt(&other).is_err(), "another way to sign in");
    }
}

#[test]
fn a_token_repeats_the_commit() {
    let ies = [&[0, 3][..], NAME, &RSN].concat();
    let mut station = start(&ies, b"test-only", true).unwrap();
    let first = station.commit();
    let token = [&19u16.to_le_bytes()[..], &[0x5a; 32]].concat();
    let step = station.receive(&on_air(false, 1, 76, &token));
    let expected = Commit { token: vec![0x5a; 32], ..first };
    assert_eq!(step, Step::Commit(expected.clone()));
    assert_eq!(station.commit(), expected);
}

#[test]
fn a_refusal_names_the_password_only_when_it_is_to_blame() {
    let ies = [&[0, 3][..], NAME, &RSN].concat();
    for (sequence, status, password) in [(2, 15, true), (2, 1, false), (1, 77, false)] {
        let mut station = start(&ies, b"test-only", true).unwrap();
        let mut ap = access_point(b"something-else");
        if sequence == 2 {
            let reply = give(&mut ap, 1, &commit_body(&station.commit()));
            let step = station.receive(&on_air(false, 1, 0, &frame_of(&reply, 1)));
            let Step::Confirm { number, confirm } = step else { panic!("{step:?}") };
            let last = give(&mut ap, 2, &[&number.to_le_bytes()[..], &confirm].concat());
            assert_ne!(last.status, SaeStatus::Accepted);
            // Its proof is worth nothing here either.
            let step = station.receive(&on_air(false, 2, 0, &frame_of(&reply, 2)));
            assert_ne!(step, Step::Accepted);
        }
        assert_eq!(station.receive(&on_air(false, sequence, status, b"")), Step::Rejected { password });
        assert!(station.finish().is_err());
    }
}

#[test]
fn foreign_frames_and_weak_drivers_do_not_get_in() {
    let ies = [&[0, 3][..], NAME, &RSN].concat();
    assert!(matches!(start(&ies, b"test-only", false), Err(Error::Unsupported)));
    let mut station = start(&ies, b"test-only", true).unwrap();
    for frame in [&[][..], &[3, 0], &[3, 0, 1, 0, 0], &[0xb0; 40], &[0, 0, 2, 0, 0, 0], &[0x80; 60]] {
        assert_eq!(station.receive(frame), Step::Wait);
    }
    assert!(station.finish().is_err(), "nothing proved yet");
}
