// SPDX-License-Identifier: MIT
//! QuZ station identity. The caller verifies the PCI function, D0 and CSR
//! mapping before sampling. No peripheral access, writes or address logging.
//! Register layout: Intel 22000 CSR_MAC_ADDR{0,1}_{STRAP,OTP}.

const OTP: u32 = 0x380;
const STRAP: u32 = 0x388;

/// Prefer the OEM address. A stable but unprogrammed or invalid STRAP
/// permits OTP fallback. Never mix sources or retry through a failing bus.
pub(super) fn read(mut csr: impl FnMut(u32) -> Option<u32>) -> Option<[u8; 6]> {
    for base in [STRAP, OTP] {
        let pair = (csr(base)?, csr(base + 4)?);
        if pair != (csr(base)?, csr(base + 4)?) {
            return None;
        }
        let (first, last) = pair;
        if pair == (u32::MAX, u32::MAX) {
            continue;
        }
        if [first, last]
            .iter()
            .any(|&v| v == u32::MAX || matches!(v & !15, 0xa5a5a5a0 | 0x5a5a5a50))
        {
            return None;
        }
        // The first four octets and the remaining two are each stored
        // most significant octet first. The upper half of ADDR1 is unused.
        let [a, b, c, d] = first.to_be_bytes();
        let [e, f] = (last as u16).to_be_bytes();
        let address = [a, b, c, d, e, f];
        if a & 1 == 0 && address != [0; 6] {
            return Some(address);
        }
    }
    None
}
