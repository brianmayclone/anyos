//! The settings file of a Forger server.
extern crate alloc;
#[path = "../../apps/forger/src/net"]
mod net {
    pub mod access;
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
    let all = vec![Member { name: "Runa vom Berg".into(), key: [1; 32], banned: false }, Member { name: "Levin".into(), key: [0xF0; 32], banned: true }];
    assert_eq!(members(&write_members(&all)), all);
    assert_eq!(members("nonsense\n12 - x\n\n"), []);
}
