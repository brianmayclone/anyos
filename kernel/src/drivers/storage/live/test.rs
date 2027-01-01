//! The live disk against a copy of what it should contain
use super::*;
use crate::kunit::TestContext;
use crate::sync::spinlock::Spinlock;
use alloc::collections::BTreeMap;

const DISK: u8 = 9;
/// Blocks of the volume, and where a gap is that the medium does not have
const VOLUME: u32 = 400;
const GAP: core::ops::Range<u32> = 100..200;
/// Position of the store on the disk
const LBA: u32 = 2048;

/// Sectors that have been written
static SECTORS_ON_DISK: Spinlock<BTreeMap<u32, [u8; 512]>> = Spinlock::new(BTreeMap::new());

fn read(_: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
    let disk = SECTORS_ON_DISK.lock();
    for (i, sector) in buf[..count as usize * 512].chunks_exact_mut(512).enumerate() {
        match disk.get(&(lba + i as u32)) {
            Some(data) => sector.copy_from_slice(data),
            None => sector.fill(0xEE), // left from an earlier use
        }
    }
    true
}

fn write(_: u8, lba: u32, count: u32, buf: &[u8]) -> bool {
    let mut disk = SECTORS_ON_DISK.lock();
    for (i, sector) in buf[..count as usize * 512].chunks_exact(512).enumerate() {
        disk.insert(lba + i as u32, sector.try_into().unwrap());
    }
    true
}

/// What the medium has in a sector of the volume
fn original(sector: u32) -> u8 {
    if GAP.contains(&(sector / SECTORS)) { 0 } else { (sector * 7 + 1) as u8 }
}

/// The first part of the volume starts at block 50 of the medium, the second
/// at 500 (in units of 2048 bytes).
fn medium(sector: u32, buf: &mut [u8]) -> bool {
    for (i, data) in buf.chunks_exact_mut(512).enumerate() {
        let at = sector + i as u32;
        data.fill(original(if at >= 2000 { at - 2000 + GAP.end * SECTORS } else { at - 200 }));
    }
    true
}

fn description() -> Vec<u8> {
    let mut data = vec![0; 2048];
    data[..8].copy_from_slice(DESCRIPTION_MAGIC);
    data[12..28].fill(5);
    let fields = [VOLUME, 300, 2, 0, GAP.start, 50, GAP.end, VOLUME - GAP.end, 500];
    for (i, field) in fields.iter().enumerate() {
        data[28 + i * 4..32 + i * 4].copy_from_slice(&field.to_le_bytes());
    }
    let sum = checksum(&data[12..64]);
    data[8..12].copy_from_slice(&sum.to_le_bytes());
    data
}

fn volume() -> Arc<Volume> {
    Arc::new(Volume::parse(Medium::Test(medium), &description(), 5000).unwrap())
}

struct Model {
    live: Mutex<Option<Live>>,
    content: Vec<u8>,
    random: u32,
}

impl Model {
    fn new(live: Live) -> Self {
        Self { live: Mutex::new(Some(live)), content: (0..VOLUME * SECTORS).map(original).collect(), random: 1 }
    }

    fn next(&mut self, end: u32) -> u32 {
        self.random = self.random.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (self.random >> 8) % end
    }

    fn change(&mut self, times: u32) -> bool {
        (0..times).all(|_| {
            let at = self.next(VOLUME * SECTORS);
            let count = (1 + self.next(60)).min(VOLUME * SECTORS - at);
            let mut data = vec![0; count as usize * 512];
            for (i, sector) in data.chunks_exact_mut(512).enumerate() {
                let value = self.next(256) as u8;
                sector.fill(value);
                self.content[at as usize + i] = value;
            }
            self.live.lock().as_mut().unwrap().write(at, &data)
        })
    }

    fn whole(&self) -> bool {
        // Different lengths, so that pieces begin and end everywhere.
        [37, VOLUME * SECTORS].into_iter().all(|step| {
            (0..VOLUME * SECTORS).step_by(step as usize).all(|at| {
                let count = step.min(VOLUME * SECTORS - at);
                let mut data = vec![0; count as usize * 512];
                read_from(&self.live, at, &mut data)
                    && data.chunks_exact(512).zip(&self.content[at as usize..]).all(|(s, v)| s.iter().all(|b| b == v))
            })
        })
    }

    fn flush(&self) -> bool {
        self.live.lock().as_mut().unwrap().flush()
    }
}

fn open(blocks: u32) -> Result<Live, StoreError> {
    // In two pieces, the first one ends inside of the map.
    let extents = vec![Extent { lba: LBA, blocks: 5 }, Extent { lba: LBA + 5000, blocks: blocks - 5 }];
    Live::saved(volume(), Attachment::capture(DISK), extents)
}

pub(crate) fn test(ctx: &mut TestContext) {
    let mut damaged = description();
    damaged[60] ^= 1;
    ctx.expect_true(Volume::parse(Medium::Test(medium), &damaged, 5000).is_none(), "wrong checksum");
    ctx.expect_true(Volume::parse(Medium::Test(medium), &description(), 800).is_none(), "longer than the medium");

    let mut memory = Model::new(Live::in_memory(volume()));
    ctx.expect_true(memory.whole(), "content of the medium");
    ctx.expect_true(memory.change(300) && memory.whole(), "changes in memory");
    let before = memory.live.lock().as_ref().unwrap().fresh;
    for block in 0..VOLUME {
        memory.live.lock().as_mut().unwrap().discard(block);
    }
    memory.content = (0..VOLUME * SECTORS).map(original).collect();
    ctx.expect_true(memory.whole(), "discarded blocks");
    ctx.expect_true(memory.change(300) && memory.whole(), "changes after that");
    ctx.expect_true(memory.live.lock().as_ref().unwrap().fresh <= before.max(VOLUME), "memory is used again");

    blockdev::mark_removable(DISK);
    crate::drivers::storage::register_device_io(DISK, read, write);
    saved(ctx);
    crate::drivers::storage::unregister_device_io(DISK);
    SECTORS_ON_DISK.lock().clear();
}

fn saved(ctx: &mut TestContext) {
    ctx.expect_true(matches!(open(MIN_STORE_BLOCKS), Err(StoreError::Damaged)), "a place with other data is left alone");
    ctx.expect_true(SECTORS_ON_DISK.lock().is_empty(), "nothing was written there");
    let mut header = [0; 512];
    header[..8].copy_from_slice(NEW_STORE_MAGIC);
    write(DISK, LBA, 1, &header);
    ctx.expect_true(matches!(open(100), Err(StoreError::TooSmall)), "too small");
    let Ok(live) = open(MIN_STORE_BLOCKS) else {
        ctx.expect_true(false, "new store");
        return;
    };
    let mut model = Model::new(live);
    for round in 0..4 {
        ctx.expect_true(model.change(60) && model.whole(), "changes on the disk");
        let block = model.next(VOLUME);
        model.live.lock().as_mut().unwrap().discard(block);
        let from = (block * SECTORS) as usize;
        for sector in from..from + SECTORS as usize {
            model.content[sector] = original(sector as u32);
        }
        ctx.expect_true(model.flush() && model.whole(), "after a flush");
        let Ok(live) = open(MIN_STORE_BLOCKS) else {
            ctx.expect_true(false, "open again");
            return;
        };
        model.live = Mutex::new(Some(live));
        ctx.expect_true(model.whole(), "after a restart");
        crate::serial_println!("    live store: round {} done", round);
    }

    // Without a flush, blocks that are new since then are as before.
    let fresh = {
        let live = model.live.lock();
        (0..VOLUME).find(|&block| live.as_ref().unwrap().map.get(block).is_none())
    };
    if let Some(block) = fresh {
        model.live.lock().as_mut().unwrap().write(block * SECTORS, &[0x77; BLOCK]);
        model.live = Mutex::new(open(MIN_STORE_BLOCKS).ok());
        ctx.expect_true(model.whole(), "a loss of power before the flush");
    }

    // A full store refuses new blocks and keeps the others.
    {
        let mut live = model.live.lock();
        let live = live.as_mut().unwrap();
        for block in 0..VOLUME {
            live.discard(block);
        }
        live.flush();
        live.free.truncate(3);
        live.fresh = live.slots;
    }
    model.content = (0..VOLUME * SECTORS).map(original).collect();
    for block in 0..3 {
        model.live.lock().as_mut().unwrap().write(block * SECTORS, &[1; BLOCK]);
        model.content[(block * SECTORS) as usize..][..SECTORS as usize].fill(1);
    }
    ctx.expect_false(model.live.lock().as_mut().unwrap().write(50 * SECTORS, &[1; BLOCK]), "no slot left");
    ctx.expect_true(model.whole(), "nothing is lost then");

    let mut other = description();
    other[12] = 6;
    let sum = checksum(&other[12..64]);
    other[8..12].copy_from_slice(&sum.to_le_bytes());
    let other = Arc::new(Volume::parse(Medium::Test(medium), &other, 5000).unwrap());
    let extents = vec![Extent { lba: LBA, blocks: 5 }, Extent { lba: LBA + 5000, blocks: MIN_STORE_BLOCKS - 5 }];
    ctx.expect_true(matches!(Live::saved(other, Attachment::capture(DISK), extents), Err(StoreError::Foreign)), "another version");
}
