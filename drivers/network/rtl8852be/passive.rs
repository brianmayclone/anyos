// SPDX-License-Identifier: MIT
//! RTL8852B 20 MHz receiver-only timing. Channel 14 requires a different
//! filter and modulation configuration. This list must never authorize TX.
pub(crate) const CHANNELS: core::ops::RangeInclusive<u8> = 1..=13;

/// Receiver sampling clock parameters, in register units.
/// Reference: Realtek rtw8852b_ctrl_sco_cck and rtw8852b_sco_mapping.
pub(crate) fn timing(channel: u8) -> Option<(u32, u32, u32)> {
    let sco = match channel {
        1 => 109,
        2..=6 => 108,
        7..=10 => 107,
        11..=13 => 106,
        _ => return None,
    };
    let (barker, cck) = [
        (0x1cfea, 0x27de3),
        (0x1d0e1, 0x27f35),
        (0x1d1d7, 0x28088),
        (0x1d2cd, 0x281da),
        (0x1d3c3, 0x2832d),
        (0x1d4b9, 0x2847f),
        (0x1d5b0, 0x285d2),
        (0x1d6a6, 0x28724),
        (0x1d79c, 0x28877),
        (0x1d892, 0x289c9),
        (0x1d988, 0x28b1c),
        (0x1da7f, 0x28c6e),
        (0x1db75, 0x28dc1),
    ][usize::from(channel - 1)];
    Some((barker, cck, sco))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_receiver_channels() {
        for channel in 0..=255 {
            assert_eq!(timing(channel).is_some(), CHANNELS.contains(&channel));
        }
        assert_eq!(timing(12), Some((0x1da7f, 0x28c6e, 106)));
        assert_eq!(timing(13), Some((0x1db75, 0x28dc1, 106)));
    }
}
