//! The settings file of a Forger server.
extern crate alloc;
#[path = "../../libs/libforger/src/net"]
mod net {
    pub mod access;
    pub mod hosting;
    pub mod rules;
}
use net::access::Member;
use net::rules::*;

#[test]
fn what_was_written_reads_the_same() {
    let mut r = Rules::default();
    assert_eq!(Rules::read(&r.write()), Ok(r.clone()));
    r.title = "Runas Welt = schön # 1".into();
    r.internet = true;
    r.secret = Some(Secret { salt: [0xAB; 16], rounds: 210_000, kept: [7; 32] });
    r.limits.players = 20;
    r.limits.newcomers = false;
    r.greeting = "Willkommen!".into();
    assert_eq!(Rules::read(&r.write()), Ok(r.clone()));
    r.password = Some("ge heim = #1".into());
    let again = Rules::read(&r.write()).unwrap();
    assert_eq!(again.password, r.password);
    // Also from an editor of Windows.
    assert_eq!(Rules::read(&format!("\u{feff}{}", r.write().replace('\n', "\r\n"))).unwrap().password, r.password);
}

#[test]
fn nothing_wrong_is_passed_over() {
    let lines = |text: &str| Rules::read(text).unwrap_err().iter().map(|f| f.line).collect::<Vec<_>>();
    assert_eq!(lines("title = A\npasswort = x\n\nplayers = 0\nport 7\ninternet = maybe"), [2, 4, 5, 6]);
    assert_eq!(lines("players = 33\nplayers = 4\nday = 1\nsave = -3\nport = 70000"), [1, 2, 3, 4, 5]);
    assert_eq!(lines("password-hash = 1:2:3"), [1]);
    assert_eq!(lines(&format!("title = {}", "x".repeat(41))), [1]);
    assert_eq!(Rules::read(""), Ok(Rules::default()));
}

#[test]
fn the_internet_asks_for_a_password() {
    let asks = |text: &str| Rules::read(text).unwrap().unsafe_because().is_some();
    assert!(!asks(""));
    assert!(asks("internet = yes"));
    assert!(asks("internet = yes\npassword ="));
    assert!(!asks("internet = yes\npassword = x"));
    assert!(!asks("internet = yes\nopen = yes"));
}

#[test]
fn names_and_keys_are_kept() {
    let all = vec![Member { name: "Runa vom Berg".into(), key: [1; 32], banned: false, trusted: true }, Member { name: "Levin".into(), key: [0xF0; 32], banned: true, trusted: false },
        Member { name: "Ada".into(), key: [2; 32], banned: true, trusted: true }, Member { name: "Bo".into(), key: [3; 32], banned: false, trusted: false }];
    assert_eq!(members(&write_members(&all)), all);
    assert_eq!(members("nonsense\n12 - x\n\n"), []);
}

#[test]
fn a_game_from_the_menu_opens_only_as_it_was_set() {
    use net::hosting::{Plan, SIZES};
    let hash = |password: &str| Some(Secret { salt: [1; 16], rounds: 1, kept: [password.len() as u8; 32] });
    let fresh = Rules::default();
    let first = Plan::of(&fresh);
    assert_eq!((first.locked, first.internet, SIZES[first.size as usize]), (false, false, 8));
    // Only at home and without a password: that is allowed.
    let home = first.rules(&fresh, "Eikdal", hash).unwrap();
    assert_eq!((home.internet, home.secret.is_none(), home.unsafe_because()), (false, true, None));
    // On the internet never without one.
    let mut plan = Plan { internet: true, ..first };
    assert!(plan.rules(&fresh, "Eikdal", hash).is_err());
    plan.locked = true;
    assert!(plan.rules(&fresh, "Eikdal", hash).is_err());
    plan.password = "Eikdal1903".into();
    // If it cannot be hashed, the game stays closed.
    assert!(plan.rules(&fresh, "Eikdal", |_| None).is_err());
    plan.size = 4;
    let open = plan.rules(&fresh, "  A very long name of a world that never ends\n here  ", hash).unwrap();
    assert_eq!((open.internet, open.open, open.limits.players, open.password.is_none(), open.unsafe_because()), (true, false, 32, true, None));
    // It comes back from the disk, and the password itself is not on it.
    let text = open.write();
    assert!(!text.contains("Eikdal1903"));
    let kept = Rules::read(&text).unwrap();
    assert_eq!(kept, open);
    // The next time nothing has to be typed.
    let again = Plan::of(&kept);
    assert_eq!((again.locked, again.internet, again.size), (true, true, 4));
    assert_eq!(again.rules(&kept, "Eikdal", |_| None).unwrap().secret, open.secret);
    // Without a lock the old password is gone, too.
    let bare = Plan { locked: false, internet: false, ..again }.rules(&kept, "", hash).unwrap();
    assert_eq!((bare.secret, bare.title.as_str()), (None, "Forger"));
}
