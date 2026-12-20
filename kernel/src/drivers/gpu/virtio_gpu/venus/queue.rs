//! Bounded graphics queue self-test. All wire packets are generated here.
//! Failed calls retire the temporary context with all of its objects.
use super::Probe;

impl Probe {
    pub(super) fn queue_test(
        send: &mut impl FnMut(&[u32]) -> Option<[u32; 40]>,
        physical: u32,
    ) -> Option<()> {
        // Graphics family with timestamp support. The reply fits at most five
        // complete VkQueueFamilyProperties entries in the fixed 40-word read.
        let q = send(&[7, 1, physical, 0, 1, 0, 5, 5, 0])?;
        if q[..3] != [7, 1, 0] || q[3] > 5 || q[4] != q[3] || q[5] != 0 {
            return None;
        }
        let family = (0..q[3] as usize)
            .find(|i| q[6 + 6 * i] & 1 != 0 && q[7 + 6 * i] != 0 && q[8 + 6 * i] != 0)?
            as u32;
        let create = [
            11, 1, physical, 0, 1, 0, // vkCreateDevice, physical, pCreateInfo
            3, 0, 0, 0, 1, 1, 0, // type, chain, flags, queueCreateInfoCount, array
            2, 0, 0, 0, family, 1, 1, 0, 0x3f800000, // queue creation, one priority 1.0
            0, 0, 0, 0, 0, 0, 0, 0, // layers, extensions, features
            0, 0, 1, 0, 18, 0, // allocator, pointer, device ID
        ];
        let reply = send(&create)?;
        if reply[..6] != [11, 0, 1, 0, 18, 0] {
            return None;
        }
        let queue = [
            155, 1, 18, 0, 1, 0, // vkGetDeviceQueue2
            1000145003, 1, 0, 1000384005, 0, 0, 1, // structure types, timeline index 1
            0, family, 0, 1, 0, 19, 0, // queue 0 -> ID 19
        ];
        let reply = send(&queue)?;
        if reply[..5] != [155, 1, 0, 19, 0] {
            return None;
        }
        // Object IDs 18..23 live only in this disposable probe context.
        // Query the fence once before submission to check VK_NOT_READY.
        let fence = [35, 1, 18, 0, 1, 0, 8, 0, 0, 0, 0, 0, 1, 0, 20, 0];
        let reply = send(&fence)?;
        if reply[..6] != [35, 0, 1, 0, 20, 0] {
            return None;
        }
        let status = [38, 1, 18, 0, 20, 0];
        if send(&status)?[..2] != [38, 1] {
            return None;
        }
        // Query pool (two timestamps), command pool, one primary buffer.
        let query = send(&[47, 1, 18, 0, 1, 0, 11, 0, 0, 0, 2, 2, 0, 0, 0, 1, 0, 21, 0])?;
        if query[..6] != [47, 0, 1, 0, 21, 0] {
            return None;
        }
        let pool = send(&[85, 1, 18, 0, 1, 0, 39, 0, 0, 0, family, 0, 0, 1, 0, 22, 0])?;
        if pool[..6] != [85, 0, 1, 0, 22, 0] {
            return None;
        }
        let cmd = send(&[88, 1, 18, 0, 1, 0, 40, 0, 0, 22, 0, 0, 1, 1, 0, 23, 0])?;
        if cmd[..6] != [88, 0, 1, 0, 23, 0] {
            return None;
        }
        let begin = send(&[90, 1, 23, 0, 1, 0, 42, 0, 0, 1, 0, 0])?;
        if begin[..2] != [90, 0] {
            return None;
        }
        let end = send(&[
            129, 0, 23, 0, 21, 0, 0, 2, // vkCmdResetQueryPool
            130, 0, 23, 0, 1, 21, 0, 0, // vkCmdWriteTimestamp TOP
            130, 0, 23, 0, 0x2000, 21, 0, 1, // vkCmdWriteTimestamp BOTTOM
            91, 1, 23, 0, // vkEndCommandBuffer
        ])?;
        if end[..2] != [91, 0] {
            return None;
        }
        let reply = send(&[
            18, 1, 19, 0, 1, 1, 0, 4, 0, 0, 0, 0, 0, 0,
            0, // VkSubmitInfo and no wait semaphores
            1, 1, 0, 23, 0, // one command buffer
            0, 0, 0, 20, 0, // no signal semaphores and fence
        ])?;
        if reply[..2] != [18, 0] {
            return None;
        }
        for _ in 0..128 {
            match send(&status)?[..2] {
                [38, 0] => {
                    // 64-bit results with availability, 16 bytes per query.
                    let results = send(&[49, 1, 18, 0, 21, 0, 0, 2, 32, 0, 32, 0, 16, 0, 5])?;
                    send(&[
                        86, 0, 18, 0, 22, 0, 0, 0, 48, 0, 18, 0, 21, 0, 0, 0, 36, 0, 18, 0, 20, 0,
                        0, 0, 12, 0, 18, 0, 0, 0,
                    ])?;
                    if results[..4] != [49, 0, 32, 0] || results[6] == 0 || results[10] == 0 {
                        return None;
                    }
                    let ticks = |i: usize| (results[i] as u64) | ((results[i + 1] as u64) << 32);
                    crate::serial_verbose_println!(
                        "  Venus: graphics queue timestamps {} {}",
                        ticks(4),
                        ticks(8)
                    );
                    return Some(());
                }
                [38, 1] => {}
                _ => return None,
            }
        }
        None
    }
}
