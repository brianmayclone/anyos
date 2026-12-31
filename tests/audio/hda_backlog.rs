// SPDX-License-Identifier: MIT
//! Host checks for HDA input DMA with one sequence number per stereo frame.
#[path = "../../drivers/audio/hda_backlog.rs"]
mod hda_backlog;

use hda_backlog::Cursor;

const RING: usize = 65536;

struct Source {
    frames: Vec<usize>,
    written: usize,
    consumed: usize,
    cursor: Cursor,
}

impl Source {
    fn new() -> Self {
        Self {
            frames: vec![usize::MAX; RING / 4],
            written: 0,
            consumed: 0,
            cursor: Cursor::new(0),
        }
    }

    fn advance(&mut self, bytes: usize) {
        for pos in (self.written..self.written + bytes).step_by(4) {
            self.frames[pos % RING / 4] = pos / 4;
        }
        self.written += bytes;
    }

    fn copy(&mut self, now: u32, limit: usize, expected: usize) {
        let (offset, count) = self.cursor.read(self.written % RING, now, limit);
        assert_eq!((offset, count), (self.consumed % RING, expected));
        for (i, &frame) in self.frames[offset / 4..(offset + count) / 4]
            .iter()
            .enumerate()
        {
            assert_eq!(frame, self.consumed / 4 + i);
        }
        self.consumed += count;
        assert_eq!(self.cursor.tail(), self.consumed % RING);
    }
}

#[test]
fn repeated_wraps_preserve_every_numbered_frame() {
    let mut source = Source::new();
    for now in 1..=80 {
        source.advance(3500);
        while source.consumed < source.written {
            let remaining = source.written - source.consumed;
            let contiguous = RING - source.consumed % RING;
            source.copy(now, 2048, remaining.min(contiguous).min(2048));
        }
    }
}

#[test]
fn capture_2783_discards_overwritten_remainder_before_copying_new_frames() {
    let mut source = Source::new();
    source.advance(45656);
    source.copy(1, 45656, 45656);
    // Reads 74 through 78. The last copy stops at the ring boundary.
    for (advance, count) in [
        (45312, 4096),
        (4072, 4096),
        (968, 4096),
        (1744, 4096),
        (1756, 3496),
    ] {
        source.advance(advance);
        source.copy(2, 4096, count);
    }
    assert_eq!(source.written - source.consumed, 33972);
    assert_eq!(source.cursor.tail(), 0);
    source.advance(58772);
    assert_eq!(source.written - source.consumed, 92744);
    assert_eq!(source.cursor.read(27208, 3, 4096), (27208, 0));
    assert_eq!(source.cursor.tail(), 27208);
    source.consumed = source.written;
    source.advance(1736);
    source.copy(4, 4096, 1736);
    source.advance(972);
    source.copy(5, 4096, 972);
}

#[test]
fn unread_remainder_counts_towards_safety_margin() {
    for backlog in [61440, 61444, 65532, 65536, 65540, 92744] {
        let mut cursor = Cursor::new(0);
        assert_eq!(cursor.read(37468, 1, 4096), (0, 4096));
        let head = (4096 + backlog) % RING;
        if backlog == 61440 {
            assert_eq!(cursor.read(head, 2, 4096), (4096, 4096));
            assert_eq!(cursor.tail(), 8192);
        } else {
            assert_eq!(cursor.read(head, 2, 4096), (head, 0));
            assert_eq!(cursor.tail(), head);
        }
    }
}

#[test]
fn age_limit_survives_clock_wrap_and_restarts_after_discard() {
    let start = u32::MAX - 100;
    let mut cursor = Cursor::new(start);
    let now = start.wrapping_add(300);
    assert_eq!(cursor.read(61440, now, 4096), (0, 4096));
    assert_eq!(cursor.read(62040, now + 301, 4096), (62040, 0));
    assert_eq!(cursor.tail(), 62040);
    assert_eq!(cursor.read(63064, now + 302, 4096), (62040, 1024));
}
