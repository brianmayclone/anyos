// SPDX-License-Identifier: MIT
//! The transfers of an SMBus host controller, on its registers alone. Intel and
//! AMD share the layout. Tests put a model behind `Io`.

const STATUS: u16 = 0;
const CONTROL: u16 = 2;
const COMMAND: u16 = 3;
const ADDRESS: u16 = 4;
const DATA0: u16 = 5;
const DATA1: u16 = 6;
const BLOCK: u16 = 7;
/// Intel only
#[allow(dead_code)]
const NOTICE: u16 = 16;
/// Intel only
const EXTRA: u16 = 13;

// STATUS. Writing a one clears a bit.
const BUSY: u8 = 1;
const DONE: u8 = 2;
const ERRORS: u8 = 0x1c;
/// Reading STATUS claims the controller, for firmware that asks for it. The
/// reading that did so finds the bit still clear.
const CLAIMED: u8 = 0x40;
const BYTE_DONE: u8 = 0x80;
const ALL: u8 = DONE | ERRORS | BYTE_DONE;

// CONTROL
const KILL: u8 = 2;
const START: u8 = 0x40;
const KIND_BYTE: u8 = 2 << 2;
const KIND_WORD: u8 = 3 << 2;
const KIND_BLOCK: u8 = 5 << 2;

// EXTRA
const CHECKSUM: u8 = 1;
/// All bytes of a block go through a buffer instead of one after the other.
const BUFFER: u8 = 2;

/// The most that a block carries
pub(crate) const LONGEST: usize = 32;

pub(crate) trait Io {
    fn read(&mut self, register: u16) -> u8;
    fn write(&mut self, register: u16, value: u8);
    /// Between two looks at the status. False when it has taken too long.
    fn wait(&mut self) -> bool;
    /// The same while only a claim is in the way. Ends early enough for a
    /// transfer afterwards.
    fn wait_for_claim(&mut self) -> bool;
}

pub(crate) struct Host<'a, T> {
    pub io: &'a mut T,
    pub intel: bool,
}

impl<T: Io> Host<'_, T> {
    pub fn quick_write(&mut self, address: u8) -> Option<()> {
        self.run(address << 1, None, 0, |_| Some(()), |_| Some(()))
    }
    pub fn read_byte(&mut self, address: u8, command: u8) -> Option<u8> {
        self.run(address << 1 | 1, Some(command), KIND_BYTE, |_| Some(()), |io| Some(io.read(DATA0)))
    }
    pub fn write_byte(&mut self, address: u8, command: u8, value: u8) -> Option<()> {
        let fill = |io: &mut T| Some(io.write(DATA0, value));
        self.run(address << 1, Some(command), KIND_BYTE, fill, |_| Some(()))
    }
    pub fn read_word(&mut self, address: u8, command: u8) -> Option<u16> {
        let take = |io: &mut T| Some(u16::from_le_bytes([io.read(DATA0), io.read(DATA1)]));
        self.run(address << 1 | 1, Some(command), KIND_WORD, |_| Some(()), take)
    }
    /// The device says how many bytes there are. What does not fit is dropped.
    pub fn read_block(&mut self, address: u8, command: u8, bytes: &mut [u8]) -> Option<usize> {
        let intel = self.intel;
        let take = |io: &mut T| {
            let there = usize::from(io.read(DATA0));
            if !(1..=LONGEST).contains(&there) {
                return None;
            }
            // Reading CONTROL goes back to the begin of the buffer.
            io.read(CONTROL);
            let count = there.min(bytes.len());
            bytes[..count].fill_with(|| io.read(BLOCK));
            Some(count)
        };
        self.run(address << 1 | 1, Some(command), KIND_BLOCK, |io| buffer(io, intel), take)
    }
    pub fn write_block(&mut self, address: u8, command: u8, bytes: &[u8]) -> Option<()> {
        if !(1..=LONGEST).contains(&bytes.len()) {
            return None;
        }
        let intel = self.intel;
        let fill = |io: &mut T| {
            buffer(io, intel)?;
            io.write(DATA0, bytes.len() as u8);
            io.read(CONTROL);
            bytes.iter().for_each(|byte| io.write(BLOCK, *byte));
            Some(())
        };
        self.run(address << 1, Some(command), KIND_BLOCK, fill, |_| Some(()))
    }

    /// Takes a device's notice that it has something to say. Until then the
    /// controller refuses the next one, and the device keeps trying.
    #[allow(dead_code)]
    pub fn take_notice(&mut self) {
        if self.intel && self.io.read(NOTICE) & 1 != 0 {
            self.io.write(NOTICE, 1);
        }
    }

    fn run<R>(
        &mut self,
        address: u8,
        command: Option<u8>,
        kind: u8,
        fill: impl FnOnce(&mut T) -> Option<()>,
        take: impl FnOnce(&mut T) -> Option<R>,
    ) -> Option<R> {
        let io = &mut *self.io;
        let mut ours = false;
        loop {
            let status = io.read(STATUS);
            // Any of these readings may be the one that claims it.
            ours |= status & CLAIMED == 0;
            if status & BUSY != 0 {
                if !io.wait() {
                    // Whoever is at work keeps its transfer, and its claim.
                    if ours {
                        io.write(STATUS, CLAIMED);
                    }
                    return None;
                }
            } else if ours || !io.wait_for_claim() {
                // Firmware may leave a claim behind for good. Such a one ends
                // with this transfer, so the next does not wait again.
                break;
            }
        }
        io.write(STATUS, ALL);
        io.write(ADDRESS, address);
        if let Some(command) = command {
            io.write(COMMAND, command);
        }
        let mut result = None;
        if fill(io).is_some() {
            io.write(CONTROL, kind | START);
            if finish(io) {
                result = take(io);
            }
        }
        if self.intel && kind == KIND_BLOCK {
            // Firmware does not expect the buffer.
            let old = io.read(EXTRA);
            io.write(EXTRA, old & !(BUFFER | CHECKSUM));
        }
        io.write(STATUS, ALL | CLAIMED);
        result
    }
}

fn buffer(io: &mut impl Io, intel: bool) -> Option<()> {
    if !intel {
        // It has nothing but the buffer.
        return Some(());
    }
    let old = io.read(EXTRA);
    io.write(EXTRA, old & !CHECKSUM | BUFFER);
    // Controllers from before 2002 do not have it.
    (io.read(EXTRA) & BUFFER != 0).then_some(())
}

/// Waits for the end of a transfer. True if it went well.
fn finish(io: &mut impl Io) -> bool {
    loop {
        let status = io.read(STATUS);
        if status & BUSY == 0 && status & (DONE | ERRORS) != 0 {
            return status & ERRORS == 0;
        }
        if !io.wait() {
            break;
        }
    }
    // Without this it would stay busy for everyone.
    io.write(CONTROL, KILL);
    for _ in 0..1000 {
        if io.read(STATUS) & BUSY == 0 {
            break;
        }
    }
    io.write(CONTROL, 0);
    false
}
