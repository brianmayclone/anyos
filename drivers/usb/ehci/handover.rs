//! Taking the controller from the firmware.

/// Take the controller from the firmware (EHCI 1.0, 5.1). `read` and `write`
/// reach its PCI settings. False if the firmware did not let go; it is then
/// told that it no longer owns the controller.
pub fn take_over(
    first: u8,
    mut read: impl FnMut(u8) -> u32,
    mut write: impl FnMut(u8, u32),
    mut pause_10ms: impl FnMut(),
) -> bool {
    const FIRMWARE: u32 = 1 << 16;
    const SYSTEM: u32 = 1 << 24;
    let mut at = first;
    let mut polite = true;
    // The list has at most 48 entries, a broken one can be a ring.
    for _ in 0..48 {
        if at < 0x40 || at & 3 != 0 || at > 0xf8 {
            break;
        }
        let head = read(at);
        if head == u32::MAX {
            break;
        }
        if head & 0xff == 1 {
            if head & FIRMWARE != 0 {
                write(at, head | SYSTEM);
                polite = (0..100).any(|_| {
                    if read(at) & FIRMWARE == 0 {
                        return true;
                    }
                    pause_10ms();
                    false
                });
                if !polite {
                    write(at, read(at) & !FIRMWARE | SYSTEM);
                }
            }
            // No more interrupts to the firmware, and clear the old ones.
            write(at + 4, 7 << 29);
        }
        at = (head >> 8) as u8;
    }
    polite
}
