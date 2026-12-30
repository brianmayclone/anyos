//! Names of accounts and the password hint: rustc --test --edition=2021 tests/account_name.rs
extern crate alloc;
#[path = "../libs/libuserdirs/src/account_name.rs"]
mod account_name;
use account_name::*;

const FREE: fn(&str) -> bool = |_| false;

#[test]
fn suggestions() {
    for (first, last, name) in [
        ("Jörg", "Müßig", "joerg.muessig"),
        ("Anna Maria", "von der Heide", "annamaria.vonderheide"),
        ("José", "Núñez-Łuka", "jose.nunezluka"),
        ("ÄNNE", "", "aenne"),
        ("", "Sørensen", "soerensen"),
        ("3D", "Druck", "d.druck"),
        ("Наташа", "", ""),
        ("李", "Wei", "wei"),
        ("", "", ""),
    ] {
        assert_eq!(suggest(first, last, FREE), name, "{first} {last}");
    }
}

#[test]
fn taken_and_reserved() {
    assert_eq!(suggest("Root", "", FREE), "root2");
    assert_eq!(suggest("Eva", "Li", |n| n == "eva.li" || n == "eva.li2"), "eva.li3");
    assert_eq!(suggest("Eva", "Li", |_| true), "");
    // Windows takes these for devices, whatever follows the first dot.
    for bad in ["con", "con.meier", "PRN", "aux", "nul.x", "com1", "lpt9.a"] {
        assert!(reserved(bad), "{bad}");
    }
    assert!(!reserved("connie") && !reserved("com10") && !reserved("com0") && !reserved("eva.con"));
    assert_eq!(suggest("Con", "Meier", FREE), "conmeier");
    assert_eq!(suggest("Con", "", FREE), "con2");
    assert_eq!(suggest("Com", "", |n| n == "com"), "com10");
    assert!(reserved("Shared") && reserved("LXE-admin") && !reserved("eva"));
}

#[test]
fn every_suggestion_is_valid() {
    let long = "abcdefghijklmnopqrstuvwxyz";
    for n in 0..=26 {
        for m in 0..=26 {
            for used in [false, true] {
                let name = suggest(&long[..n], &long[..m], |s| used && !s.ends_with('2'));
                assert!(valid(&name) || (n == 0 && m == 0), "{name}");
            }
        }
    }
}

#[test]
fn names() {
    for bad in ["", "Eva", "eva li", "eva:0", "../eva", "eva..li", ".eva", "eva.", "1eva", "ev\u{e4}", "eva\n", &"a".repeat(32)] {
        assert!(!valid(bad), "{bad:?}");
    }
    assert!(valid("eva") && valid("eva-1_b.c") && valid(&"a".repeat(31)));
    for bad in ["", "  ", "Eva:0:0", "Eva\nroot::0:0", &"ä".repeat(32)] {
        assert!(!valid_full(bad), "{bad:?}");
    }
    assert!(valid_full("Eva Lindström") && valid_full(&"a".repeat(63)));
}

#[test]
fn hints() {
    for (hint, password) in [("it is Secret12", "secret12"), ("s e c r e t 1 2", "secret12"), ("secret-12!", "Secret12"), ("only !?", "!?")] {
        assert!(hint_tells(hint, password), "{hint}");
    }
    for (hint, password) in [("my first cat", "secret12"), ("", "secret12"), ("what?", ""), ("cat", "!?"), ("a cat", "a!!!"), ("at sea", "a-t!")] {
        assert!(!hint_tells(hint, password), "{hint}");
    }
}
