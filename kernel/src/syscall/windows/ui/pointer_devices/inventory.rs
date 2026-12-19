// SPDX-License-Identifier: MIT
//! POINTER_DEVICE_INFO has two native pointers and an inline WCHAR[520].
//! Serialize explicitly so a PE32 caller never sees native alignment padding.
pub(super) fn enumerate(
    mask: u64,
    compat: bool,
    capacity: Option<u32>,
    mut write: impl FnMut(usize, &[u8]) -> bool,
) -> Result<u32, u32> {
    let count = mask.count_ones();
    let Some(cap) = capacity else {
        return Ok(count);
    };
    if cap < count {
        return Err(122); // ERROR_INSUFFICIENT_BUFFER
    }
    let (size, handle, kind, cursor) = if compat {
        (1064, 4, 8, 16)
    } else {
        (1080, 8, 16, 32)
    };
    let mut pending = mask;
    let mut offset = 0;
    while pending != 0 {
        let bit = pending.trailing_zeros();
        pending &= pending - 1;
        let mut info = [0u8; 1080];
        // Use the same ID as WM_POINTERDEVICECHANGE. These touchpads feed
        // one logical cursor each and have no dedicated display.
        let id = (bit + 1).to_le_bytes();
        info[handle..handle + 4].copy_from_slice(&id);
        info[kind] = 4; // POINTER_DEVICE_TYPE_TOUCH_PAD
        info[cursor..cursor + 4].copy_from_slice(&id);
        info[cursor + 4] = 1;
        let label = if bit == 0 {
            "I2C HID Touchpad"
        } else {
            "USB HID Touchpad"
        };
        for (i, byte) in label.bytes().enumerate() {
            info[cursor + 6 + i * 2] = byte;
        }
        if !write(offset, &info[..size]) {
            return Err(998); // ERROR_NOACCESS
        }
        offset += size;
    }
    Ok(count)
}
