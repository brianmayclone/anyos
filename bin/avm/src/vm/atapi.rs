//! Secondary IDE channel. The master is a read-only ATAPI CD/DVD-ROM.
//! PACKET requests are 12 bytes. A READ may span many bounded PIO phases.
use super::{
    read_storage, write_ide_ascii, write_ide_word, Background, IdeStorage, Job, Work, STATUS_BSY,
    STATUS_DRDY, STATUS_DRQ, STATUS_ERR,
};
use alloc::vec::Vec;

pub(super) const DATA: u16 = 0x170;
pub(super) const CONTROL: u16 = 0x376;
const BLOCK: usize = 2048;
const READ_AHEAD: usize = 32 * BLOCK;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Atapi {
    pub(super) media: IdeStorage,
    registers: [u8; 8],
    control: u8,
    identify: bool,
    packet: Vec<u8>,
    phase: Vec<u8>,
    cached: Vec<u8>,
    cache_start: usize,
    reader: Background,
    /// The last read failed. Try again without the blocks ahead.
    exact: bool,
    index: usize,
    offset: usize,
    remaining: usize,
    limit: usize,
    sense: (u8, u8),
    locked: bool,
    changed: bool,
    /// The guest removed a medium.
    pub(super) ejected: bool,
    event: u8,
    pub(super) irq: bool,
}

impl Atapi {
    pub(super) fn new(media: IdeStorage) -> Self {
        let mut cd = Self {
            media,
            registers: [0; 8],
            control: 0,
            identify: false,
            packet: Vec::new(),
            phase: Vec::new(),
            cached: Vec::new(),
            cache_start: 0,
            reader: Background::DVD,
            exact: false,
            index: 0,
            offset: 0,
            remaining: 0,
            limit: 0,
            sense: (0, 0),
            locked: false,
            changed: false,
            ejected: false,
            event: 0,
            irq: false,
        };
        cd.reset();
        cd
    }
    fn reset(&mut self) {
        self.settle();
        self.identify = false;
        self.locked = false;
        self.cached.clear();
        self.packet.clear();
        self.phase.clear();
        self.irq = false;
        self.remaining = 0;
        self.index = 0;
        self.registers = [0, 1, 1, 1, 0x14, 0xeb, 0xa0, STATUS_DRDY];
    }

    pub(super) fn busy(&self) -> bool {
        self.reader.busy()
    }

    /// Wait for the background and forget its result.
    pub(super) fn settle(&mut self) {
        if let Some(job) = self.reader.settle() {
            self.media = job.storage;
            self.exact = false;
        }
    }

    /// Continue the command once its data is there.
    pub(super) fn poll(&mut self) {
        let Some(job) = self.reader.take() else { return };
        self.media = job.storage;
        if let (Work::Read(at), true) = (job.work, job.ok) {
            self.cached = job.data;
            self.cache_start = at;
        } else if self.exact {
            self.exact = false;
            self.fail(3, 0x11);
            return;
        } else {
            self.exact = true;
        }
        self.next_phase();
    }

    fn blocks(&self) -> usize {
        self.media.sectors() as usize / 4
    }
    fn selected(&self) -> bool {
        self.registers[6] & 0x10 == 0 && !matches!(self.media, IdeStorage::None)
    }

    /// Import discs are transient. The host cannot overwrite configured
    /// media, an in-flight reply, or a mounted volume locked by a guest.
    pub(super) fn insert(&mut self, data: Vec<u8>) -> bool {
        if data.is_empty()
            || !data.len().is_multiple_of(BLOCK)
            || !matches!(self.media, IdeStorage::Memory(_))
            || self.locked
            || self.registers[7] & STATUS_DRQ != 0
        {
            return false;
        }
        self.exchange(data);
        true
    }

    fn exchange(&mut self, data: Vec<u8>) {
        self.event = if data.is_empty() { 3 } else { 2 };
        if let IdeStorage::File { fd, .. } = self.media {
            anyos_std::fs::close(fd);
            super::background::rest();
        }
        self.media = IdeStorage::Memory(data);
        self.cached.clear();
        self.phase.clear();
        self.changed = true;
    }

    // nIEN masks the line while retaining the completion. The regular
    // status register consumes the request. Alternate status preserves it.
    pub(super) fn pending_irq(&self) -> bool {
        self.irq && self.control & 2 == 0
    }

    fn signal(&mut self) {
        self.irq = true;
    }
    pub(super) fn read(&mut self, port: u16, width: usize) -> u32 {
        if port == DATA + 6 {
            return self.registers[6] as u32;
        }
        if !self.selected() {
            return 0;
        }
        if port == DATA + 7 {
            self.irq = false;
        }
        if port == CONTROL {
            return self.registers[7] as u32;
        }
        if port != DATA {
            return self.registers[(port - DATA) as usize] as u32;
        }
        let mut result = [0; 4];
        self.read_data(&mut result[..width.min(4)]);
        u32::from_le_bytes(result)
    }
    // REP INSW/INSD can copy a whole phase in one operation. Handle requests
    // split by the monitor's page boundaries and pad short replies with zeros.
    pub(super) fn read_data(&mut self, mut out: &mut [u8]) {
        while !out.is_empty()
            && self.selected()
            && self.registers[7] & STATUS_DRQ != 0
            && self.registers[2] == 2
        {
            let n = out.len().min(self.phase.len().saturating_sub(self.index));
            if n == 0 {
                break;
            }
            out[..n].copy_from_slice(&self.phase[self.index..self.index + n]);
            self.index += n;
            out = &mut out[n..];
            if self.index == self.phase.len() {
                if self.identify {
                    // IDENTIFY PACKET DEVICE uses ordinary ATA PIO data-in.
                    // Only PACKET commands have a separate status phase.
                    self.identify = false;
                    self.registers[7] = STATUS_DRDY;
                } else {
                    self.next_phase();
                }
            }
        }
        out.fill(0);
    }
    pub(super) fn write(&mut self, port: u16, data: u32, width: usize) {
        let byte = data as u8;
        if port == CONTROL {
            if byte & 4 != 0 || self.control & 4 != 0 {
                self.reset();
            }
            self.control = byte;
            return;
        }
        if port == DATA + 6 {
            self.registers[6] = byte;
            return;
        }
        if !self.selected() {
            return;
        }
        // Only a reset interrupts a drive that is reading.
        if self.reader.busy() && (port != DATA + 7 || byte != 8) {
            return;
        }
        if port == DATA {
            if self.registers[7] & STATUS_DRQ == 0 || self.registers[2] != 1 {
                return;
            }
            let n = width.min(4).min(12 - self.packet.len());
            self.packet.extend_from_slice(&data.to_le_bytes()[..n]);
            if self.packet.len() == 12 {
                let cmd: [u8; 12] = self.packet[..].try_into().unwrap();
                self.packet.clear();
                self.command(cmd);
            }
        } else if port == DATA + 7 {
            self.irq = false;
            self.registers[1] = 0;
            self.identify = byte == 0xa1;
            self.remaining = 0;
            match byte {
                0x08 | 0x90 => self.reset(),
                0xec => {
                    self.reset();
                    self.fail(5, 0x20);
                }
                0xa1 => {
                    let mut id = alloc::vec![0;512];
                    write_ide_word(&mut id, 0, 0x8580);
                    write_ide_ascii(&mut id, 10, 10, "AVM00001");
                    write_ide_ascii(&mut id, 23, 4, "1.0");
                    write_ide_ascii(&mut id, 27, 20, "anyOS AVM DVD-ROM");
                    write_ide_word(&mut id, 49, 1 << 9);
                    write_ide_word(&mut id, 80, 0x003e);
                    self.reply(id, 512);
                }
                0xa0 => {
                    self.limit =
                        match u16::from_le_bytes([self.registers[4], self.registers[5]]) & !1 {
                            0 => 65534,
                            v => v as usize,
                        };
                    self.packet.clear();
                    self.phase.clear();
                    self.registers[2] = 1;
                    self.registers[7] = STATUS_DRDY | STATUS_DRQ;
                }
                0xef => self.finish(),
                _ => self.fail(5, 0x20),
            }
        } else {
            self.registers[(port - DATA) as usize] = byte;
        }
    }
    fn finish(&mut self) {
        self.remaining = 0;
        self.registers[2] = 3;
        self.registers[7] = STATUS_DRDY;
        self.signal();
    }
    fn fail(&mut self, key: u8, asc: u8) {
        self.sense = (key, asc);
        self.finish();
        self.registers[1] = (key << 4) | 4;
        self.registers[7] |= STATUS_ERR;
    }
    fn begin(&mut self) {
        self.index = 0;
        self.registers[2] = 2;
        self.registers[4..6].copy_from_slice(&(self.phase.len() as u16).to_le_bytes());
        self.registers[7] = STATUS_DRDY | STATUS_DRQ;
        self.signal();
    }
    fn reply(&mut self, mut data: Vec<u8>, requested: usize) {
        data.truncate(requested);
        if data.is_empty() {
            self.finish();
            return;
        }
        self.phase = data;
        self.begin();
    }
    // Both ISO files and read-only block media benefit from coalescing
    // sequential firmware reads. Never fail a sector solely because a
    // speculatively fetched neighbour could not be read.
    // None while the background reads.
    fn fill_phase(&mut self, count: usize) -> Option<bool> {
        let start = self.offset;
        let end = start + count;
        self.phase.resize(count, 0);
        if start < self.cache_start || end > self.cache_start + self.cached.len() {
            let aligned = start / BLOCK * BLOCK;
            let limit = self.blocks() * BLOCK;
            let last = end.next_multiple_of(BLOCK);
            let ahead = if self.exact { last } else { last.max(aligned + READ_AHEAD) }.min(limit);
            if self.media.slow() {
                let (storage, mut data) = (self.media.lend(), core::mem::take(&mut self.cached));
                data.resize(ahead - aligned, 0);
                self.reader.submit(Job { storage, work: Work::Read(aligned), data, flush: false, ok: false });
                return None;
            }
            self.cached.resize(ahead - aligned, 0);
            if !read_storage(&mut self.media, aligned, ahead, &mut self.cached) {
                self.cached.clear();
                return Some(read_storage(&mut self.media, start, end, &mut self.phase));
            }
            self.cache_start = aligned;
        }
        self.phase
            .copy_from_slice(&self.cached[start - self.cache_start..end - self.cache_start]);
        self.exact = false;
        Some(true)
    }

    fn next_phase(&mut self) {
        if self.remaining == 0 {
            self.finish();
            return;
        }
        let count = self.remaining.min(self.limit);
        match self.fill_phase(count) {
            Some(true) => {}
            Some(false) => return self.fail(3, 0x11),
            None => {
                self.registers[7] = STATUS_BSY;
                return;
            }
        }
        self.offset += count;
        self.remaining -= count;
        self.begin();
    }
    fn command(&mut self, c: [u8; 12]) {
        let allocation = u16::from_be_bytes([c[7], c[8]]) as usize;
        let blocks = self.blocks() as u32;
        match c[0] {
            // GET EVENT STATUS NOTIFICATION, polled media class.
            // INQUIRY, REQUEST SENSE and GESN may precede UNIT ATTENTION.
            0x4a => {
                if c[1] & 1 == 0 {
                    self.fail(5, 0x24);
                } else if c[4] & 0x10 == 0 {
                    self.reply(alloc::vec![0, 2, 0x80, 0x10], allocation);
                } else {
                    let status = if blocks > 0 { 2 } else { 0 };
                    let event = self.event;
                    if allocation >= 8 {
                        self.event = 0;
                    }
                    self.reply(alloc::vec![0, 6, 4, 0x10, event, status, 0, 0], allocation);
                }
            }
            0x03 => {
                let mut data = alloc::vec![0;18];
                data[0] = 0x70;
                data[2] = self.sense.0;
                data[7] = 10;
                data[12] = self.sense.1;
                self.sense = (0, 0);
                self.reply(data, c[4] as usize);
            }
            0x12 => {
                let mut data = alloc::vec![0;36];
                data[..5].copy_from_slice(&[5, 0x80, 5, 2, 31]);
                data[8..].copy_from_slice(b"anyOS   AVM DVD-ROM     1.0 ");
                self.reply(data, c[4] as usize);
            }
            _ if self.changed => {
                self.changed = false;
                self.fail(6, 0x28);
            }
            0x1e => {
                self.locked = c[4] & 1 != 0;
                self.finish();
            }
            0x1b => {
                let removable =
                    matches!(self.media, IdeStorage::Memory(_) | IdeStorage::File { .. });
                if c[4] & 3 == 2 && blocks != 0 && removable {
                    if self.locked {
                        self.fail(5, 0x53);
                        return;
                    }
                    self.exchange(Vec::new());
                    self.ejected = true;
                }
                self.finish();
            }
            0x00 | 0x25 | 0x28 | 0xa8 | 0x43 | 0x35 if blocks == 0 => self.fail(2, 0x3a),
            0x00 | 0x35 => self.finish(),
            0x25 => {
                let mut data = alloc::vec![0;8];
                data[..4].copy_from_slice(&(blocks - 1).to_be_bytes());
                data[4..].copy_from_slice(&(BLOCK as u32).to_be_bytes());
                self.reply(data, 8);
            }
            0x28 | 0xa8 => {
                let lba = u32::from_be_bytes(c[2..6].try_into().unwrap());
                let count = if c[0] == 0x28 {
                    allocation as u32
                } else {
                    u32::from_be_bytes(c[6..10].try_into().unwrap())
                };
                if lba.checked_add(count).is_none_or(|end| end > blocks) {
                    self.fail(5, 0x21);
                    return;
                }
                self.offset = lba as usize * BLOCK;
                self.remaining = count as usize * BLOCK;
                self.next_phase();
            }
            0x43 => {
                // One data track, first session, followed by the lead-out.
                let format = c[2] & 15;
                if format > 1 {
                    self.fail(5, 0x24);
                    return;
                }
                let mut data = alloc::vec![0;20];
                data[..4].copy_from_slice(&[0, 18, 1, 1]);
                for (n, (track, lba)) in [(1, 0), (0xaa, blocks)].into_iter().enumerate() {
                    let start = 4 + 8 * n;
                    data[start + 1] = 0x14;
                    data[start + 2] = track;
                    let address = if c[1] & 2 == 0 {
                        lba.to_be_bytes()
                    } else {
                        let f = lba + 150;
                        [0, (f / 4500) as u8, ((f / 75) % 60) as u8, (f % 75) as u8]
                    };
                    data[start + 4..start + 8].copy_from_slice(&address);
                }
                if format == 1 {
                    data.truncate(12);
                    data[1] = 10;
                }
                self.reply(data, allocation);
            }
            0x46 => self.reply(alloc::vec![0, 0, 0, 4, 0, 0, 0, 0x10], allocation),
            0x5a => self.reply(alloc::vec![0, 6, 0, 0x80, 0, 0, 0, 0], allocation),
            0x2a | 0xaa => self.fail(7, 0x27),
            _ => self.fail(5, 0x20),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drive() -> Atapi {
        let mut bytes = alloc::vec![0;64*BLOCK];
        bytes[17 * BLOCK..17 * BLOCK + 7].copy_from_slice(b"\0CD001\x01");
        bytes[18 * BLOCK..19 * BLOCK].fill(42);
        Atapi::new(IdeStorage::Memory(bytes))
    }
    fn packet(drive: &mut Atapi, data: [u8; 12], limit: u16) {
        drive.write(DATA + 4, limit as u32, 1);
        drive.write(DATA + 5, (limit >> 8) as u32, 1);
        drive.write(DATA + 7, 0xa0, 1);
        assert_eq!(drive.read(DATA + 2, 1), 1);
        for pair in data.chunks_exact(2) {
            drive.write(DATA, u16::from_le_bytes(pair.try_into().unwrap()) as u32, 2);
        }
    }
    #[test]
    fn removable_dvd_reports_empty_insertion_lock_and_ejection() {
        let mut d = Atapi::new(IdeStorage::Memory(Vec::new()));
        let capacity = [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let event = [0x4a, 1, 0, 0, 16, 0, 0, 0, 8, 0, 0, 0];
        packet(&mut d, capacity, 2048);
        assert_eq!(d.sense, (2, 0x3a));
        assert!(d.insert(alloc::vec![0; 2 * BLOCK]));
        packet(&mut d, event, 2048);
        assert!(!d.insert(alloc::vec![0; BLOCK]));
        let mut bytes = [0; 8];
        d.read_data(&mut bytes);
        assert_eq!(bytes, [0, 6, 4, 16, 2, 2, 0, 0]);
        packet(&mut d, [0; 12], 2048);
        assert_eq!(d.sense, (6, 0x28));
        packet(&mut d, capacity, 2048);
        d.read_data(&mut bytes);
        assert_eq!(bytes, [0, 0, 0, 1, 0, 0, 8, 0]);
        packet(&mut d, [0x1e, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0], 2048);
        assert!(!d.insert(alloc::vec![0; BLOCK]));
        let eject = [0x1b, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0];
        packet(&mut d, eject, 2048);
        assert_eq!((d.sense, d.ejected, d.blocks()), ((5, 0x53), false, 2));
        packet(&mut d, [0x1e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 2048);
        packet(&mut d, eject, 2048);
        assert_eq!((d.ejected, d.blocks()), (true, 0));
        packet(&mut d, event, 2048);
        d.read_data(&mut bytes);
        assert_eq!(bytes, [0, 6, 4, 16, 3, 0, 0, 0]);
    }

    #[test]
    fn mask_does_not_discard_packet_completion() {
        let mut d = drive();
        d.write(CONTROL, 2, 1);
        packet(&mut d, [0; 12], 2048);
        assert!(!d.pending_irq());
        assert_eq!(d.read(CONTROL, 1), STATUS_DRDY as u32);
        d.write(CONTROL, 0, 1);
        assert!(d.pending_irq());
        d.write(CONTROL, 2, 1);
        assert_eq!(d.read(DATA + 7, 1), STATUS_DRDY as u32);
        d.write(CONTROL, 0, 1);
        assert!(!d.pending_irq());
    }

    #[test]
    fn identify_signals_once_but_packet_has_a_final_status_irq() {
        let mut d = drive();
        d.write(DATA + 7, 0xa1, 1);
        assert!(d.pending_irq());
        d.read(DATA + 7, 1);
        d.read_data(&mut [0; 512]);
        assert!(!d.pending_irq());
        assert_eq!(d.read(CONTROL, 1), STATUS_DRDY as u32);
        packet(&mut d, [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 2048);
        assert!(d.pending_irq());
        d.read(DATA + 7, 1);
        assert!(!d.pending_irq());
        d.read_data(&mut [0; 8]);
        assert!(d.pending_irq());
        assert_eq!(d.read(DATA + 2, 1), 3);
    }

    #[test]
    fn reset_identify_inquiry_capacity() {
        let mut d = drive();
        d.write(CONTROL, 4, 1);
        d.write(CONTROL, 0, 1);
        assert_eq!(d.read(DATA + 4, 1), 0x14);
        assert_eq!(d.read(DATA + 5, 1), 0xeb);
        d.write(DATA + 7, 0xec, 1);
        assert_ne!(d.read(DATA + 7, 1) & 1, 0);
        d.write(DATA + 7, 0xa1, 1);
        assert_eq!(d.read(DATA, 2), 0x8580);
        for _ in 1..256 {
            d.read(DATA, 2);
        }
        packet(&mut d, [0x12, 0, 0, 0, 36, 0, 0, 0, 0, 0, 0, 0], 2048);
        assert_eq!(d.read(DATA, 2), 0x8005);
        for _ in 1..18 {
            d.read(DATA, 2);
        }
        packet(&mut d, [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 2048);
        assert_eq!(d.read(DATA, 4).swap_bytes(), 63);
        assert_eq!(d.read(DATA, 4).swap_bytes(), 2048);
    }
    #[test]
    fn boot_record_and_multiphase_read() {
        let mut d = drive();
        packet(&mut d, [0x28, 0, 0, 0, 0, 17, 0, 0, 2, 0, 0, 0], 1024);
        let mut out = Vec::new();
        for _ in 0..4 {
            assert!(d.irq);
            assert_eq!(d.read(DATA + 7, 1), 0x48);
            assert!(!d.irq);
            assert_eq!(d.read(DATA + 5, 1), 4);
            for _ in 0..256 {
                out.extend_from_slice(&d.read(DATA, 4).to_le_bytes());
            }
        }
        assert_eq!(&out[1..6], b"CD001");
        assert!(out[BLOCK..].iter().all(|v| *v == 42));
        assert_eq!(d.read(DATA + 2, 1), 3);
        assert_eq!(d.read(DATA + 7, 1), 0x40);
    }
    #[test]
    fn sequential_commands_share_a_bounded_optical_window() {
        let mut d = drive();
        let mut out = [0; BLOCK];
        for lba in [17, 18, 63] {
            packet(&mut d, [0x28, 0, 0, 0, 0, lba, 0, 0, 1, 0, 0, 0], 2048);
            d.read_data(&mut out);
            assert_eq!(d.read(DATA + 7, 1), STATUS_DRDY as u32);
            if lba == 63 {
                assert_eq!((d.cache_start, d.cached.len()), (63 * BLOCK, BLOCK));
            } else {
                assert_eq!((d.cache_start, d.cached.len()), (17 * BLOCK, READ_AHEAD));
            }
        }
        d.reset();
        assert!(d.cached.is_empty());
    }

    #[test]
    fn split_rep_input_across_phase_boundaries() {
        let mut d = drive();
        packet(&mut d, [0xa8, 0, 0, 0, 0, 17, 0, 0, 0, 2, 0, 0], 1024);
        let mut out = [0xff; BLOCK * 2 + 4];
        d.read_data(&mut out[..100]);
        d.read_data(&mut out[100..]);
        assert_eq!(&out[1..6], b"CD001");
        assert!(out[BLOCK..2 * BLOCK].iter().all(|v| *v == 42));
        assert_eq!(&out[2 * BLOCK..], &[0; 4]);
        assert_eq!(d.read(DATA + 2, 1), 3);
    }

    #[test]
    fn read_only_and_range_errors() {
        let mut d = drive();
        for (command, key, asc) in [(0x2a, 7, 0x27), (0x28, 5, 0x21)] {
            packet(&mut d, [command, 0, 0, 0, 0, 64, 0, 0, 1, 0, 0, 0], 2048);
            assert_ne!(d.read(DATA + 7, 1) & 1, 0);
            packet(&mut d, [3, 0, 0, 0, 18, 0, 0, 0, 0, 0, 0, 0], 2048);
            let mut sense = Vec::new();
            for _ in 0..9 {
                sense.extend_from_slice(&(d.read(DATA, 2) as u16).to_le_bytes());
            }
            assert_eq!((sense[2], sense[12]), (key, asc));
        }
    }
}
