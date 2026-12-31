//! Endpoint scheduling shared by HID and polled CDC receive queues.

/// xHCI uses log2(microframes) even for low/full-speed interrupt endpoints.
/// High/super-speed descriptors already encode the one-based exponent.
pub(super) fn interval(high_speed: bool, b_interval: u8) -> Option<u32> {
    match (high_speed, b_interval) {
        (_, 0) | (true, 17..) => None,
        (true, n) => Some((n - 1) as u32),
        (false, n) => Some(n.ilog2() + 3),
    }
}

/// One controller-owned receive buffer per endpoint. Port changes and
/// unrelated command completions must not consume or overwrite its result.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Receive {
    #[default]
    Idle,
    Waiting {
        trb: u64,
        bytes: usize,
    },
    Ready(usize),
    /// Ended by Stop Endpoint after so many bytes
    Stopped(usize),
    Failed,
}

/// 4.6.9: the report about a request that Stop Endpoint ended. Its length is
/// what the device did not take or send. The other codes for a stop carry no
/// such length, and count as failed.
pub(super) const CC_STOPPED: u8 = 26;

impl Receive {
    pub(super) fn stopped(&mut self, ptr: u64, residual: usize) {
        if let Self::Waiting { trb, bytes } = *self {
            if ptr == trb && residual <= bytes {
                *self = Self::Stopped(bytes - residual);
            }
        }
    }

    pub(super) fn complete(&mut self, ptr: u64, residual: usize, success: bool) {
        if let Self::Waiting { trb, bytes } = *self {
            if ptr == trb {
                *self = if success && residual <= bytes {
                    Self::Ready(bytes - residual)
                } else {
                    Self::Failed
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_to_xhci_periods() {
        assert_eq!(interval(false, 1), Some(3));
        assert_eq!(interval(false, 10), Some(6));
        assert_eq!(interval(false, 255), Some(10));
        assert_eq!(interval(true, 1), Some(0));
        assert_eq!(interval(true, 16), Some(15));
        assert_eq!(interval(true, 17), None);
        assert_eq!(interval(false, 0), None);
    }
    #[test]
    fn delayed_and_short_transfers() {
        let waiting = Receive::Waiting { trb: 32, bytes: 64 };
        let mut r = waiting;
        r.complete(16, 0, true);
        assert_eq!(r, waiting);
        r.complete(32, 58, true);
        r.complete(32, 0, false);
        assert_eq!(r, Receive::Ready(6));
        r = waiting;
        r.complete(32, 65, true);
        assert_eq!(r, Receive::Failed);
    }
    #[test]
    fn a_stop_tells_how_much_was_taken() {
        let waiting = Receive::Waiting { trb: 32, bytes: 4096 };
        for (ptr, residual, expected) in [
            (32, 4096, Receive::Stopped(0)),
            (32, 3584, Receive::Stopped(512)),
            (32, 0, Receive::Stopped(4096)),
            (32, 4097, waiting),
            (16, 0, waiting),
        ] {
            let mut r = waiting;
            r.stopped(ptr, residual);
            assert_eq!(r, expected);
        }
        let mut r = Receive::Ready(4096);
        r.stopped(32, 4096);
        assert_eq!(r, Receive::Ready(4096));
    }
}
