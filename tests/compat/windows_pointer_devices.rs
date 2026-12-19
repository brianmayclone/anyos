// SPDX-License-Identifier: MIT
//! Host-side ABI checks for the WXE touchpad inventory.
#[path = "../../kernel/src/syscall/windows/ui/pointer_devices/inventory.rs"]
mod inventory;

#[test]
fn size_query_and_small_buffers_never_write() {
    for compat in [false, true] {
        assert_eq!(
            inventory::enumerate(0, compat, Some(0), |_, _| panic!()),
            Ok(0)
        );
        assert_eq!(
            inventory::enumerate(9, compat, None, |_, _| panic!()),
            Ok(2)
        );
        assert_eq!(
            inventory::enumerate(9, compat, Some(1), |_, _| panic!()),
            Err(122)
        );
        assert_eq!(
            inventory::enumerate(9, compat, Some(2), |_, _| false),
            Err(998)
        );
    }
}

#[test]
fn touchpads_share_the_notification_ids_on_both_abis() {
    for (compat, stride, handle, kind, cursor) in [(true, 1064, 4, 8, 16), (false, 1080, 8, 16, 32)]
    {
        let mask = 1 | (1 << 32);
        let mut seen = 0;
        let result = inventory::enumerate(mask, compat, Some(3), |offset, bytes| {
            assert_eq!(bytes.len(), stride);
            assert_eq!(offset, seen * stride);
            let id = [1u32, 33][seen].to_le_bytes();
            assert_eq!(&bytes[handle..handle + 4], &id);
            assert_eq!(&bytes[cursor..cursor + 4], &id);
            assert_eq!(bytes[kind], 4);
            assert_eq!(bytes[cursor + 4], 1);
            let name = bytes[cursor + 6..]
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|v| *v != 0)
                .collect::<Vec<_>>();
            assert_eq!(
                String::from_utf16(&name).unwrap(),
                ["I2C HID Touchpad", "USB HID Touchpad"][seen]
            );
            seen += 1;
            true
        });
        assert_eq!(result, Ok(2));
        assert_eq!(seen, 2);
    }
}
