#[path = "../../kernel/src/drivers/storage/sd_csd.rs"]
mod sd_csd;

/// Build the response registers from the CSD bits [127:8].
fn response(fields: &[(u32, u32, u128)]) -> [u32; 4] {
    let csd = fields.iter().fold(0u128, |v, &(high, low, x)| {
        assert!(x < 1 << (high - low + 1));
        v | x << low
    }) >> 8;
    core::array::from_fn(|i| (csd >> (32 * i)) as u32)
}

#[test]
fn high_capacity_card() {
    // 4 GiB: C_SIZE + 1 = 8192 units of 512 KiB
    let r = response(&[(127, 126, 1), (83, 80, 9), (69, 48, 8191)]);
    assert_eq!(sd_csd::sectors(&r), Some(4 * 1024 * 1024 * 2));
}

#[test]
fn largest_card_does_not_overflow() {
    let r = response(&[(127, 126, 1), (69, 48, 0x3F_FFFF)]);
    assert_eq!(sd_csd::sectors(&r), Some(1 << 32));
}

#[test]
fn standard_capacity_cards() {
    // 128 MiB with 512-byte blocks, 2 GiB with 1024-byte blocks
    let small = response(&[(83, 80, 9), (73, 62, 511), (49, 47, 7)]);
    assert_eq!(sd_csd::sectors(&small), Some(512 * 512));
    let large = response(&[(83, 80, 10), (73, 62, 4095), (49, 47, 7)]);
    assert_eq!(sd_csd::sectors(&large), Some(2 * 1024 * 1024 * 2));
}

#[test]
fn unknown_layouts_are_refused() {
    assert_eq!(sd_csd::sectors(&response(&[(127, 126, 2)])), None);
    assert_eq!(sd_csd::sectors(&response(&[(83, 80, 3)])), None);
}
