//! What is plugged into a port. The controller only leaves requests here, and
//! somebody answers them later.
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) enum Speed {
    Full = 1,
    Low = 2,
    High = 3,
    Super = 4,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) enum Ask {
    /// `data` for the device, or room for so many bytes from it as `setup` says
    Control { setup: [u8; 8], data: Vec<u8> },
    Send { endpoint: u8, data: Vec<u8> },
    Receive { endpoint: u8, length: usize },
    /// Nobody waits for the request with this number any more.
    Cancel(u64),
    /// Start over with an endpoint that had refused something.
    Clear { endpoint: u8 },
    Reset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) enum Answer {
    Sent(usize),
    Received(Vec<u8>),
    /// The device refuses the request.
    Refused,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Device {
    pub speed: Speed,
    /// New requests with their numbers, in this order
    pub asks: Vec<(u64, Ask)>,
}

impl Device {
    pub fn new(speed: Speed) -> Self {
        Self { speed, asks: Vec::new() }
    }
}
