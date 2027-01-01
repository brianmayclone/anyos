// SPDX-License-Identifier: MIT
//! Host tests: which registers a driver may name in a memory list.
#[path = "../../../drivers/nt/wddm/registerlist.rs"]
mod registerlist;
use registerlist::whole;

const CARD: [(u64, u64); 2] = [(0x20_0000_0000, 0x1000_0000), (0x8100_0000, 0x8_0000)];
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;

#[test]
fn registers_of_the_card_are_taken() {
    assert_eq!(whole(&[[0x8100_0000, 0x1000]], &CARD), Ok((0x8100_0000, 0x1000)));
    assert_eq!(whole(&[[0x8100_0000, 0x1000], [0x8100_1000, 0x7_f000]], &CARD), Ok((0x8100_0000, 0x8_0000)));
}
#[test]
fn other_memory_is_refused() {
    let tables_of_the_firmware = [0x7fe0_0000, 0x1000];
    let another_card = [0x8200_0000, 0x1000];
    let past_the_end = [0x8107_f000, 0x2000];
    for wrong in [tables_of_the_firmware, another_card, past_the_end, [0, 0x1000]] {
        assert_eq!(whole(&[wrong], &CARD), Err(INVALID), "{wrong:x?}");
    }
    assert_eq!(whole(&[[0x8100_0000, 0x1000]], &[]), Err(INVALID));
}
#[test]
fn parts_of_pages_gaps_and_overflows_are_refused() {
    for wrong in [[0x8100_0800, 0x1000], [0x8100_0000, 0x800], [0x8100_0000, 0], [u64::MAX & !4095, 0x2000]] {
        assert_eq!(whole(&[wrong], &CARD), Err(INVALID), "{wrong:x?}");
    }
    assert_eq!(whole(&[], &CARD), Err(INVALID));
    assert_eq!(whole(&[[0x8100_0000, 0x1000], [0x8100_2000, 0x1000]], &CARD), Err(UNSUPPORTED));
    assert_eq!(whole(&[[0, 1 << 32]], &[(0, 1 << 33)]), Err(INVALID), "longer than a list can say");
}
