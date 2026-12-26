//! Disk (chapter 5.2). One notification hands over any number of requests,
//! where an IDE drive needs a dozen register accesses for each. A thread in
//! the background carries them out in turn, many at once.
use super::{queue::Request, Transport};
use crate::vm::{
    background::{Background, Job, Task, Work},
    storage::{Storage, SECTOR_SIZE},
};
use alloc::{collections::VecDeque, vec::Vec};
use core::ops::Range;

/// The largest number of parts of a request is known.
const SEG_MAX: u64 = 1 << 2;
const READ_ONLY: u64 = 1 << 5;
const BLOCK_SIZE: u64 = 1 << 6;
/// The disk has a write cache that the driver flushes.
const FLUSH: u64 = 1 << 9;

const IN: u32 = 0;
const OUT: u32 = 1;
const FLUSH_CACHE: u32 = 4;
const GET_ID: u32 = 8;

const OK: u8 = 0;
const FAILED: u8 = 1;
const UNSUPPORTED: u8 = 2;

const HEADER: usize = 16;
const ID_BYTES: usize = 20;
/// Bytes that are on their way at the same time. The firmware asks for whole
/// files in one request, so a larger one is carried out in pieces.
const BATCH: usize = 4 << 20;
const PIECE: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Order {
    head: u16,
    work: Work,
    /// Guest memory of the data
    parts: Vec<Range<usize>>,
    status: usize,
    bytes: usize,
    /// So much is done or on its way.
    begun: usize,
    /// Pieces on their way
    pieces: usize,
    ok: bool,
}

impl Order {
    fn finished(&self) -> bool {
        self.pieces == 0 && (self.begun == self.bytes || !self.ok)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Disk {
    pub transport: Transport,
    storage: Storage,
    id: u8,
    background: Background,
    orders: VecDeque<Order>,
    /// The driver started over while a job was on its way.
    stale: bool,
}

/// Calls `each` with the places of the bytes from `at` on, and their offset.
fn places(parts: &[Range<usize>], at: usize, bytes: usize, mut each: impl FnMut(Range<usize>, usize)) {
    let (mut skip, mut done) = (at, 0);
    for part in parts {
        if skip >= part.len() {
            skip -= part.len();
            continue;
        }
        let count = (part.len() - skip).min(bytes - done);
        each(part.start + skip..part.start + skip + count, done);
        (skip, done) = (0, done + count);
        if done == bytes {
            return;
        }
    }
}

/// Removes bytes at the end, and says where they were if they are together.
fn take_last(parts: &mut Vec<Range<usize>>) -> Option<usize> {
    while parts.last()?.is_empty() {
        parts.pop();
    }
    let last = parts.last_mut()?;
    last.end -= 1;
    Some(last.end)
}

fn drop_first(parts: &mut [Range<usize>], mut bytes: usize) {
    for part in parts {
        let count = bytes.min(part.len());
        part.start += count;
        bytes -= count;
    }
}

impl Disk {
    /// `index` is the number of the disk in the machine.
    pub fn new(storage: Storage, index: usize) -> Self {
        let features = SEG_MAX | BLOCK_SIZE | FLUSH | if storage.writable() { 0 } else { READ_ONLY };
        Self {
            transport: Transport::new(features, 1),
            storage,
            id: index as u8 + 1,
            background: Background::disk(index),
            orders: VecDeque::new(),
            stale: false,
        }
    }

    pub fn read(&mut self, offset: u32, width: u8) -> u32 {
        let mut config = [0; 24];
        config[..8].copy_from_slice(&u64::from(self.storage.sectors()).to_le_bytes());
        // A request also has a header and a status.
        config[12..16].copy_from_slice(&(u32::from(super::queue::SIZE) - 2).to_le_bytes());
        config[20..].copy_from_slice(&(SECTOR_SIZE as u32).to_le_bytes());
        self.transport.read(offset, width, &config)
    }

    pub fn write(&mut self, offset: u32, width: u8, value: u64) {
        self.transport.write(offset, width, value);
    }

    /// Take over what is done and start what the guest sent. `ram` is empty as
    /// long as the disk may not access memory.
    pub fn tick(&mut self, ram: &mut [u8]) {
        if self.transport.take_restart() {
            self.orders.clear();
            self.stale = self.background.busy();
        }
        if ram.is_empty() {
            return;
        }
        if let Some(job) = self.background.take() {
            self.storage = job.storage;
            // The memory belongs to the guest again after it started over.
            if !core::mem::take(&mut self.stale) {
                self.pieces_done(job.tasks, ram);
            }
        }
        // Whoever offers without an end has to wait.
        while self.transport.waiting() && self.orders.len() < super::queue::SIZE.into() {
            let Some(request) = self.transport.request(0, ram) else { break };
            self.accept(request, ram);
        }
        if !self.background.busy() && !self.orders.is_empty() {
            let tasks = self.next_tasks(ram);
            if !tasks.is_empty() {
                self.background.submit(Job { storage: self.storage.lend(), tasks });
            }
        }
    }

    /// Check a request. Those that need no storage are done at once.
    fn accept(&mut self, request: Request, ram: &mut [u8]) {
        let Request { head, read: mut sent, write: mut wanted } = request;
        let mut header = [0; HEADER];
        let complete = sent.iter().map(Range::len).sum::<usize>() >= HEADER;
        let Some(status) = take_last(&mut wanted).filter(|_| complete) else {
            // Nowhere to put an answer.
            return self.transport.finish(0, ram, head, 0);
        };
        places(&sent, 0, HEADER, |place, at| {
            let end = at + place.len();
            header[at..end].copy_from_slice(&ram[place]);
        });
        drop_first(&mut sent, HEADER);
        let kind = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let sector = u64::from_le_bytes(core::array::from_fn(|i| header[8 + i]));
        let parts = if kind == OUT { sent } else { wanted };
        let bytes = parts.iter().map(Range::len).sum::<usize>();
        let start = usize::try_from(sector).ok().and_then(|sector| sector.checked_mul(SECTOR_SIZE));
        let capacity = self.storage.sectors() as usize * SECTOR_SIZE;
        let start = start.filter(|start| {
            bytes % SECTOR_SIZE == 0 && start.checked_add(bytes).is_some_and(|end| end <= capacity)
        });
        let (work, bytes) = match (kind, start) {
            (IN, Some(start)) => (Work::Read(start), bytes),
            (OUT, Some(start)) if self.storage.writable() => (Work::Write(start), bytes),
            (FLUSH_CACHE, _) => (Work::Flush, 0),
            (GET_ID, _) => {
                let mut id = [0; ID_BYTES];
                id[..9].copy_from_slice(b"AVM disk ");
                id[9] = b'0' + self.id;
                let bytes = bytes.min(ID_BYTES);
                places(&parts, 0, bytes, |place, at| {
                    let end = at + place.len();
                    ram[place].copy_from_slice(&id[at..end]);
                });
                return self.answer(ram, head, status, OK, bytes);
            }
            (IN | OUT, _) => return self.answer(ram, head, status, FAILED, 0),
            _ => return self.answer(ram, head, status, UNSUPPORTED, 0),
        };
        if bytes == 0 && work != Work::Flush {
            return self.answer(ram, head, status, OK, 0);
        }
        self.orders.push_back(Order { head, work, parts, status, bytes, begun: 0, pieces: 0, ok: true });
    }

    fn answer(&mut self, ram: &mut [u8], head: u16, status: usize, result: u8, bytes: usize) {
        ram[status] = result;
        self.transport.finish(0, ram, head, bytes as u32 + 1);
    }

    /// The next pieces, in the order in which the guest sent the requests.
    fn next_tasks(&mut self, ram: &[u8]) -> Vec<Task> {
        // Without a flush the driver expects written data to be safe.
        let through = !self.transport.accepts(FLUSH);
        let (mut tasks, mut room) = (Vec::new(), BATCH);
        for order in &mut self.orders {
            loop {
                let count = (order.bytes - order.begun).min(PIECE);
                if count > room {
                    return tasks;
                }
                let work = match order.work {
                    Work::Read(start) => Work::Read(start + order.begun),
                    Work::Write(start) => Work::Write(start + order.begun),
                    Work::Flush => Work::Flush,
                };
                let mut data = Vec::new();
                match work {
                    Work::Write(_) => {
                        data.reserve_exact(count);
                        places(&order.parts, order.begun, count, |place, _| data.extend_from_slice(&ram[place]));
                    }
                    _ => data.resize(count, 0),
                }
                order.begun += count;
                order.pieces += 1;
                room -= count;
                let last = order.begun == order.bytes;
                tasks.push(Task { work, data, flush: through && last && work.writes(), ok: false });
                if last {
                    break;
                }
            }
        }
        tasks
    }

    fn pieces_done(&mut self, tasks: Vec<Task>, ram: &mut [u8]) {
        let mut tasks = tasks.into_iter();
        while let Some(order) = self.orders.front_mut() {
            let mut at = order.begun - tasks.as_slice().iter().take(order.pieces).map(|t| t.data.len()).sum::<usize>();
            for task in tasks.by_ref().take(core::mem::take(&mut order.pieces)) {
                order.ok &= task.ok;
                if task.ok && matches!(task.work, Work::Read(_)) {
                    places(&order.parts, at, task.data.len(), |place, from| {
                        let end = from + place.len();
                        ram[place].copy_from_slice(&task.data[from..end]);
                    });
                }
                at += task.data.len();
            }
            if !order.finished() {
                return;
            }
            let Some(order) = self.orders.pop_front() else { return };
            let read = if order.ok && matches!(order.work, Work::Read(_)) { order.bytes } else { 0 };
            self.answer(ram, order.head, order.status, if order.ok { OK } else { FAILED }, read);
            if tasks.as_slice().is_empty() {
                return;
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(job) = self.background.settle() {
            self.storage = job.storage;
        }
        self.storage.close();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{queue::tests::descriptor, tests::start, NOTIFY};
    use super::*;
    use alloc::vec;

    const WRITE: u16 = 2;
    const NEXT: u16 = 1;

    fn disk(sectors: usize) -> (Disk, Vec<u8>) {
        let bytes = (0..sectors * SECTOR_SIZE).map(|i| (i / SECTOR_SIZE) as u8).collect();
        let mut disk = Disk::new(Storage::Memory(bytes), 0);
        start(&mut disk.transport, FLUSH);
        (disk, vec![0; 16 << 20])
    }

    /// Offers a request with its data at 1 MiB and its status at 0x8000.
    fn send(d: &mut Disk, ram: &mut [u8], slot: u16, kind: u32, sector: u64, parts: &[(u64, u32)]) {
        let head = slot * 4 % 8;
        let header = 0x7000 + 16 * slot as usize;
        ram[header..header + 4].copy_from_slice(&kind.to_le_bytes());
        ram[header + 8..header + 16].copy_from_slice(&sector.to_le_bytes());
        descriptor(ram, 0x1000 + 16 * head as usize, header as u64, 16, NEXT, head + 1);
        for (i, &(at, bytes)) in parts.iter().enumerate() {
            let index = head + 1 + i as u16;
            let flags = if kind == OUT { NEXT } else { NEXT | WRITE };
            descriptor(ram, 0x1000 + 16 * index as usize, at, bytes, flags, index + 1);
        }
        let last = head + 1 + parts.len() as u16;
        ram[0x8000 + slot as usize] = 0xee;
        descriptor(ram, 0x1000 + 16 * last as usize, 0x8000 + slot as u64, 1, WRITE, 0);
        let at = 0x1404 + 2 * (slot as usize % 8);
        ram[at..at + 2].copy_from_slice(&head.to_le_bytes());
        ram[0x1402..0x1404].copy_from_slice(&(slot + 1).to_le_bytes());
        d.write(NOTIFY, 2, 0);
    }

    fn finished(ram: &[u8]) -> u8 {
        ram[0x1802]
    }

    fn work(d: &mut Disk, ram: &mut [u8]) {
        for _ in 0..20 {
            d.tick(ram);
        }
    }

    #[test]
    fn reads_and_writes_reach_the_right_places() {
        let (mut d, mut ram) = disk(8);
        send(&mut d, &mut ram, 0, IN, 2, &[(0x10_0000, 700), (0x20_0000, 324)]);
        work(&mut d, &mut ram);
        assert_eq!((ram[0x8000], finished(&ram)), (OK, 1));
        assert_eq!((ram[0x10_0000], ram[0x10_0000 + 512], ram[0x10_0000 + 700], ram[0x20_0000 + 323]), (2, 3, 0, 3));
        assert_eq!(ram[0x1808..0x180c], 1025u32.to_le_bytes());
        ram[0x10_0000..0x10_0200].fill(9);
        send(&mut d, &mut ram, 1, OUT, 7, &[(0x10_0000, 512)]);
        work(&mut d, &mut ram);
        let Storage::Memory(bytes) = &d.storage else { panic!() };
        assert_eq!((ram[0x8001], bytes[6 * 512], bytes[7 * 512], bytes[4095]), (OK, 6, 9, 9));
        assert!(d.transport.irq());
    }

    #[test]
    fn large_requests_run_in_pieces_and_keep_their_turn() {
        let (mut d, mut ram) = disk(11 << 11);
        send(&mut d, &mut ram, 0, IN, 1, &[(0x10_0000, 10 << 20)]);
        send(&mut d, &mut ram, 1, FLUSH_CACHE, 0, &[]);
        work(&mut d, &mut ram);
        assert_eq!((ram[0x8000], ram[0x8001], finished(&ram)), (OK, OK, 2));
        for sector in [0usize, 1, 2047, 2048, 8191, 8192, 20479] {
            assert_eq!(ram[0x10_0000 + sector * 512], (sector + 1) as u8, "{sector}");
        }
    }

    #[test]
    fn wrong_requests_fail_and_harm_nothing() {
        let (mut d, mut ram) = disk(8);
        let place = &[(0x10_0000, 512)][..];
        for (slot, kind, sector, parts, result) in [
            (0, IN, 8, place, FAILED),
            (1, OUT, u64::MAX, place, FAILED),
            (2, IN, 1 << 55, place, FAILED),
            (3, IN, 0, &[(0x10_0000, 511)], FAILED),
            (4, 77, 0, place, UNSUPPORTED),
            (5, GET_ID, 0, &[(0x10_0000, 512)], OK),
            (6, IN, 7, &[(0x10_0000, 1024)], FAILED),
            (7, IN, 0, &[], OK),
        ] {
            send(&mut d, &mut ram, slot, kind, sector, parts);
            work(&mut d, &mut ram);
            assert_eq!((ram[0x8000 + slot as usize], finished(&ram)), (result, slot as u8 + 1), "{slot}");
        }
        assert_eq!(&ram[0x10_0000..0x10_000b], b"AVM disk 1\0");
        // Without a status the request comes back all the same.
        descriptor(&mut ram, 0x1000, 0x7000, 16, 0, 0);
        ram[0x1404..0x1406].fill(0);
        ram[0x1402] = 9;
        d.write(NOTIFY, 2, 0);
        work(&mut d, &mut ram);
        assert_eq!(finished(&ram), 9);
    }

    #[test]
    fn a_failing_file_is_reported_and_the_next_request_works() {
        let (mut d, mut ram) = disk(8);
        let Storage::Memory(bytes) = core::mem::replace(
            &mut d.storage,
            Storage::File { fd: u32::MAX, sectors: 1 << 14, writable: true, sparse: None },
        ) else { panic!() };
        send(&mut d, &mut ram, 0, IN, 0, &[(0x10_0000, 6 << 20)]);
        work(&mut d, &mut ram);
        assert_eq!((ram[0x8000], finished(&ram)), (FAILED, 1));
        d.storage = Storage::Memory(bytes);
        send(&mut d, &mut ram, 1, IN, 5, &[(0x10_0000, 512)]);
        work(&mut d, &mut ram);
        assert_eq!((ram[0x8001], ram[0x10_0000], finished(&ram)), (OK, 5, 2));
    }

    #[test]
    fn a_restart_forgets_what_is_on_its_way() {
        let (mut d, mut ram) = disk(8);
        send(&mut d, &mut ram, 0, IN, 3, &[(0x10_0000, 512)]);
        d.tick(&mut ram);
        assert!(d.background.busy());
        d.write(0x14, 1, 0);
        work(&mut d, &mut ram);
        assert_eq!((ram[0x8000], ram[0x10_0000], finished(&ram)), (0xee, 0, 0));
        assert!(!d.background.busy() && matches!(d.storage, Storage::Memory(_)));
        start(&mut d.transport, 0);
        send(&mut d, &mut ram, 0, IN, 3, &[(0x10_0000, 512)]);
        work(&mut d, &mut ram);
        assert_eq!((ram[0x8000], ram[0x10_0000]), (OK, 3));
    }

    #[test]
    fn a_read_only_disk_says_so() {
        let file = Storage::File { fd: u32::MAX, sectors: 8, writable: false, sparse: None };
        let mut d = Disk::new(file, 1);
        assert_eq!(d.read(4, 4) as u64 & READ_ONLY, READ_ONLY);
        assert_eq!((d.read(super::super::DEVICE, 4), d.read(super::super::DEVICE + 12, 4)), (8, 254));
        start(&mut d.transport, 0);
        let mut ram = vec![0; 16 << 20];
        send(&mut d, &mut ram, 0, OUT, 0, &[(0x10_0000, 512)]);
        work(&mut d, &mut ram);
        assert_eq!(ram[0x8000], FAILED);
    }
}
