//! Set TOUCHPAD_AML to an iasl-compiled tests/drivers/touchpad.asl.
#[path = "../../kernel/src/drivers/input/i2c_hid/acpi.rs"]
mod acpi;
#[path = "../../kernel/src/drivers/input/i2c_hid/designware.rs"]
mod designware;

fn fixture() -> Vec<u8> {
    std::fs::read(std::env::var("TOUCHPAD_AML").unwrap()).unwrap()
}
fn checksum(data: &mut [u8]) {
    data[9] = 0;
    data[9] = data.iter().fold(0u8, |a, &v| a.wrapping_sub(v));
}

// The same compiled AML hierarchy is legal in an SSDT. Keep the checksum
// and table size correct so these tests exercise discovery, not validation.
fn ssdt(body: &[u8]) -> Vec<u8> {
    let mut table = fixture()[..36].to_vec();
    table[..4].copy_from_slice(b"SSDT");
    table.extend_from_slice(body);
    let len = table.len() as u32;
    table[4..8].copy_from_slice(&len.to_le_bytes());
    checksum(&mut table);
    table
}

#[test]
fn discovers_static_hierarchy_in_ssdt() {
    let dsdt = fixture();
    let expected = acpi::discover_table(&dsdt).unwrap().unwrap();
    let mut table = ssdt(&dsdt[36..]);
    assert_eq!(acpi::discover_table(&table), Ok(Some(expected)));
    table[0] = b'X';
    checksum(&mut table);
    assert_eq!(acpi::discover_table(&table), Ok(None));
}

#[test]
fn rejects_multiple_ssdt_candidates() {
    let dsdt = fixture();
    let mut body = dsdt[36..].to_vec();
    // Reopen \_SB with a second root and touchpad. Rename both occurrences
    // of the root, including the path in I2cSerialBusV2's ResourceSource.
    let mut second = body.clone();
    let roots: Vec<_> = second
        .windows(4)
        .enumerate()
        .filter_map(|(i, name)| (name == b"PCI0").then_some(i))
        .collect();
    assert_eq!(roots.len(), 2);
    for i in roots {
        second[i + 3] = b'1';
    }
    let expected = acpi::discover_table(&ssdt(&second)).unwrap();
    assert!(expected.is_some());
    body.extend_from_slice(&second);
    assert!(acpi::discover_table(&ssdt(&body)).is_err());
}

fn aml_payload(package: &[u8]) -> &[u8] {
    let extras = usize::from(package[0] >> 6);
    let mask = if extras == 0 { 0x3f } else { 0x0f };
    let mut length = usize::from(package[0] & mask);
    for i in 0..extras {
        length |= usize::from(package[i + 1]) << (4 + i * 8);
    }
    &package[1 + extras..length]
}

fn aml_package(opcode: &[u8], payload: &[u8]) -> Vec<u8> {
    let length = payload.len() + 2;
    assert!(length <= 0xfff);
    let mut package = opcode.to_vec();
    package.push(0x40 | (length & 0xf) as u8);
    package.push((length >> 4) as u8);
    package.extend_from_slice(payload);
    package
}

#[test]
fn rejects_multiple_buses_under_same_root() {
    let dsdt = fixture();
    assert_eq!(dsdt[36], 0x10); // ScopeOp
    let scope = aml_payload(&dsdt[37..]);
    assert_eq!(&scope[..4], b"_SB_");
    assert_eq!(&scope[4..6], &[0x5b, 0x82]); // DeviceOp
    let root = aml_payload(&scope[6..]);
    assert_eq!(&root[..4], b"PCI0");

    // Duplicate the complete bus hierarchy, including the touchpad device.
    // Change the bus name, resource source, and PCI address.
    let bus_offset = root.windows(2).position(|w| w == [0x5b, 0x82]).unwrap();
    let mut second = root[bus_offset..].to_vec();
    let names: Vec<_> = second
        .windows(4)
        .enumerate()
        .filter_map(|(i, name)| (name == b"I2C0").then_some(i))
        .collect();
    assert_eq!(names.len(), 2);
    for i in names {
        second[i + 3] = b'1';
    }
    let address = second
        .windows(9)
        .position(|w| w == b"_ADR\x0c\x00\x00\x15\x00")
        .unwrap();
    second[address + 7] = 0x16;

    let mut root_body = root.to_vec();
    root_body.extend_from_slice(&second);
    let mut scope_body = scope[..4].to_vec();
    scope_body.extend_from_slice(&aml_package(&[0x5b, 0x82], &root_body));
    let body = aml_package(&[0x10], &scope_body);
    assert!(acpi::discover_table(&ssdt(&body)).is_err());
}

#[test]
fn supported_touchpad_on_shared_bus() {
    let dsdt = fixture();
    let scope = aml_payload(&dsdt[37..]);
    let root = aml_payload(&scope[6..]);
    let bus_offset = root.windows(2).position(|w| w == [0x5b, 0x82]).unwrap();
    let bus = aml_payload(&root[bus_offset + 2..]);
    let child_offset = bus.windows(2).position(|w| w == [0x5b, 0x82]).unwrap();
    let mut second = bus[child_offset..].to_vec();
    let name = second.windows(4).position(|w| w == b"TPAD").unwrap();
    second[name + 3] = b'2';
    let address = second.windows(6).position(|w| w == b"\x2c\0\\_SB").unwrap();
    second[address] = 0x2d;

    let build = |sibling: &[u8]| {
        let mut bus_body = bus.to_vec();
        bus_body.extend_from_slice(sibling);
        let mut root_body = root[..bus_offset].to_vec();
        root_body.extend_from_slice(&aml_package(&[0x5b, 0x82], &bus_body));
        let mut scope_body = scope[..4].to_vec();
        scope_body.extend_from_slice(&aml_package(&[0x5b, 0x82], &root_body));
        ssdt(&aml_package(&[0x10], &scope_body))
    };
    assert!(acpi::discover_table(&build(&second)).is_err());
    let hid = second
        .windows(4)
        .position(|w| w == b"\x41\xd0\x0c\x50")
        .unwrap();
    second[hid + 3] = 0;
    assert_eq!(
        acpi::discover_table(&build(&second)),
        acpi::discover_table(&dsdt)
    );
}

#[test]
fn firmware_target_and_truncations() {
    let table = fixture();
    assert_eq!(
        acpi::discover(&table),
        Some(acpi::Target {
            slot: 21,
            function: 0,
            address: 44,
            descriptor: 0x1234,
            hz: 400000,
            gsi: 21
        })
    );
    for i in 0..table.len() {
        let mut short = table[..i].to_vec();
        if i >= 36 {
            short[4..8].copy_from_slice(&(i as u32).to_le_bytes());
            checksum(&mut short);
        }
        assert!(acpi::discover(&short).is_none());
    }
}

#[test]
fn disabled_dynamic_wrong_bus_and_gpio_are_not_bound() {
    for (needle, index, replacement) in [
        (b"_STA\x0a\x0f".as_slice(), 5, 0),
        (b"_STA", 0, b'X'), // handled separately below
        (b"I2C0\0", 3, b'1'),
        (b"\x41\xd0\x0c\x50", 3, 0),
        (b"\xf7\xf6\xdf\x3c", 0, 0),
        (b"\x89\x06\0\x05", 0, 0x8c),
        (b"\x89\x06\0\x05", 3, 13),
        (b"\x2c\0\\_SB", 0, 0),
        (b"_DSM", 3, b'X'),
    ] {
        let mut table = fixture();
        let pos = table
            .windows(needle.len())
            .position(|s| s == needle)
            .unwrap();
        if needle == b"_STA" {
            table[pos..pos + 4].copy_from_slice(b"_DEP");
        } else {
            table[pos + index] = replacement;
        }
        checksum(&mut table);
        assert!(acpi::discover(&table).is_none(), "{needle:?}");
    }
    let mut table = fixture();
    table[9] ^= 1;
    assert!(acpi::discover(&table).is_none());
}

#[path = "../../kernel/src/drivers/input/i2c_hid/event.rs"]
mod event;

#[test]
fn intel_lpss_i2c_functions() {
    for id in [
        0x02c5, 0x02c6, 0x02e8, 0x02e9, 0x02ea, 0x02eb,
        0x9d60, 0x51d8, 0x51eb, 0x7a4c, 0x7acf, 0x7afd, 0xa0c5, 0xa0c6, 0xa0d8,
        0xa0d9, 0xa0e8, 0xa0e9, 0xa0ea, 0xa0eb, 0x43ad, 0x43ae, 0x43d8, 0x43e8,
        0x43e9, 0x43ea, 0x43eb,
        0x9d65, 0xa160, 0xa161, 0x9dc5, 0x9de8, 0xa368, 0xa36b, 0x06e8, 0xa3e3, 0x34c6, 0x34e8,
        0x4de8, 0x54e8, 0x7e50, 0x7e7b, 0x7778, 0xa878, 0xa851,
        0x5aac, 0x5aae, 0x5ab4, 0x5aba, 0x31ac, 0x31b2, 0x31ba,
    ] {
        assert!(designware::intel_i2c(0x8086, id));
        assert!(!designware::intel_i2c(0x1022, id));
    }
    for id in [
        0x02c4, 0x02c7, 0x02e7, 0x02ec, 0x02fb,
        0x51e7, 0x51ec, 0x7acb, 0x7ad0, 0xa0c4, 0xa0c7, 0xa0d7, 0xa0da, 0xa0ec,
        0x43ac, 0x43af, 0x43d7, 0x43d9, 0x43ec,
        0x9d5f, 0x9d66, 0xa162, 0x9de7, 0xa36c, 0x34c7, 0x7e52, 0x7e77, 0xa87c,
        // Serial ports and unused numbers in between
        0x5aaa, 0x5aad, 0x5abb, 0x5abc, 0x5abe, 0x31aa, 0x31ad, 0x31bb, 0x31bc,
    ] {
        assert!(!designware::intel_i2c(0x8086, id));
    }
}
