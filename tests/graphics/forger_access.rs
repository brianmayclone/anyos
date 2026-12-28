//! Who gets into a server of Forger.
extern crate alloc;
#[path = "../../libs/libforger/src/net/access.rs"]
mod access;
use access::*;

const HOME: Ip = [203, 0, 113, 5];
const AWAY: Ip = [198, 51, 100, 9];

fn server(limits: Limits) -> Access {
    Access::new(limits, Vec::new())
}

#[test]
fn a_name_belongs_to_the_key_that_took_it() {
    let mut a = server(Limits::default());
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, 0), Ok(()));
    assert_eq!(a.enter(AWAY, [2; 32], "Runa", true, 1, 0), Err(No::Taken));
    assert_eq!(a.enter(AWAY, [2; 32], "RUNA", true, 1, 0), Err(No::Taken));
    assert_eq!(a.enter(AWAY, [2; 32], "Levin", true, 1, 0), Ok(()));
    // From anywhere, with the own key.
    assert_eq!(a.enter(AWAY, [1; 32], "Runa", true, 1, 0), Ok(()));
    assert_eq!(a.members.len(), 2);
    assert!(a.forget("runa"));
    assert_eq!(a.enter(AWAY, [2; 32], "Runa", true, 1, 0), Ok(()));
}

#[test]
fn guessing_takes_longer_and_longer() {
    let mut a = server(Limits { tries: 3, wait: 60, ..Limits::default() });
    let mut now = 0;
    let mut waits = Vec::new();
    for _ in 0..4 {
        for _ in 0..3 {
            assert_eq!(a.enter(HOME, [1; 32], "Runa", false, 0, now), Err(No::Password));
        }
        // Not even the right one counts now, so nobody learns it.
        assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, now), Err(No::Wait));
        assert_eq!(a.call(HOME, &[], now), Err(No::Wait));
        // Others are not held up.
        assert_eq!(a.call(AWAY, &[], now), Ok(()));
        let start = now;
        while a.call(HOME, &[], now) == Err(No::Wait) {
            now += 1;
        }
        waits.push(now - start);
    }
    assert_eq!(waits, [60, 120, 240, 480]);
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, now), Ok(()));
    assert_eq!(a.enter(HOME, [1; 32], "Runa", false, 0, now), Err(No::Password));
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, now), Ok(()));
}

#[test]
fn a_long_siege_does_not_overflow() {
    let mut a = server(Limits { tries: 1, wait: 3600, ..Limits::default() });
    let mut now = 0;
    for _ in 0..200 {
        assert_eq!(a.enter(HOME, [1; 32], "x", false, 0, now), Err(No::Password));
        now += 3600 * 1024 + 1;
    }
}

#[test]
fn there_is_room_for_so_many_and_no_more() {
    let mut a = server(Limits { players: 2, per_address: 3, ..Limits::default() });
    assert_eq!(a.call(HOME, &[HOME, HOME], 0), Ok(()));
    assert_eq!(a.call(HOME, &[HOME, HOME, HOME], 0), Err(No::TooMany));
    assert_eq!(a.call(HOME, &[AWAY; 6], 0), Err(No::Full));
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 1, 0), Ok(()));
    assert_eq!(a.enter(HOME, [2; 32], "Levin", true, 2, 0), Err(No::Full));
    // Whoever did not get in has no name here.
    assert_eq!(a.members.len(), 1);
}

#[test]
fn storms_of_calls_are_held_off() {
    let mut a = server(Limits { calls: 10, ..Limits::default() });
    let let_in = |a: &mut Access, now| (0..100).filter(|_| a.call(HOME, &[], now).is_ok()).count();
    assert_eq!(let_in(&mut a, 5), 10);
    assert_eq!(let_in(&mut a, 59), 0);
    assert_eq!(let_in(&mut a, 60), 10);
    // Many addresses do not fill the memory, and nobody gets out of waiting.
    let mut a = server(Limits { tries: 1, wait: 1000, ..Limits::default() });
    assert_eq!(a.enter(HOME, [1; 32], "x", false, 0, 0), Err(No::Password));
    for i in 0..6000u32 {
        let [_, x, y, z] = i.to_be_bytes();
        a.call([100, x, y, z], &[], 1).unwrap();
    }
    assert_eq!(a.call(HOME, &[], 2), Err(No::Wait));
}

#[test]
fn closed_doors_and_bans() {
    let mut a = server(Limits::default());
    a.enter(HOME, [1; 32], "Runa", true, 0, 0).unwrap();
    a.limits.newcomers = false;
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, 0), Ok(()));
    assert_eq!(a.enter(HOME, [2; 32], "Levin", true, 0, 0), Err(No::Closed));
    a.limits.newcomers = true;
    assert!(a.ban("runa", true));
    // Another name does not help, and the name cannot be freed.
    assert_eq!(a.enter(HOME, [1; 32], "Mara", true, 0, 0), Err(No::Banned));
    assert!(!a.forget("Runa"));
    assert!(a.ban("Runa", false));
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, 0), Ok(()));
    assert!(!a.ban("Nobody", true));
}

#[test]
fn nobody_comes_as_the_host() {
    let mut a = server(Limits::default());
    a.reserved = Some("Runa".into());
    assert_eq!(a.enter(AWAY, [2; 32], "runa", true, 1, 0), Err(No::Taken));
    assert!(a.members.is_empty());
}

#[test]
fn trust_belongs_to_a_key() {
    let mut a = server(Limits::default());
    assert!(!a.trust("Runa", true));
    assert_eq!(a.enter(HOME, [1; 32], "Runa", true, 0, 0), Ok(()));
    assert!(!a.trusts("Runa"));
    assert!(a.trust("runa", true) && a.trusts("Runa"));
    // Whoever is kept out has no say, and a freed name starts anew.
    assert!(a.ban("Runa", true) && !a.trusts("Runa"));
    assert!(a.ban("Runa", false) && a.trusts("Runa"));
    assert!(a.forget("Runa"));
    assert_eq!(a.enter(AWAY, [2; 32], "Runa", true, 0, 0), Ok(()));
    assert!(!a.trusts("Runa"));
    assert!(a.trust("Runa", true) && a.trust("Runa", false) && !a.trusts("Runa"));
}
