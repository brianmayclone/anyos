// SPDX-License-Identifier: MIT
#[path = "../../kernel/src/arch/x86/acpi_pm/battery.rs"]
mod battery;
use battery::Sources;
const X: u32 = u32::MAX;
fn pkg(op: &[u8], body: &[u8]) -> Vec<u8> {
    let n = body.len() + 2;
    [op, &[64 | (n & 15) as u8, (n >> 4) as u8], body].concat()
}
fn table(data: &[u8]) -> Vec<u8> {
    let mut t = vec![0; 36];
    t[..4].copy_from_slice(b"SSDT");
    t[4..8].copy_from_slice(&(36 + data.len() as u32).to_le_bytes());
    t[8] = 2;
    t[10..24].copy_from_slice(b"ANYOS POWER001");
    t.extend_from_slice(data);
    t[9] = 0u8.wrapping_sub(t.iter().fold(0u8, |s, b| s.wrapping_add(*b)));
    t
}
fn method(name: &[u8], value: &[u8]) -> Vec<u8> {
    pkg(&[20], &[name, &[0, 0xa4], value].concat())
}
fn bat(
    id: u8,
    status: u8,
    charge: &[u8],
    flags: &[u8],
    full: u8,
    unit: u8,
    extended: bool,
) -> Vec<u8> {
    let mut data = b"BAT0\x08_HID\x0c\x41\xd0\x0c\x0a".to_vec();
    data[3] += id;
    data.extend(method(b"_STA", &[10, status]));
    let mut info = if extended { vec![20, 0] } else { vec![13] };
    info.extend([10, unit, 10, 120, 10, full]);
    info.extend(vec![0; if extended { 12 } else { 6 }]);
    for _ in 0..4 {
        info.extend([13, 0]);
    }
    data.extend(method(
        if extended { b"_BIX" } else { b"_BIF" },
        &pkg(&[18], &info),
    ));
    data.extend(method(
        b"_BST",
        &pkg(&[18], &[&[4u8][..], flags, &[0], charge, &[0]].concat()),
    ));
    pkg(&[91, 130], &data)
}
fn adapter(psr: &[u8]) -> Vec<u8> {
    pkg(
        &[91, 130],
        &[&b"AC__\x08_HID\x0dACPI0003\0"[..], &method(b"_PSR", psr)].concat(),
    )
}
fn sample(dev: &[u8]) -> Option<[u32; 5]> {
    let mut s = Sources::new();
    s.discover(&table(dev));
    s.sample(|_| panic!("unexpected hardware access"))
}
#[test]
fn charging() {
    let dev = pkg(
        &[16],
        &[
            &b"\\_SB_"[..],
            &bat(0, 31, &[10, 63], &[10, 2], 100, 0, true),
            &adapter(&[1]),
        ]
        .concat(),
    );
    assert_eq!(sample(&dev), Some([1, 1, 1, 2, 63]));
    if let Some(path) = std::env::var_os("ANYOS_TEST_SSDT") {
        std::fs::write(path, table(&dev)).unwrap();
    }
}
#[test]
fn absent_and_unknown() {
    assert_eq!(
        sample(&bat(0, 15, &[1], &[1], 100, 0, false)),
        Some([1, 0, X, X, X])
    );
    assert_eq!(
        sample(&bat(0, 31, &[255], &[1], 100, 0, false)),
        Some([1, 1, X, 1, X])
    );
    assert_eq!(sample(&adapter(&[10, 2])), Some([0, 0, X, X, X]));
    assert_eq!(sample(&[]), None);
}
#[test]
fn aggregate() {
    let a = bat(0, 31, &[10, 40], &[1], 100, 0, false);
    let b = |unit| bat(1, 31, &[10, 10], &[1], 25, unit, true);
    assert_eq!(sample(&[a.clone(), b(0)].concat()), Some([2, 2, X, 1, 40]));
    assert_eq!(sample(&[a, b(1)].concat()), Some([2, 2, X, 1, X]));
}
#[test]
fn controller() {
    let mut ec = b"EC0_\x08_HID\x0dPNP0C09\0\x08_CRS".to_vec();
    ec.extend(pkg(&[17], &[10, 10, 75, 98, 0, 1, 75, 102, 0, 1, 121, 0]));
    ec.extend(b"\x5b\x80ERAM\x03\0\x0b\0\x01");
    ec.extend(pkg(&[91, 129], b"ERAM\x01\0\x20BFLG\x08BREM\x10ACON\x01"));
    ec.extend(bat(0, 31, b"^BREM", b"^BFLG", 100, 1, false));
    ec.extend(adapter(b"^ACON"));
    let mut s = Sources::new();
    s.discover(&table(&pkg(&[91, 130], &ec)));
    for (flags, remaining, online) in [(1, 46, 0), (2, 51, 1), (0, 100, 1)] {
        let mut bytes = [0u8; 8];
        bytes[4..].copy_from_slice(&[flags, remaining, 0, online]);
        assert_eq!(
            s.sample(|i| Some(bytes[i as usize])),
            Some([1, 1, online.into(), flags.into(), remaining.into()])
        );
    }
    assert_eq!(s.sample(|_| None), Some([1, 1, X, X, X]));
    let port = ec.iter().position(|v| *v == 98).unwrap();
    ec[port] = 0;
    assert_eq!(sample(&pkg(&[91, 130], &ec)), Some([1, 1, X, X, X]));
}
#[test]
fn bad_table() {
    let payload = bat(0, 31, &[10, 60], &[1], 100, 0, false);
    let mut bad = table(&payload);
    bad[9] ^= 1;
    let mut s = Sources::new();
    s.discover(&bad);
    assert_eq!(s.sample(|_| None), None);
    for end in 0..payload.len() {
        assert_eq!(sample(&payload[..end]), None);
    }
    let mut b = b"\x08DATA".to_vec();
    b.extend(pkg(&[17], &payload));
    assert_eq!(sample(&b), None);
}

#[test]
fn at_keyboard_requires_a_device_with_an_enabled_keyboard_id() {
    fn found(body: &[u8]) -> bool {
        let mut sources = Sources::new();
        sources.discover(&table(&pkg(&[91, 130], body)));
        sources.at_keyboard
    }
    assert!(found(b"KBD0\x08_HID\x0c\x41\xd0\x03\x03"));
    assert!(found(b"KBD0\x08_HID\x0dLEN0071\0\x08_CID\x0dPNP0303\0"));
    assert!(!found(b"KBD0\x08_HID\x0dPNP0303\0\x08_STA\x00"));
    assert!(!found(b"KBD0\x08_HID\x0dPNP0303\0\x08_STA\xff"));
    assert!(!found(b"USB0\x08_NOTE\x0dPNP0303\0"));
}

#[test]
fn keyboard_port_only_needs_a_keyboard_and_no_mouse_anywhere() {
    fn only(tables: &[&[u8]]) -> bool {
        let mut sources = Sources::new();
        for body in tables {
            sources.discover(&table(&pkg(&[91, 130], body)));
        }
        sources.keyboard_port_only()
    }
    // The state may depend on a variable that only the firmware can read.
    let keyboard = b"KBD0\x08_HID\x0dMSFT0001\0\x08_CID\x0c\x41\xd0\x03\x03\x08_STA\xff".as_slice();
    assert!(only(&[keyboard]));
    assert!(only(&[b"KBD0\x08_HID\x0dPNP0303\0"]));
    assert!(!only(&[]));
    assert!(!only(&[b"FAN0\x08_HID\x0dPNP0C0B\0"]));
    // The end of a list of I2C touchpads is no mouse.
    let list = b"TPAD\x08TPID\x12\x1a\x01\x12\x17\x05\x0a\xff\x0a\xff\x0a\xff\x0dMSFT0003\0\x0c\x41\xd0\x0f\x03".as_slice();
    assert!(only(&[keyboard, list]));
    assert!(!only(&[keyboard, &list[3..], b"MOU0\x08_HID\x0dMSFT0003\0\x08_CID\x0c\x41\xd0\x0f\x03"]));
    for mouse in [b"MOU0\x08_HID\x0c\x41\xd0\x0f\x13".as_slice(), b"MOU0\x08_CID\x0dPNP0F13\0"] {
        assert!(!only(&[keyboard, mouse]));
        assert!(!only(&[mouse, keyboard]));
        assert!(!only(&[mouse]));
    }
}

#[test]
fn at_keyboard_reads_literal_compatible_id_packages() {
    fn found(body: &[u8]) -> bool {
        let mut sources = Sources::new();
        sources.discover(&table(&pkg(&[91, 130], body)));
        sources.at_keyboard
    }
    let base = b"KBD0\x08_HID\x0dLEN0071\0";
    for id in [b"\x0dPNP0303\0".as_slice(), b"\x0c\x41\xd0\x03\x0b"] {
        let elements = [&[2][..], b"\x0dLEN0071\0", id].concat();
        let value = pkg(&[0x12], &elements);
        let body = [base.as_slice(), b"\x08_CID", &value].concat();
        assert!(found(&body));
        assert!(found(&[base.as_slice(), &method(b"_CID", &value)].concat()));
        assert!(!found(&[body.as_slice(), b"\x08_STA\x00"].concat()));
        for end in base.len()..body.len() {
            assert!(!found(&body[..end]));
        }
    }
    // An incorrect count, unsupported nested data, or a keyboard ID in a
    // buffer cannot serve as firmware evidence that an i8042 exists.
    for elements in [
        b"\x02\x0dPNP0303\0".as_slice(),
        b"\x01\x0dPNP0303\0\x0dLEN0071\0",
        b"\x02\x0dPNP0303\0\x11\x02\x00",
        b"\x01\x0c\x41\xd0\x00\x00",
    ] {
        let value = pkg(&[0x12], elements);
        assert!(!found(&[base.as_slice(), b"\x08_CID", &value].concat()));
    }
    let buffer = pkg(&[0x11], b"\x0a\x09\x0dPNP0303\0");
    assert!(!found(&[base.as_slice(), b"\x08_CID", &buffer].concat()));
}

#[test]
fn live_snapshots_do_not_mix_generations() {
    let sample = Sources::firmware_sample;
    assert_eq!(sample(&[[31, 1, 140, 1000, 0]], 1), Some([1, 1, 1, 1, 14]));
    assert_eq!(sample(&[[X; 5]], X), Some([1, X, X, X, X]));
    assert_eq!(sample(&[[31, 5, 0, 1000, 0]], 1), Some([1, 1, 1, 5, 0]));
    assert_eq!(
        sample(&[[31, 2, 100, 1000, 0], [31, 2, 500, 1000, 0]], 1),
        Some([2, 2, 1, 2, 30])
    );
    assert_eq!(
        sample(&[[31, 2, 100, 1000, 0], [31, 2, 500, 1000, 1]], 1),
        Some([2, 2, 1, 2, X])
    );
}

#[test]
fn static_adapter_consensus() {
    fn status(values: &[u8]) -> u32 {
        let mut sources = Sources::new();
        for (i, &v) in values.iter().enumerate() {
            let mut body = b"AC_0\x08_HID\x0dACPI0003\0".to_vec();
            body[3] += i as u8;
            // Absent, disabled or broken adapters still claim to be online.
            let online = match v {
                0..=2 => Some(v),
                255 => None,
                status => {
                    body.extend(method(b"_STA", &[10, status]));
                    Some(1)
                }
            };
            if let Some(value) = online {
                body.extend(method(b"_PSR", &[10, value]));
            }
            sources.discover(&table(&pkg(&[91, 130], &body)));
        }
        sources.static_power().sample(|_| panic!()).unwrap()[2]
    }
    for (a, b, expected) in [(1, 0, 1), (1, 2, 1), (0, 2, X), (0, 0, 0), (1, 1, 1)] {
        assert_eq!(status(&[a, b]), expected, "adapter order {a}, {b}");
        assert_eq!(status(&[b, a]), expected);
    }
    for unavailable in [14, 13, 7] {
        assert_eq!(status(&[0, unavailable]), X);
        assert_eq!(status(&[unavailable, 0]), X);
        assert_eq!(status(&[unavailable, 1]), 1);
    }
    assert_eq!(status(&[0, 15]), 1);
    assert_eq!(status(&[255, 0]), X);
    assert_eq!(status(&[1, 255]), 1);
    assert_eq!(status(&[0; 8]), 0);
    assert_eq!(status(&[0; 9]), X);
    assert_eq!(status(&[1, 0, 0, 0, 0, 0, 0, 0, 0]), 1);
}
