//! The way into a server of Forger, with honest, clumsy and hostile guests.
extern crate alloc;
#[path = "../.."]
mod net {
    #[path = "libs/libforger/src/net/access.rs"]
    pub mod access;
    #[path = "apps/forger/src/net/gate.rs"]
    pub mod gate;
    #[path = "libs/libforger/src/net/rules.rs"]
    pub mod rules;
}
use net::access::*;
use net::gate::*;
use net::rules::Secret;

const IP: Ip = [203, 0, 113, 5];
const SERVER: Key = [3; 32];
const RUNA: Key = [1; 32];

struct House {
    access: Access,
    secret: Option<Secret>,
    playing: usize,
}

fn house(password: &str) -> House {
    let secret = (!password.is_empty()).then(|| hash(password, [9; 16]));
    House { access: Access::new(Limits::default(), Vec::new()), secret, playing: 0 }
}

/// Talk until nobody has anything to say.
fn talk(h: &mut House, a: &mut Caller, k: &mut Keeper) -> (Result<Vec<u8>, Failed>, Passed) {
    let (mut to_guest, mut last) = (Vec::new(), Passed::Bytes(Vec::new()));
    loop {
        let up = std::mem::take(a.out());
        if !up.is_empty() {
            match k.receive(&up, "Runas Welt", h.secret.as_ref(), &mut h.access, h.playing, 100) {
                Passed::Bytes(b) if b.is_empty() => {}
                other => last = other,
            }
        }
        let down = std::mem::take(k.out());
        if !down.is_empty() {
            match a.receive(&down) {
                Ok(b) => to_guest.extend(b),
                Err(why) => return (Err(why), last),
            }
        }
        if a.out().is_empty() && k.out().is_empty() {
            return (Ok(to_guest), last);
        }
    }
}

fn come(h: &mut House, key: Key, name: &str, password: &str, expected: Option<Key>) -> (Result<Vec<u8>, Failed>, Passed) {
    let mut a = Caller::new(key, [7; 32], 35, name, password, expected);
    a.send(&mut b"hello".to_vec());
    talk(h, &mut a, &mut Keeper::new(IP, SERVER, [8; 32], 35))
}

#[test]
fn with_the_password_one_gets_in_and_the_game_goes_on() {
    let mut h = house("Eikdal 1903");
    let mut a = Caller::new(RUNA, [7; 32], 35, " Runa  vom\tBerg ", "Eikdal 1903", None);
    let mut k = Keeper::new(IP, SERVER, [8; 32], 35);
    let mut hello = b"hello".to_vec();
    a.send(&mut hello);
    assert!(hello.is_empty());
    let (got, passed) = talk(&mut h, &mut a, &mut k);
    assert_eq!(got, Ok(vec![]));
    // The words of the game came after the welcome.
    assert_eq!(passed, Passed::Bytes(b"hello".to_vec()));
    assert_eq!(k.name(), Some("Runa vom Berg"));
    assert_eq!(a.sign.as_ref().unwrap().title, "Runas Welt");
    assert!(a.inside);
    k.send(&mut b"world".to_vec());
    assert_eq!(talk(&mut h, &mut a, &mut k).0, Ok(b"world".to_vec()));
    assert_eq!(h.access.members[0].key, libnoise::public(&RUNA));
    assert!(!k.wait(1000.0));
}

#[test]
fn without_it_nobody_does() {
    let mut h = house("Eikdal 1903");
    assert_eq!(come(&mut h, RUNA, "Runa", "", None).0, Err(Failed::Password));
    let (got, passed) = come(&mut h, RUNA, "Runa", "eikdal", None);
    assert_eq!(got, Err(Failed::Refused("The password is wrong.".into())));
    assert_eq!(passed, Passed::Out("wrong password"));
    for _ in 0..4 {
        come(&mut h, RUNA, "Runa", "eikdal", None);
    }
    // The right one does not help any more, for now.
    assert_eq!(come(&mut h, RUNA, "Runa", "Eikdal 1903", None).1, Passed::Out("has to wait"));
    assert!(h.access.members.is_empty());
}

#[test]
fn a_false_server_learns_nothing() {
    let mut h = house("Eikdal 1903");
    let right = libnoise::public(&SERVER);
    assert!(come(&mut h, RUNA, "Runa", "Eikdal 1903", Some(right)).0.is_ok());
    let mut a = Caller::new(RUNA, [7; 32], 35, "Runa", "Eikdal 1903", Some(right));
    let mut k = Keeper::new(IP, [66; 32], [8; 32], 35);
    assert_eq!(talk(&mut h, &mut a, &mut k).0, Err(Failed::Changed));
    assert!(k.name().is_none());
}

#[test]
fn other_versions_and_other_programs_are_told_apart() {
    let mut h = house("");
    let mut a = Caller::new(RUNA, [7; 32], 36, "Runa", "", None);
    let mut k = Keeper::new(IP, SERVER, [8; 32], 35);
    // The server greets at once, so the guest sees who has to update.
    let greeting = std::mem::take(k.out());
    assert_eq!(a.receive(&greeting), Err(Failed::Version { older: true }));
    let mut old = Caller::new(RUNA, [7; 32], 34, "Runa", "", None);
    assert_eq!(old.receive(&greeting), Err(Failed::Version { older: false }));
    let mut web = Caller::new(RUNA, [7; 32], 35, "Runa", "", None);
    assert_eq!(web.receive(b"HTTP/1.1 400"), Err(Failed::Stranger));
    assert_eq!(k.receive(b"GET / HTTP/1.1\r\n\r\n", "", None, &mut h.access, 0, 0), Passed::Out("another version or no game"));
}

#[test]
fn names_do_not_deceive() {
    assert_eq!(tidy("Ru\u{202e}na\u{200b}\n<b>"), "Runa b");
    assert_eq!(tidy("  a   b  "), "a b");
    assert_eq!(tidy(&"ä".repeat(30)).len(), 20);
    let mut h = house("");
    assert_eq!(come(&mut h, RUNA, "\u{200b}", "", None).1, Passed::Out("no name"));
    assert!(come(&mut h, RUNA, "Runa", "", None).0.is_ok());
    assert_eq!(come(&mut h, [2; 32], "runa", "", None).1, Passed::Out("name of somebody else"));
}

#[test]
fn whoever_only_waits_has_to_go() {
    let mut k = Keeper::new(IP, SERVER, [8; 32], 35);
    assert!(!k.wait(11.0));
    assert!(k.wait(2.0));
}

#[test]
fn garbage_after_the_handshake_does_no_harm() {
    let mut seed = 5u32;
    for round in 0..2000 {
        let mut h = house("");
        let mut s = libnoise::stream::Stream::new(true, RUNA, [7; 32], b"FORG\x00A\x23\x00");
        let mut k = Keeper::new(IP, SERVER, [8; 32], 35);
        let bytes: Vec<u8> = (0..round % 90).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 & if round % 2 == 0 { 63 } else { 255 } }).collect();
        s.send(&bytes).unwrap();
        for _ in 0..4 {
            let up = std::mem::take(&mut s.out);
            k.receive(&up, "x", None, &mut h.access, 0, 0);
            if s.receive(&std::mem::take(k.out())).is_err() { break }
        }
    }
}

#[test]
fn invitations_carry_the_key() {
    let key = libnoise::public(&SERVER);
    let text = invite("spiel.example:25733", &key);
    assert_eq!(invited(&format!(" {text} ")), Some(("spiel.example:25733", Some(key))));
    assert_eq!(invited("10.0.0.7"), Some(("10.0.0.7", None)));
    assert_eq!(invited("10.0.0.7#12"), None);
}

#[test]
fn old_and_new_worlds_require_matching_versions_before_joining() {
    for (client, server) in [(42, 43), (43, 42)] {
        for split in 0..=8 {
            let mut h = house("");
            let mut a = Caller::new(RUNA, [7; 32], client, "Runa", "", None);
            let mut k = Keeper::new(IP, SERVER, [8; 32], server);
            let up = std::mem::take(a.out());
            let down = std::mem::take(k.out());
            let mut answer = Passed::Bytes(Vec::new());
            let mut reply = Ok(Vec::new());
            for part in [&up[..split], &up[split..]] {
                if !part.is_empty() {
                    answer = k.receive(part, "", None, &mut h.access, 0, 0);
                }
            }
            for part in [&down[..split], &down[split..]] {
                if !part.is_empty() {
                    reply = a.receive(part);
                }
            }
            assert_eq!(reply, Err(Failed::Version { older: server < client }));
            assert_eq!(answer, Passed::Out(if client < server {
                "older client, please update Forger on the client"
            } else {
                "newer client, please update Forger on the server"
            }));
            assert!(k.name().is_none() && !a.inside && a.out().is_empty());
        }
    }
}
