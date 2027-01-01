// SPDX-License-Identifier: MIT
//! Which answers on the SMBus are a temperature.
//! rustc --edition 2021 --test tests/power/lm75.rs
#[path = "../../kernel/src/drivers/thermal/lm75.rs"]
mod lm75;
use lm75::{is_sensor, temperature};

/// As the controller gives it: the first byte is the lower one.
fn word(value: u16) -> u16 { value.swap_bytes() }
fn chip(registers: [u16; 4]) -> bool {
    is_sensor(|r| Some(if r == 1 { registers[1] } else { word(registers[usize::from(r)]) }))
}

#[test]
fn temperatures() {
    for (value, tenth) in [(0x1900, 250), (0x1980, 255), (0x1910, 250), (0x0000, 0), (0xe700, -250), (0x7d00, 1250), (0xc900, -550)] {
        assert_eq!(temperature(word(value)), Some(tenth), "{value:#x}");
    }
    // Not of this kind, too hot, too cold
    for value in [0xffff, 0x1901, 0x7f00, 0x8000, 0xc800] {
        assert_eq!(temperature(word(value)), None, "{value:#x}");
    }
}

#[test]
fn sensors_and_other_chips() {
    // After power on: 75 and 80 °C. TMP75 with 12 bits, the settings twice.
    assert!(chip([0x1900, 0x0000, 0x4b00, 0x5000]));
    assert!(chip([0x2370, 0x6060, 0x4b00, 0x5000]));
    // Nothing, all ones, the same byte everywhere, a counter, limits reversed
    assert!(!chip([0; 4]));
    assert!(!chip([0xffff; 4]));
    assert!(!chip([0x1212; 4]));
    assert!(!chip([0x0001, 0x0203, 0x0405, 0x0607]));
    assert!(!chip([0x1900, 0x0000, 0x5000, 0x4b00]));
    assert!(!chip([0x1900, 0x0080, 0x4b00, 0x5000]));
    // It stops answering.
    for silent in 0..4 {
        assert!(!is_sensor(|r| (r != silent).then_some(word([0x1900, 0, 0x4b00, 0x5000][usize::from(r)]))));
    }
}
