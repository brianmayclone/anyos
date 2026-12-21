// SPDX-License-Identifier: MIT
//! Synthetic CSR reads only. No access to host devices.
#[path = "../../drivers/network/iwl_wifi/quz_mac.rs"]
mod quz_mac;

fn sample(strap: [u32; 2], otp: [u32; 2]) -> Option<[u8; 6]> {
    quz_mac::read(|reg| {
        Some(match reg {
            0x380 => otp[0],
            0x384 => otp[1],
            0x388 => strap[0],
            0x38c => strap[1],
            _ => panic!("unexpected register"),
        })
    })
}

#[test]
fn stable_oem_address_precedes_otp_and_uses_low_half_of_addr1() {
    let mut regs = Vec::new();
    let result = quz_mac::read(|reg| {
        regs.push(reg);
        Some(match reg {
            0x388 => 0x02123456,
            0x38c => 0xdead789a,
            _ => panic!("OTP should not be read"),
        })
    });
    assert_eq!(regs, [0x388, 0x38c, 0x388, 0x38c]);
    assert_eq!(result, Some([2, 0x12, 0x34, 0x56, 0x78, 0x9a]));
}

#[test]
fn only_complete_unicast_addresses_are_used() {
    for bad in [[0, 0], [u32::MAX; 2], [0x01000000, 1], [0, 0x99990000]] {
        assert_eq!(
            sample(bad, [0x00112233, 0x4455]),
            Some([0, 17, 34, 51, 68, 85])
        );
        assert_eq!(sample(bad, bad), None);
    }
}

#[test]
fn inaccessible_or_unstable_reads_never_fall_back_to_another_source() {
    for pair in [[0x5a5a5a5a, 1], [2, 0xa5a5a5a5], [2, u32::MAX]] {
        assert_eq!(sample(pair, [2, 3]), None);
    }
    for fail in 0..8 {
        let mut reads = 0;
        assert_eq!(
            quz_mac::read(|_| {
                reads += 1;
                (reads != fail + 1).then_some(if reads <= 4 { 0 } else { 2 })
            }),
            None
        );
        assert_eq!(reads, fail + 1);
    }
    for pos in [2, 3, 6, 7] {
        let mut words = [0, 0, 0, 0, 2, 3, 2, 3];
        words[pos] ^= 0x10;
        let mut iter = words.into_iter();
        assert_eq!(quz_mac::read(|_| iter.next()), None);
    }
}
