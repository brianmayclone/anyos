//! Where the chip generations keep the fields of a ring entry.

pub const OWN: u32 = 1 << 31;
pub const LAST_ENTRY: u32 = 1 << 30;
const LENGTH: u32 = 0x3fff;
const CHECKSUM: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub rx_size: usize,
    pub tx_size: usize,
    /// Byte offsets inside a receive entry.
    pub rx_address: usize,
    pub rx_status: usize,
    whole: u32,
    error: u32,
}

/// Send entries of every chip start with the status and have the address here.
pub const TX_ADDRESS: usize = 8;
pub const TX_WHOLE: u32 = 0x3000_0000;

pub const GIGABIT: Layout = Layout {
    rx_size: 16,
    tx_size: 16,
    rx_address: 8,
    rx_status: 0,
    whole: 0x3000_0000,
    error: 1 << 21,
};

pub fn multigig(short_rx: bool, short_tx: bool) -> Layout {
    let (rx_size, rx_address, rx_status, whole, error) = if short_rx {
        (16, 0, 12, 0x3000_0000, 1 << 22)
    } else {
        (32, 16, 28, 0x0300_0000, 1 << 20)
    };
    let tx_size = if short_tx { 16 } else { 32 };
    Layout { rx_size, tx_size, rx_address, rx_status, whole, error }
}

impl Layout {
    /// Length of a complete, error-free frame without its checksum.
    pub fn frame(&self, status: u32) -> Option<usize> {
        let length = (status & LENGTH) as usize;
        (status & (OWN | self.error) == 0
            && status & self.whole == self.whole
            && length >= CHECKSUM + 14)
            .then(|| length - CHECKSUM)
    }
}
