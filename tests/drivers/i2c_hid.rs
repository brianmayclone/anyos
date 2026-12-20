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
    for id in [0x9d60, 0x51d8, 0x51eb, 0x7a4c, 0x7acf, 0x7afd] {
        assert!(designware::intel_i2c(0x8086, id));
        assert!(!designware::intel_i2c(0x1022, id));
    }
    for id in [0x51e7, 0x51ec, 0x7acb, 0x7ad0] {
        assert!(!designware::intel_i2c(0x8086, id));
    }
}
