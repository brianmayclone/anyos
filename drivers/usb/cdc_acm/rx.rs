//! Buffer whole serial completions. Never consume a controller packet
//! unless all of its bytes can be retained for the next tty read.
const SIZE: usize = 4096;

/// Keep xHCI requests stable across asynchronous rearming. A single
/// 64-byte packet every 10 ms cannot sustain 115200 baud at 8N1.
pub(super) fn transfer_size(max_packet: usize, xhci: bool) -> Option<usize> {
    if !(1..=1024).contains(&max_packet) {
        return None;
    }
    Some(if xhci {
        256usize.div_ceil(max_packet) * max_packet
    } else {
        max_packet
    })
}

pub(super) struct RxRingBuffer {
    data: [u8; SIZE],
    tail: usize,
    used: usize,
}

impl RxRingBuffer {
    pub(super) const fn new() -> Self {
        Self {
            data: [0; SIZE],
            tail: 0,
            used: 0,
        }
    }

    pub(super) fn ready(&self, packet: usize) -> bool {
        (1..=1024).contains(&packet) && packet <= SIZE - self.used
    }

    pub(super) fn complete(&mut self, packet: &[u8], result: Result<usize, &'static str>) {
        let Ok(n) = result else { return };
        if n == 0 || n > packet.len() || n > SIZE - self.used {
            return;
        }
        let head = (self.tail + self.used) % SIZE;
        let first = n.min(SIZE - head);
        self.data[head..head + first].copy_from_slice(&packet[..first]);
        self.data[..n - first].copy_from_slice(&packet[first..n]);
        self.used += n;
    }

    pub(super) fn read_into(&mut self, buf: &mut [u8]) -> usize {
        let n = buf.len().min(self.used);
        let first = n.min(SIZE - self.tail);
        buf[..first].copy_from_slice(&self.data[self.tail..self.tail + first]);
        buf[first..n].copy_from_slice(&self.data[..n - first]);
        self.tail = (self.tail + n) % SIZE;
        self.used -= n;
        n
    }
}
