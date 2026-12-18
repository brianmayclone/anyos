//! Streaming line input and buffered output for command-line tools.
//!
//! Tools such as `grep`, `sort` or `uniq` must work on inputs far larger than
//! RAM (multi-GB files, endless pipelines). Reading everything into one
//! buffer is therefore not an option: [`LineReader`] hands out one line at a
//! time from a fixed-size window, and [`OutBuf`] batches output into large
//! writes instead of one syscall per line.

use crate::fs;
use alloc::vec::Vec;

const READ_CHUNK: usize = 64 * 1024;

/// Reads a file descriptor (file, stdin, pipe) one line at a time.
///
/// Memory use is bounded by the longest line plus one read chunk.
pub struct LineReader {
    fd: u32,
    buf: Vec<u8>,
    start: usize,
    end: usize,
    eof: bool,
}

impl LineReader {
    /// Create a reader with the default 64 KiB window.
    pub fn new(fd: u32) -> Self {
        Self::with_capacity(fd, READ_CHUNK)
    }

    /// Create a reader with a custom window (min 4 KiB), e.g. when many
    /// readers are open at once during a merge.
    pub fn with_capacity(fd: u32, cap: usize) -> Self {
        let cap = cap.max(4096);
        LineReader {
            fd,
            buf: alloc::vec![0u8; cap],
            start: 0,
            end: 0,
            eof: false,
        }
    }

    /// Next line without its trailing `\n` (and `\r`), or `None` at EOF.
    /// The slice is valid until the next call.
    pub fn next_line(&mut self) -> Option<&[u8]> {
        let mut scanned = 0usize; // bytes after `start` already searched
        loop {
            if let Some(pos) = self.buf[self.start + scanned..self.end]
                .iter()
                .position(|&b| b == b'\n')
            {
                let line_start = self.start;
                let line_end = self.start + scanned + pos;
                self.start = line_end + 1;
                let mut e = line_end;
                if e > line_start && self.buf[e - 1] == b'\r' {
                    e -= 1;
                }
                return Some(&self.buf[line_start..e]);
            }
            scanned = self.end - self.start;

            if self.eof {
                if self.start < self.end {
                    let line_start = self.start;
                    let mut e = self.end;
                    self.start = self.end;
                    if e > line_start && self.buf[e - 1] == b'\r' {
                        e -= 1;
                    }
                    return Some(&self.buf[line_start..e]);
                }
                return None;
            }

            // Make room: slide the unread tail to the front, or grow when a
            // single line fills the whole window.
            if self.start > 0 {
                self.buf.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            }
            if self.end == self.buf.len() {
                let new_len = self.buf.len() * 2;
                self.buf.resize(new_len, 0);
            }
            let n = fs::read(self.fd, &mut self.buf[self.end..]);
            if n == 0 || n == u32::MAX {
                self.eof = true;
            } else {
                self.end += n as usize;
            }
        }
    }

    /// Fill `out` with raw bytes (for byte-oriented tools). Returns the
    /// number of bytes read, 0 at EOF.
    pub fn read_raw(&mut self, out: &mut [u8]) -> usize {
        if self.start < self.end {
            let n = (self.end - self.start).min(out.len());
            out[..n].copy_from_slice(&self.buf[self.start..self.start + n]);
            self.start += n;
            return n;
        }
        let n = fs::read(self.fd, out);
        if n == 0 || n == u32::MAX {
            0
        } else {
            n as usize
        }
    }
}

/// Buffered writer for a file descriptor. Flushes at 64 KiB and on drop.
pub struct OutBuf {
    fd: u32,
    buf: Vec<u8>,
}

impl OutBuf {
    /// Buffered output to `fd` (1 = stdout).
    pub fn new(fd: u32) -> Self {
        OutBuf {
            fd,
            buf: Vec::with_capacity(READ_CHUNK + 4096),
        }
    }

    /// Append raw bytes.
    pub fn write(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= READ_CHUNK {
            self.flush();
        }
    }

    /// Append `data` followed by a newline.
    pub fn write_line(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
        self.buf.push(b'\n');
        if self.buf.len() >= READ_CHUNK {
            self.flush();
        }
    }

    /// Write everything buffered so far.
    pub fn flush(&mut self) {
        let mut off = 0;
        while off < self.buf.len() {
            let n = fs::write(self.fd, &self.buf[off..]);
            if n == 0 || n == u32::MAX {
                break;
            }
            off += n as usize;
        }
        self.buf.clear();
    }
}

impl Drop for OutBuf {
    fn drop(&mut self) {
        self.flush();
    }
}
