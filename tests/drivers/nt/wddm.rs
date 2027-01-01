// SPDX-License-Identifier: MIT
//! Host tests of the display driver interface. No driver runs here.
//! `ANYOS_DISPLAY_DRIVER=FILE` also checks an unmodified driver, such as
//! viogpudo.sys of virtio-win.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../../drivers/nt/wddm/abi.rs"]
mod abi;
#[allow(dead_code)]
#[path = "../../../drivers/nt/image.rs"]
mod image;
#[path = "../../../drivers/nt/wddm/identity.rs"]
mod identity;
use abi::{ddi, DISPLAY_ONLY_ENTRIES};

const HASH: &str = "adb624a34dc1b6519af0601268af7c1e3e8972c16c69467f6e3144e66b67f5e1";

#[test]
fn order_names_one_card_and_one_file() {
    let order = abi::order(&format!("01:1f.7 1af4:1050 1100:1af4 01 {HASH}\n")).unwrap();
    assert_eq!(order.place, (1, 31, 7));
    assert_eq!(order.device, (0x1af4, 0x1050));
    assert_eq!(order.subsystem, (0x1100, 0x1af4));
    assert_eq!(order.revision, 1);
    assert_eq!((order.hash[0], order.hash[31]), (0xad, 0xe1));
}

#[test]
fn drivers_of_known_makers_start() {
    for vendor in [0x10de, 0x1002, 0x8086, 0x1af4, 0x1b36, 0x1234, 0x1414, 0x15ad, 0x80ee] {
        assert!(abi::may_start(vendor));
    }
    for vendor in [0x102b, 0, 0xffff] {
        assert!(!abi::may_start(vendor));
    }
}

#[test]
fn a_real_card_has_time_for_its_first_picture() {
    for vendor in [0x10de, 0x1002, 0x8086] {
        assert!(abi::first_picture(vendor) >= 25_000);
    }
    assert!(abi::first_picture(0x1af4) < 10_000);
}

#[test]
fn no_point_is_the_same_in_both_test_pictures() {
    for (x, y) in (0..800).flat_map(|y| (0..1280).map(move |x| (x, y))) {
        assert_ne!(abi::test_point(x, y), abi::test_point(x + abi::MOVED, y));
    }
}

#[test]
fn damaged_orders_start_nothing() {
    let good = format!("01:00.0 1af4:1050 1100:1af4 01 {HASH}");
    assert!(abi::order(&good).is_some_and(|o| !o.look));
    assert!(abi::order(&format!("{good} look")).is_some_and(|o| o.look));
    assert!(abi::order(&format!("{good} trace")).is_some_and(|o| o.trace && !o.look));
    assert!(abi::order(&good).is_some_and(|o| !o.live));
    assert!(abi::order(&format!("{good} live")).is_some_and(|o| o.live && !o.look && !o.trace));
    assert!(abi::order(&good).is_some_and(|o| !o.second));
    assert!(abi::order(&format!("{good} second")).is_some_and(|o| o.second && !o.look && !o.trace && !o.live));
    assert!(abi::order(&format!("{good} live second")).is_some_and(|o| o.live && o.second && !o.look && !o.trace));
    assert!(abi::order(&format!("{good} live second")).is_some_and(|o| !o.first));
    assert!(abi::order(&format!("{good} first")).is_some_and(|o| o.first && !o.second && !o.look && !o.trace && !o.live));
    assert!(abi::order(&format!("{good} live first")).is_some_and(|o| o.live && o.first && !o.second && !o.trace));
    assert!(abi::order(&format!("{good} trace first")).is_some_and(|o| o.trace && o.first && !o.second && !o.look && !o.live));
    assert!(abi::order(&format!("{good} trace none")).is_some_and(|o| o.trace && o.none && !o.first && !o.second));
    assert!(abi::order(&format!("{good} live none")).is_some_and(|o| o.live && o.none && !o.trace && !o.first && !o.second));
    assert!(abi::order(&good).is_some_and(|o| !o.none));
    for words in ["none live", "look none", "none first", "first live", "first second", "first first", "look first", "trace second", "live first second", "trace live", "second live", "second second", "live live", "live second second", "live second live", "live second look", "look second", "live other"] {
        assert!(abi::order(&format!("{good} {words}")).is_none(), "{words}");
    }
    assert!(abi::order(&format!("{good} live look")).is_none());
    assert!(abi::order(&format!("{good} look look")).is_none());
    for bad in [
        String::new(),
        good[..good.len() - 1].into(),
        format!("{good} again"),
        good.replace("01:00.0", "01:20.0"),
        good.replace("01:00.0", "01:00.8"),
        good.replace("1af4:1050", "+af4:1050"),
        good.replace("1af4:1050", "1af41050"),
        good.replace("adb6", "adbx"),
        good.replace("adb6", "adä"),
        good.replacen(" 01 ", " ", 1),
    ] {
        assert_eq!(abi::order(&bad), None, "{bad}");
    }
}

#[test]
fn registration_needs_every_required_function_inside_the_driver() {
    let code = |f: u64| (0x1000..0x2000).contains(&f);
    let mut table = [0u64; DISPLAY_ONLY_ENTRIES];
    for i in ddi::REQUIRED {
        table[i] = 0x1000 + i as u64;
    }
    assert_eq!(abi::display_only(0x300e, &table, code), Ok(()));
    assert_eq!(abi::display_only(abi::INTERFACE, &table, code), Ok(()));
    for version in [0, 0x1052, 0x2005, 0x300f, 0xd001, u32::MAX] {
        assert!(abi::display_only(version, &table, code).is_err(), "{version:#x}");
    }
    for i in ddi::REQUIRED {
        let mut less = table;
        less[i] = 0;
        assert!(abi::display_only(0x300e, &less, code).is_err(), "without {i}");
    }
    for i in 0..DISPLAY_ONLY_ENTRIES {
        let mut wild = table;
        wild[i] = 0x2000;
        assert!(abi::display_only(0x300e, &wild, code).is_err(), "wild {i}");
    }
}

#[test]
fn layouts_match_the_documentation() {
    // Measured in viogpudo.sys: it copies this many bytes of the interface.
    assert_eq!(abi::interface::BYTES, 0x240);
    // KMDDOD_INITIALIZATION_DATA, which viogpudo clears before it fills it
    assert_eq!(8 + DISPLAY_ONLY_ENTRIES * 8, 0x150);
    assert_eq!(abi::CHILD, 0x1c);
}

#[test]
fn real_driver_is_recognized() {
    let Some(path) = std::env::var_os("ANYOS_DISPLAY_DRIVER") else {
        eprintln!("skipped, ANYOS_DISPLAY_DRIVER is not set");
        return;
    };
    let file = std::fs::read(path).unwrap();
    assert_eq!(image::model(&file), Some("display"));
    let mut names = std::cell::RefCell::new(Vec::new());
    let loaded = image::load(&file, 0xffff_f800_0000_2000, 7, |module, name| {
        names.borrow_mut().push(format!("{module}!{name}"));
        Some(1)
    });
    assert!(loaded.is_ok());
    assert!(names.get_mut().iter().all(|n| !n.starts_with("dxgkrnl")));
}

/// A kernel driver without sections or imports, with `text` behind its headers
fn plain(text: &str) -> Vec<u8> {
    let mut file = vec![0u8; 0x400];
    let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"MZ");
    put(60, &0x80u32.to_le_bytes());
    put(0x80, b"PE\0\0\x64\x86");
    put(0x98, &0x20bu16.to_le_bytes());
    put(0x98 + 32, &4096u32.to_le_bytes());
    put(0x98 + 56, &8192u32.to_le_bytes());
    put(0x98 + 68, &1u16.to_le_bytes());
    let wide: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    put(0x301, &wide);
    file
}

#[test]
fn display_driver_is_known_by_its_device_before_anything_else() {
    assert_eq!(image::model(&plain("\\Device\\DxgKrnl")), Some("display"));
    assert_eq!(image::model(&plain("\\Device\\DxgKrnl2")), None);
    assert_eq!(image::model(&plain("nothing")), None);
}

/// The SID that an entry of a list points to, as text
fn owner(answer: &[u8], at: u64, entry: usize) -> String {
    let number = |i: usize| u64::from_le_bytes(answer[i..i + 8].try_into().unwrap());
    let sid = &answer[(number(entry) - at) as usize..];
    let parts = (0..sid[1] as usize).map(|i| u32::from_le_bytes(sid[8 + i * 4..12 + i * 4].try_into().unwrap()));
    parts.fold(format!("S-1-{}", sid[7]), |text, part| format!("{text}-{part}"))
}

#[test]
fn programs_are_never_the_system() {
    use identity::{describe, Who::{System, User}};
    const AT: u64 = 0xffff_c880_0000_1000;
    let ask = |who, class| describe(who, class, AT).unwrap();
    assert_eq!(owner(&ask(System, 1), AT, 0), "S-1-5-18");
    assert_eq!(owner(&ask(User, 1), AT, 0), "S-1-5-21-1-1-1-1001");
    assert_eq!(owner(&ask(System, 2), AT, 8), "S-1-5-32-544");
    // No entry of an ordinary user names the administrators.
    let groups: Vec<_> = (0..3).map(|i| owner(&ask(User, 2), AT, 8 + i * 16)).collect();
    assert_eq!(groups, ["S-1-5-32-545", "S-1-1-0", "S-1-5-11"]);
    assert_eq!((ask(System, 20), ask(User, 20)), (vec![1, 0, 0, 0], vec![0; 4]));
    assert_eq!(owner(&ask(User, 25), AT, 0), "S-1-16-8192");
    assert_eq!(ask(System, 10).len(), 56);
    // The length does not depend on the place, a caller asks for it first.
    for class in 0..64 {
        assert_eq!(describe(User, class, 0).map(|a| a.len()), describe(User, class, AT).map(|a| a.len()));
    }
    assert!(describe(User, 99, AT).is_none());
}

#[test]
fn work_on_two_cards_does_not_change_who_asks() {
    use identity::{Others, Who::{System, User}};
    let mut others = Others::new();
    others.begin(1);
    others.begin(2);
    others.end(1);
    assert_eq!((others.who(1), others.who(2), others.who(3)), (System, User, System));
    others.begin(2);
    others.end(2);
    assert_eq!(others.who(2), User);
    others.end(2);
    assert_eq!(others.who(2), System);
}
