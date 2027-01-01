// SPDX-License-Identifier: MIT
//! Temperature sensors of the LM75 kind on the SMBus. They have no number that
//! says what they are, so their registers have to look like those of one.

/// The sensor sends the higher byte first. Its last four bits are always 0.
/// In 0.1 °C, within what such a sensor can measure.
pub(crate) fn temperature(raw: u16) -> Option<i32> {
    let value = raw.swap_bytes();
    if value & 15 != 0 {
        return None;
    }
    // In 1/16 °C with a sign
    let temperature = i32::from(value as i16 >> 4) * 10 / 16;
    (-550..=1250).contains(&temperature).then_some(temperature)
}

/// `read` gives a register as a word. Other chips may answer at the same
/// address, with registers of their own.
pub(crate) fn is_sensor(mut read: impl FnMut(u8) -> Option<u16>) -> bool {
    let mut check = || {
        temperature(read(0)?)?;
        // The highest bit of the settings is never set.
        if read(1)? & 0x80 != 0 {
            return None;
        }
        // The alarm ends at the first temperature and begins at the second.
        let (low, high) = (temperature(read(2)?)?, temperature(read(3)?)?);
        Some(high > 0 && low <= high)
    };
    check() == Some(true)
}
