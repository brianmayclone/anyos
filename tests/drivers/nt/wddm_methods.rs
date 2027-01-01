// SPDX-License-Identifier: MIT
//! Questions of a display driver for methods of the firmware:
//!     rustc --edition 2021 --test tests/drivers/nt/wddm_methods.rs -o build/wddm-methods && build/wddm-methods
extern crate alloc;
#[path = "../../../drivers/nt/wddm/methods.rs"]
mod methods;
use methods::{asked, result, room, COMPLEX};

fn short(kind: u8, name: &[u8; 4], rest: &[u8]) -> Vec<u8> {
    [&[b'A', b'e', b'i', kind], &name[..], rest].concat()
}
fn long(kind: u8, name: &str, rest: &[u8]) -> Vec<u8> {
    let mut all = vec![b'A', b'e', b'i', kind];
    all.extend(name.bytes());
    all.resize(260, 0);
    all.extend(rest);
    all
}

#[test]
fn each_form_names_its_method_and_arguments() {
    let a = asked(&short(b'B', b"_STA", &[]), false).unwrap();
    assert_eq!((&a.method[..], a.input.len(), a.count), (&b"_STA\0"[..], 0, 0));
    let a = asked(&short(b'I', b"_BCM", &[40, 0, 0, 0]), false).unwrap();
    assert_eq!((&a.input[..], a.count), (&[0, 0, 4, 0, 40, 0, 0, 0][..], 1));
    let a = asked(&short(b'S', b"NAME", &[2, 0, 0, 0, b'a', 0, 9]), false).unwrap();
    assert_eq!(a.input, [1, 0, 2, 0, b'a', 0, 0, 0]);
    let arguments = [0, 0, 4, 0, 1, 0, 0, 0, 0, 0, 4, 0, 2, 0, 0, 0];
    let a = asked(&short(b'C', b"_ROM", &[&[32, 0, 0, 0, 2, 0, 0, 0][..], &arguments].concat()), false).unwrap();
    assert_eq!((&a.input[..], a.count), (&arguments[..], 2));
    let a = asked(&long(b'A', "\\_SB.PCI0.GFX0._DOD", &[]), false).unwrap();
    assert_eq!(a.method, b"\\_SB.PCI0.GFX0._DOD\0");
    let a = asked(&long(b'D', "LCD0._BCM", &[0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]), false).unwrap();
    assert_eq!(a.input, [0, 0, 8, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
    let a = asked(&long(b'F', "_DSM", &[&[16, 0, 0, 0, 2, 0, 0, 0][..], &arguments].concat()), false).unwrap();
    assert_eq!((&a.input[..], a.count), (&arguments[..], 2));
}
#[test]
fn a_display_driver_may_write_its_own_word_in_front() {
    let mut all = short(b'C', b"_DSM", &[0; 8]);
    assert_eq!(all[..4], COMPLEX.to_le_bytes());
    all[..4].copy_from_slice(b"xxxx");
    assert!(asked(&all, false).is_none());
    assert_eq!(asked(&all, true).unwrap().method, b"_DSM\0");
}
#[test]
fn what_is_cut_off_or_strange_is_refused() {
    let whole = short(b'C', b"_ROM", &[32, 0, 0, 0, 0, 0, 0, 0]);
    assert!(asked(&whole, false).is_some());
    for cut in 0..whole.len() {
        assert!(asked(&whole[..cut], false).is_none() && asked(&whole[..cut], true).is_none(), "{cut}");
    }
    let whole = long(b'D', "_BCM", &[0; 12]);
    assert!((0..whole.len()).all(|cut| asked(&whole[..cut], false).is_none()));
    for name in [b"_sta", b"A.BC", b"AB\0D", b"^ABC"] {
        assert!(asked(&short(b'B', name, &[]), false).is_none());
    }
    assert!(asked(&long(b'A', "", &[]), false).is_none());
    assert!(asked(&long(b'A', "^GFX0._DOD", &[]), false).is_none());
    assert!(asked(&long(b'A', &"A".repeat(256), &[]), false).is_none(), "no zero at the end");
    assert!(asked(&short(b'S', b"NAME", &[0xff, 0xff, 0xff, 0xff, 1]), false).is_none());
    assert!(asked(&short(b'C', b"_ROM", &[0, 0, 0, 0, 8, 0, 0, 0]), false).is_none(), "more than seven");
    assert!(asked(&short(b'Z', b"_ROM", &[0; 8]), false).is_none());
}
#[test]
fn a_result_that_does_not_fit_tells_its_size() {
    let data = [0, 0, 4, 0, 1, 0, 0, 0];
    let (all, fits) = result(&data, 8, 1, 20);
    assert!(fits && all.len() == 20);
    assert_eq!((&all[..12], &all[12..]), (&[b'A', b'e', b'o', b'B', 20, 0, 0, 0, 1, 0, 0, 0][..], &data[..]));
    for (data, room) in [(&data[..], 19), (&data[..7], 19), (&data[..0], 12)] {
        let (all, fits) = result(data, 8, 1, room);
        assert!(!fits);
        assert_eq!(all, [b'A', b'e', b'o', b'B', 20, 0, 0, 0, 0, 0, 0, 0]);
    }
    assert_eq!((room(11), room(12), room(20)), (None, Some(0), Some(8)));
}
